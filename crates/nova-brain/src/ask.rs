//! What an agent asks, in SQL. It gets a connection that can only read, on which five views stand in place of the
//! tables, each with only what comes from where agents may read, and of the talks with agents only those of the asker's
//! own project. The real tables cannot be named. It ends in time, and it gives no more than fits.

use crate::{Brain, Error, Result, called, cut, matching};
use nova_model::Ms;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension as _,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params,
    types::ValueRef,
};
use std::{
    hash::{BuildHasher, RandomState},
    time::{Duration, Instant},
};

const TIME: Duration = Duration::from_secs(1);
const ROWS: usize = 200;
const CELL: usize = 600;
const ALL: usize = 16 << 10;

/// What an agent is told of it, in its own words.
pub const GUIDE: &str = "\
talks(id, source, kind, title, who, line, at, many, state, waits, bulk, until, url, session, topic)
  kind: mail, message, meeting, agent, service. state: new, seen, later, done. waits = 1: somebody whom the person knows asks them something.
entries(id, talk, source, person, who, mine, at, text): each message. mine = 1: the person wrote it.
people(id, one, name, handle): e.person = p.id; `one` is the same for all addresses of one person. facts(id, text, talk, at). sources(source, kind, name, looked).
found(entry, talk): the messages with all of `words` in their text, sender or title, when you give words. Join it.
Times are ms: datetime(at/1000,'unixepoch','localtime'), and now is unixepoch()*1000.
SELECT t.id, t.title, t.who FROM talks t WHERE t.waits = 1 AND t.state IN ('new','seen') ORDER BY t.at LIMIT 20
SELECT talk, text FROM entries WHERE person IN (SELECT id FROM people WHERE name LIKE '%ada%') ORDER BY at DESC LIMIT 20
To sort them: use_tool with tool \"change\" and arguments {do: done, seen, new, later, topic, fact or undo; talks: [ids], or sql \
whose first column has them; to: the hours for later, the words for topic and fact, the number for undo}";

/// What is asked when words come without SQL.
const WORDS: &str = "SELECT t.id AS talk, t.source, t.title, e.who, datetime(e.at/1000,'unixepoch','localtime') AS at, e.text \
    FROM found f JOIN entries e ON e.id = f.entry JOIN talks t ON t.id = e.talk ORDER BY e.at DESC LIMIT 12";

/// A line for each talk that came in, with what an agent narrows it by.
const CAME: &str = "SELECT t.id, t.source, t.title, t.who, datetime(t.at/1000,'unixepoch','localtime') AS at, t.state, \
    CASE t.waits WHEN 1 THEN 'yes' ELSE '' END AS waits, t.line FROM talks t";

/// `~` is a word that is made anew for each connection. SQLite tells the guard only the name of what reads a table, and
/// a query can give any name to a part of itself. So the real tables open for names alone that nobody can guess.
const VIEWS: &str = "
CREATE TEMP TABLE found (entry INTEGER PRIMARY KEY, talk INTEGER);
CREATE TEMP VIEW ~sources AS SELECT f.key AS source, f.kind, f.name, f.looked FROM main.feeds f WHERE f.agents = 1;
CREATE TEMP VIEW ~talks AS SELECT t.id, t.feed AS source, f.kind, t.title, (SELECT p.name FROM main.people p WHERE p.id = t.person) AS who, t.line, t.at, t.many,
    CASE t.stand WHEN 0 THEN 'new' WHEN 1 THEN 'seen' WHEN 2 THEN 'later' ELSE 'done' END AS state,
    t.waits, t.bulk, t.until, t.url, t.thing AS session, t.topic
    FROM main.talks t CROSS JOIN main.feeds f ON f.key = t.feed AND f.agents = 1 AND (f.kind <> 'agent' OR ~IN(t.space));
CREATE TEMP VIEW ~entries AS SELECT e.id, e.talk, e.feed AS source, e.person, (SELECT p.name FROM main.people p WHERE p.id = e.person) AS who, e.mine, e.at, e.text
    FROM main.entries e CROSS JOIN main.feeds f ON f.key = e.feed AND f.agents = 1
    AND (f.kind <> 'agent' OR ~IN((SELECT t.space FROM main.talks t WHERE t.id = e.talk)));
CREATE TEMP VIEW ~people AS SELECT p.id, coalesce(p.same, p.id) AS one, p.name, p.handle FROM main.people p
    WHERE EXISTS (SELECT 1 FROM ~entries e WHERE e.person = p.id);
CREATE TEMP VIEW ~facts AS SELECT a.id, a.text, a.talk, a.at FROM main.facts a WHERE a.talk IN (SELECT t.id FROM ~talks t WHERE t.id = a.talk);
CREATE TEMP VIEW sources AS SELECT * FROM ~sources;
CREATE TEMP VIEW talks AS SELECT * FROM ~talks;
CREATE TEMP VIEW entries AS SELECT * FROM ~entries;
CREATE TEMP VIEW people AS SELECT * FROM ~people;
CREATE TEMP VIEW facts AS SELECT * FROM ~facts;
";
const SEEN: [&str; 6] = ["sources", "talks", "entries", "people", "facts", "found"];

/// Those that only work out something from what they are given. Any other is refused.
const DOES: &str = "abs avg changes char coalesce concat concat_ws count cume_dist date datetime dense_rank first_value format glob \
    group_concat hex ifnull iif instr julianday lag last_value lead length like likelihood likely lower ltrim max min nth_value ntile \
    nullif percent_rank printf quote rank replace round row_number rtrim sign strftime string_agg substr substring sum time timediff \
    total trim typeof unicode unixepoch unlikely upper";

pub struct Table {
    pub text: String,
    pub rows: usize,
    /// The first column of each, when it is a number.
    pub ids: Vec<i64>,
}

fn guard(it: &AuthContext<'_>, ours: &str) -> Authorization {
    let fine = match it.action {
        AuthAction::Select | AuthAction::Recursive => true,
        AuthAction::Read { table_name, .. } => {
            it.accessor.is_some_and(|by| by.starts_with(ours))
                || table_name.starts_with(ours)
                || SEEN.contains(&table_name) && it.database_name == Some("temp")
                // One of which no column is used comes without its place. There is no other `found`; of the real tables
                // this would tell how many rows they have.
                || table_name == "found"
        }
        AuthAction::Function { function_name } => {
            DOES.split_whitespace().any(|does| does.eq_ignore_ascii_case(function_name))
        }
        _ => false,
    };
    if fine { Authorization::Allow } else { Authorization::Deny }
}

enum Matches {
    Entries,
    Incoming,
    Talks,
}

fn open(brain: &Brain, words: &str, space: Option<&str>, matches: Matches) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut db = Connection::open_with_flags(brain.file(), flags)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let ours = format!("x{:016x}_", RandomState::new().hash_one(Instant::now()));
    // A question without a project reaches all of them.
    let of = |what: &str| format!("(SELECT b.space IS NULL OR b.space = {what} FROM {ours}by b)");
    let views = VIEWS
        .replace(
            "~IN((SELECT t.space FROM main.talks t WHERE t.id = e.talk))",
            &of("(SELECT t.space FROM main.talks t WHERE t.id = e.talk)"),
        )
        .replace("~IN(t.space)", &of("t.space"));
    db.execute(&format!("CREATE TEMP TABLE {ours}by (space TEXT)"), [])?;
    db.execute(&format!("INSERT INTO {ours}by VALUES (?)"), [space])?;
    db.execute_batch(&views.replace('~', &ours))?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1 << 20)?;
    db.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 16 << 10)?;
    db.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    let ends = Instant::now() + TIME;
    db.progress_handler(5_000, Some(move || Instant::now() > ends))?;
    if let Some(words) = matching(words) {
        let hits = match matches {
            // The inbox limits talks after the source and sender are known. Keep one hit per
            // visible talk here so one long conversation cannot fill that list on its own.
            Matches::Talks => {
                db.execute_batch("CREATE UNIQUE INDEX temp.by_talk ON found(talk)")?;
                "INSERT OR IGNORE INTO found SELECT e.id, e.talk FROM main.words w
                 CROSS JOIN ~entries e ON e.id = w.rowid WHERE words MATCH ?"
                    .replace('~', &ours)
            }
            Matches::Entries => newest(&ours, false, space.is_some()),
            Matches::Incoming => newest(&ours, true, false),
        };
        db.execute(&hits, [words])?;
    }
    db.authorizer(Some(move |it: AuthContext<'_>| guard(&it, &ours)))?;
    Ok(db)
}

/// Most imports follow message time. Take one extra hit to know if there is any more.
/// A full page needs only older rowids that could be newer in time. A page shortened
/// by permissions needs only blocks containing the right feeds or project. Both paths
/// still check each hit against the same restricted view before it can reach found.
fn newest(ours: &str, incoming: bool, project: bool) -> String {
    let filter = if incoming { "e.source IN (SELECT source FROM sources WHERE kind <> 'agent')" } else { "1" };
    let area = match (incoming, project) {
        (true, _) => "WHERE f.kind <> 'agent'",
        (false, true) => {
            "WHERE f.kind <> 'agent'
             UNION ALL SELECT t.id FROM main.talks t WHERE t.space = (SELECT space FROM ~by)
             AND t.feed IN (SELECT source FROM sources WHERE kind = 'agent')"
        }
        (false, false) => "",
    };
    format!(
        "INSERT INTO found
         WITH hits AS NOT MATERIALIZED (
             SELECT rowid AS id FROM main.words WHERE words MATCH ?1
         ), head AS MATERIALIZED (
             SELECT id FROM hits ORDER BY id DESC LIMIT 2001
         ), recent AS MATERIALIZED (
             SELECT e.id, e.talk, e.at FROM head w CROSS JOIN ~entries e ON e.id = w.id WHERE {filter}
         ), edge AS MATERIALIZED (
             SELECT min(id) AS lo, (SELECT min(at) FROM recent) AS oldest, (SELECT count(*) FROM recent) AS n
             FROM head HAVING count(*) = 2001
         ), allowed AS NOT MATERIALIZED (
             SELECT t.id FROM sources f CROSS JOIN main.talks t ON t.feed = f.source {area}
         ), span AS MATERIALIZED (
             SELECT (SELECT min(id) FROM main.entries INDEXED BY entries_at WHERE at >= oldest AND id < lo) AS a,
                    lo - 1 AS b FROM edge WHERE n >= 2000
             UNION ALL
             SELECT min(p.id), max(p.id) FROM edge CROSS JOIN allowed t CROSS JOIN main.entries p ON p.talk = t.id
             WHERE n < 2000 AND p.id < lo GROUP BY p.id >> 9
         )
         SELECT r.id, r.talk FROM (
             SELECT * FROM recent
             UNION ALL
             SELECT e.id, e.talk, e.at FROM span CROSS JOIN hits w CROSS JOIN ~entries e ON e.id = w.id
             WHERE a IS NOT NULL AND w.id BETWEEN a AND b AND {filter}
         ) r
         ORDER BY r.at DESC, r.id DESC LIMIT 2000"
    )
    .replace('~', ours)
}

fn cell(it: ValueRef<'_>) -> String {
    match it {
        ValueRef::Null => String::new(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(text) => {
            let text = String::from_utf8_lossy(text);
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/");
            if flat.len() > CELL { format!("{}...", cut(&flat, CELL)) } else { flat }
        }
        ValueRef::Blob(all) => format!("{} bytes", all.len()),
    }
}

/// Why it did not work, for a model that will try again.
pub fn words(e: &Error) -> String {
    match e {
        Error::SqliteFailure(why, _) if why.code == rusqlite::ErrorCode::OperationInterrupted => {
            "This took more than a second. Narrow it: a time, a source, a LIMIT, or words.".into()
        }
        Error::SqliteFailure(why, _) if why.code == rusqlite::ErrorCode::AuthorizationForStatementDenied => {
            format!("Only SELECT on these:\n{GUIDE}")
        }
        Error::MultipleStatement => "One statement at a time.".into(),
        other => format!("{other}\n{GUIDE}"),
    }
}

/// Within the marks of SQL, and with no sign that `LIKE` takes for any letter.
fn holds(what: &str) -> String {
    let what = what.trim().replace('\'', "''").replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("LIKE '%{what}%' ESCAPE '\\'")
}

impl Brain {
    /// What came in, the newest first, and without words what waits for the person before all. Of the talks with
    /// agents only what one of them asks: the rest `find` has. The same gate as `ask`.
    pub fn came(&self, words: &str, [from, source]: [&str; 2], since: Ms, space: Option<&str>) -> Result<Table> {
        let mut sql = format!("{CAME} WHERE (t.kind <> 'agent' OR t.waits = 1) AND t.at >= {since}");
        let searches = matching(words).is_some();
        if searches {
            sql += " AND t.id IN (SELECT f.talk FROM found f)";
        }
        if !from.trim().is_empty() {
            let it = holds(from);
            sql += &format!(
                " AND t.id IN (SELECT e.talk FROM entries e WHERE e.person IN (SELECT p.id FROM people p WHERE p.name {it} OR p.handle {it}))"
            );
        }
        if !source.trim().is_empty() {
            let kind = called(&source.trim().to_lowercase()).replace('\'', "''");
            let it = holds(source);
            sql += &format!(
                " AND t.source IN (SELECT s.source FROM sources s WHERE s.kind = '{kind}' OR s.name {it} OR s.source {it})"
            );
        }
<<<<<<< the-base
        // One more than it shows, to know whether there are others.
        sql += if searches { " ORDER BY t.at DESC LIMIT 21" } else { " ORDER BY t.waits DESC, t.at DESC LIMIT 21" };
        let mut table = self.ask(&sql, words, space)?;
        if table.rows == 21 {
            (table.rows, _) = (20, table.ids.pop());
            table.text.truncate(table.text.rfind('\n').unwrap_or_default());
            table.text += "\nThere are more than these 20. Words, from, source or days narrow it.";
        }
        Ok(table)
||||||| 8f975321c3
        sql += if searches { " ORDER BY t.at DESC LIMIT 20" } else { " ORDER BY t.waits DESC, t.at DESC LIMIT 20" };
        self.ask(&sql, words, space)
=======
        sql += if searches { " ORDER BY t.at DESC LIMIT 20" } else { " ORDER BY t.waits DESC, t.at DESC LIMIT 20" };
        self.select(&sql, words, space, Matches::Talks)
>>>>>>> as-it-was
    }

    /// `space`: the project of who asks, or nothing for one that reaches everything.
    pub fn ask(&self, sql: &str, words: &str, space: Option<&str>) -> Result<Table> {
        self.select(sql, words, space, Matches::Entries)
    }

    /// Search beyond the agent replies that the session search already covers.
    pub fn incoming(&self, words: &str) -> Result<Table> {
        const FEW: &str = "SELECT t.id, t.source, t.title, e.who, datetime(e.at/1000,'unixepoch','localtime'), substr(e.text, 1, 160)
            FROM found f JOIN entries e ON e.id = f.entry JOIN talks t ON t.id = e.talk WHERE t.kind <> 'agent' ORDER BY e.at DESC LIMIT 6";
        self.select(FEW, words, None, Matches::Incoming)
    }

    fn select(&self, sql: &str, words: &str, space: Option<&str>, matches: Matches) -> Result<Table> {
        let db = open(self, words, space, matches)?;
        let sql = sql.trim().trim_end_matches(';');
        let sql = if sql.is_empty() { WORDS } else { sql };
        // `prepare` looks at the first statement alone.
        let mut ask = db.prepare(sql)?;
        let names: Vec<_> = ask.column_names().into_iter().map(str::to_owned).collect();
        let mut table = Table { text: names.join(" | "), rows: 0, ids: vec![] };
        let mut rows = ask.query([])?;
        while let Some(row) = rows.next()? {
            if table.rows == ROWS || table.text.len() > ALL {
                table.text +=
                    &format!("\nThere is more than these {}. Narrow it, or use LIMIT and OFFSET.", table.rows);
                break;
            }
            table.rows += 1;
            if let ValueRef::Integer(id) = row.get_ref(0)? {
                table.ids.push(id);
            }
            let line = (0..names.len()).map(|n| row.get_ref(n).map(cell)).collect::<Result<Vec<_>>>()?;
            table.text += "\n";
            table.text += &line.join(" | ");
        }
        Ok(table)
    }

    /// What this talk is about, when agents may read it.
    pub fn title(&self, talk: i64, space: Option<&str>) -> Result<Option<String>> {
        if self.may(&[talk], space)?.is_empty() {
            return Ok(None);
        }
        self.db.query_row("SELECT title FROM talks WHERE id = ?", [talk], |r| r.get(0)).optional()
    }

    /// Of these talks those that agents may read.
    pub fn may(&self, talks: &[i64], space: Option<&str>) -> Result<Vec<i64>> {
        let mut is = self.db.prepare_cached(
            "SELECT 1 FROM talks t JOIN feeds f ON f.key = t.feed AND f.agents = 1
             WHERE (?1 IS NULL OR f.kind <> 'agent' OR t.space = ?1) AND t.id = ?2",
        )?;
        let mut all = vec![];
        for id in talks {
            if is.exists(params![space, id])? && !all.contains(id) {
                all.push(*id);
            }
        }
        Ok(all)
    }
}
