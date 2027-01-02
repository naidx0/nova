//! Everything that came in, in one file beside the person's work: mail, messages, meetings, services and the talks with
//! agents, each as a talk of people. What comes twice is there once, and what is done with a talk can be taken back.
//!
//! It knows no network, no agent and no clock: who brings something says when it was.

pub mod ask;
pub mod dream;
mod learns;
mod preview;
pub mod read;
mod reads;
mod rules;
#[cfg(test)]
mod steps;
mod wrote;
pub use wrote::Last;

use nova_model::{
    Ms,
    brain::{
        BACK, DoTalk, Dream, Entry, Fact, Feed, How, Kind, Look, MailWay, Met, Moved, PART, PARTS, Pile, Same, Sift,
        Sifts, Sorting, Stand, Stream, Talk, Which,
    },
};
pub use reads::Shown;
use rusqlite::{
    Connection, OptionalExtension, Transaction,
    functions::{Aggregate, Context, FunctionFlags},
    params, params_from_iter,
    types::Value,
};
pub use rusqlite::{Error, ErrorCode as Code};
use std::{
    borrow::Cow,
    cell::OnceCell,
    cmp::Reverse,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

pub type Result<T> = std::result::Result<T, Error>;

/// Goes up with each change of the tables. What the person did there cannot be brought in again.
const VERSION: i64 = 1;
const DAY: Ms = 24 * 3_600_000;
/// What is older than this when it is brought in was dealt with long ago.
const OLD: Ms = 14 * DAY;
/// An agent is a session with this and its id.
const SESSION: &str = "session ";
/// So much of one message is kept, in bytes.
pub const LONG: usize = 32 << 10;
const SHOWN: usize = 200;
/// So many talks go to a window at most, which asks for them as somebody comes to them.
pub const MOST: u32 = 10_000;
/// Words that more messages have than so many are common.
const MANY: usize = 2_000;

pub struct Brain {
    db: Connection,
    file: PathBuf,
    turned: Arc<AtomicU64>,
    /// Nothing: here nobody hears what changes in the file.
    placed: Option<Arc<Mutex<Placed>>>,
    /// What the projects are called in which agents work, by what `Came::space` says.
    spaces: HashMap<String, String>,
    /// What the agents are called, each between two blanks as `learns::plain` has it.
    agents: HashSet<String>,
}

/// By the number of each message the talk that it is of, 4 bytes each. Asked for first by a word that many have, and kept from
/// then on. What went from the file may still stand in it.
type Placed = Option<Vec<u32>>;

fn places(all: &mut Vec<u32>, entry: i64, talk: i64) {
    let at = entry as usize;
    if at >= all.len() {
        all.resize(at + 1, 0);
    }
    all[at] = talk as u32;
}

/// What a person sees of the Inbox is another one. What is written again as it was, and when a source was looked at, is not.
const TURNS: &str = "
    CREATE TEMP TRIGGER t1 AFTER INSERT ON main.talks BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER t2 AFTER DELETE ON main.talks BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER t3 AFTER UPDATE ON main.talks WHEN
        (old.stand, old.until, old.at, old.many, old.person, old.line, old.title, old.waits, old.bulk, old.url, old.thing, old.topic,
         old.worth, old.why, old.brief, old.mine, old.answer_at, old.long, old.broke) IS NOT
        (new.stand, new.until, new.at, new.many, new.person, new.line, new.title, new.waits, new.bulk, new.url, new.thing, new.topic,
         new.worth, new.why, new.brief, new.mine, new.answer_at, new.long, new.broke) BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER e1 AFTER INSERT ON main.entries BEGIN SELECT turned(), placed(new.id, new.talk); END;
    CREATE TEMP TRIGGER e4 AFTER UPDATE OF talk ON main.entries BEGIN SELECT placed(NULL, NULL); END;
    CREATE TEMP TRIGGER e2 AFTER DELETE ON main.entries BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER e3 AFTER UPDATE OF text, mine, person, others, alone ON main.entries
        WHEN (old.text, old.mine, old.person, old.others, old.alone) IS NOT (new.text, new.mine, new.person, new.others, new.alone) BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER p1 AFTER UPDATE OF name ON main.people WHEN old.name <> new.name BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER l1 AFTER INSERT ON main.wrote BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER l2 AFTER DELETE ON main.wrote BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER l3 AFTER UPDATE ON main.wrote BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER f1 AFTER INSERT ON main.feeds BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER f2 AFTER DELETE ON main.feeds BEGIN SELECT turned(); END;
    CREATE TEMP TRIGGER f3 AFTER UPDATE ON main.feeds WHEN
        (old.name, old.place, old.agents, old.asks, old.wrong, old.away) IS NOT
        (new.name, new.place, new.agents, new.asks, new.wrong, new.away) BEGIN SELECT turned(); END;
";

/// One message, as whoever brings it knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Came {
    /// The same for the same message every time.
    pub ext: String,
    /// The same for all of one talk.
    pub talk: String,
    pub title: String,
    /// An address, a number, or a name where there is nothing better.
    pub handle: String,
    pub name: String,
    pub mine: bool,
    /// Whom the person wrote it to, by address.
    pub to: Vec<String>,
    /// So many more get an answer to all than an answer. Nothing: whoever brings it does not know.
    pub others: Option<u32>,
    /// It went to the person and to nobody else, and its mailbox has it not with what programs send.
    pub alone: bool,
    /// The address that takes its answers. Empty: that which it came from.
    pub back: String,
    /// A program answered by itself.
    pub auto: bool,
    /// Whether the mailbox itself calls it important. Nothing: it does not say such things.
    pub important: Option<bool>,
    /// The mailbox has put it with the adverts, or with what comes from networks and lists.
    pub aside: bool,
    pub at: Ms,
    pub text: String,
    /// Only these lines of it were read, each `Name: how it is`. What else it said before stays.
    pub part: bool,
    /// The person has read it there.
    pub seen: bool,
    pub bulk: bool,
    /// Whether somebody waits for the person with this. Nothing: the rules say so.
    pub asks: Option<bool>,
    /// It is finished where it comes from: closed, merged, solved.
    pub over: bool,
    /// Its subject says that it answers something: "Re: The proof".
    pub re: bool,
    pub url: Option<String>,
    pub thing: Option<String>,
    /// The project it is in, when it is a talk with an agent.
    pub space: Option<String>,
}

/// "Yes, let us." is said in every meeting.
const SAYS: usize = 16;

/// A press that is older than this was made while this computer was away.
const LATE: Ms = 60_000;

/// So much of one message goes into a copy.
const SAID: usize = 8 << 10;

/// What was said before, with these lines of it as they are now.
fn lines(before: &str, now: &str) -> String {
    let mut all: Vec<&str> = before.lines().collect();
    for line in now.lines() {
        let name = line.split_inclusive(": ").next().unwrap_or(line);
        match all.iter_mut().rfind(|had| had.starts_with(name)) {
            Some(had) => *had = line,
            None => all.push(line),
        }
    }
    all.join("\n")
}

/// The last that was done with all of these, when it was the very same: the line had dropped, and it came once more.
fn twice(w: &Connection, talks: &[i64], does: &DoTalk, by: &str) -> Result<Option<i64>> {
    let (stand, until, topic) = match does {
        DoTalk::New => (Some(Stand::New), None, None),
        DoTalk::Seen => (Some(Stand::Seen), None, None),
        DoTalk::Done => (Some(Stand::Done), None, None),
        DoTalk::Later(at) => (Some(Stand::Later), Some(*at), None),
        DoTalk::Topic(topic) => (None, None, Some(cut(topic.trim(), 60))),
    };
    let mut last = w.prepare_cached(
        "SELECT w.batch FROM was w JOIN talks t ON t.id = w.talk WHERE w.talk = ?1
         AND w.batch = (SELECT max(batch) FROM was WHERE talk = ?1) AND w.by = ?2
         AND iif(?5 IS NULL, t.stand = ?3 AND t.until IS ?4 AND (w.stand, w.until) IS NOT (t.stand, t.until), t.topic = ?5 AND w.topic <> t.topic)",
    )?;
    let mut all = None;
    for id in talks {
        let batch = last.query_row(params![id, by, stand.map(number), until, topic], |r| r.get(0)).optional()?;
        if batch.is_none() || all.is_some_and(|it| Some(it) != batch) {
            return Ok(None);
        }
        all = batch;
    }
    Ok(all)
}

fn number(stand: Stand) -> i64 {
    match stand {
        Stand::New => 0,
        Stand::Seen => 1,
        Stand::Later => 2,
        Stand::Done => 3,
    }
}

fn stand(number: i64) -> Stand {
    match number {
        0 => Stand::New,
        1 => Stand::Seen,
        2 => Stand::Later,
        _ => Stand::Done,
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Mail => "mail",
        Kind::Message => "message",
        Kind::Meeting => "meeting",
        Kind::Agent => "agent",
        Kind::Service => "service",
    }
}

fn talk_kind(name: &str) -> Kind {
    match name {
        "mail" => Kind::Mail,
        "message" => Kind::Message,
        "meeting" => Kind::Meeting,
        "agent" => Kind::Agent,
        _ => Kind::Service,
    }
}

/// At most so many bytes, and no letter in halves.
pub fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// The page itself, without the place in it: a comment is on its issue.
pub fn page(url: &str) -> &str {
    url.split(['#', '?']).next().unwrap_or(url).trim_end_matches('/')
}

/// A machine wrote it, and reads no answer.
fn machine(handle: &str) -> bool {
    if handle.ends_with("[bot]") {
        return true;
    }
    // A number of so few digits is that of a shop or a bank.
    if handle.len() < 7 && !handle.is_empty() && handle.bytes().all(|it| it.is_ascii_digit()) {
        return true;
    }
    let who = handle.split('@').next().unwrap_or_default().to_lowercase();
    let who: String = who.chars().filter(|c| c.is_alphanumeric()).collect();
    ["noreply", "donotreply", "notification", "newsletter", "mailer", "marketing", "updates"]
        .iter()
        .any(|it| who.contains(it))
}

/// Whom one writes to there is a shop or an office and nobody by name, and so is what writes from there.
fn is_place(handle: &str) -> bool {
    const PLACES: &[&str] = &[
        "account",
        "accounts",
        "admin",
        "alert",
        "alerts",
        "billing",
        "booking",
        "bookings",
        "care",
        "contact",
        "customer",
        "customers",
        "delivery",
        "help",
        "helpdesk",
        "hello",
        "info",
        "invoice",
        "invoices",
        "kontakt",
        "mail",
        "news",
        "office",
        "order",
        "orders",
        "payment",
        "payments",
        "post",
        "receipt",
        "receipts",
        "reservation",
        "reservations",
        "sales",
        "security",
        "service",
        "services",
        "shipping",
        "shop",
        "store",
        "support",
        "team",
    ];
    let who = handle.split('@').next().unwrap_or_default().to_lowercase();
    who.split(|c: char| !c.is_alphanumeric()).any(|it| PLACES.contains(&it))
}

/// The words a person typed as a question to the index: all of them, the last perhaps half typed.
fn matching(text: &str) -> Option<String> {
    let words: Vec<_> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).map(|it| format!("\"{it}\"")).collect();
    (!words.is_empty()).then(|| words.join(" ") + "*")
}

/// The kind of place that one means with this word.
fn called(word: &str) -> &str {
    match word {
        "agents" => "agent",
        "messages" | "imessage" => "message",
        "mails" | "email" | "gmail" => "mail",
        "meetings" => "meeting",
        // One service is called by its own name.
        "service" => "",
        _ => word,
    }
}

/// The index of the words is written from what stands in the tables.
const INDEX: &str = "INSERT OR REPLACE INTO words (rowid, who, title, text)
    SELECT e.id, coalesce(p.name || ' ' || p.handle, ''), t.title, e.text
    FROM entries e JOIN talks t ON t.id = e.talk LEFT JOIN people p ON p.id = e.person";

/// Each open talk lies in one of these.
const LETTERS: &str = "t.bulk = 1";
const UPDATES: &str = "t.bulk = 0 AND (t.machine = 1 OR f.kind IN ('service', 'agent'))";
/// Worth the person's time now. What mattered for a day is over by then, like a flight that was boarding.
const WORTH: &str = "(t.waits = 1 OR t.worth = 1 AND (t.brief = 0 OR t.at > ?))";
/// It is among what came. Where the person wrote last, it went out.
const CAME: &str = "(t.mine = 0 OR f.kind NOT IN ('mail','message'))";
const PEOPLE: &str = "t.bulk = 0 AND t.machine = 0 AND f.kind NOT IN ('service', 'agent')";

/// Who stands in the line of it.
const WHO: &str = "CASE WHEN coalesce(p.name, '') = '' THEN f.name ELSE p.name END";
/// So many names there are to choose from. The others one finds by their letters.
const NAMED: usize = 50;

/// What this lets through, and what stands for its question marks. `fits` in `sifts` is the same.
fn sifted(it: &Sift) -> (String, Vec<Value>) {
    let (mut ways, mut given) = (vec!["1".to_owned()], vec![]);
    let mut any = |name: &str, all: &[String], hides: bool| {
        if all.is_empty() {
            return;
        }
        let marks = vec!["?"; all.len()].join(", ");
        ways.push(if hides {
            format!("(t.waits = 1 OR {name} NOT IN ({marks}))")
        } else {
            format!("{name} IN ({marks})")
        });
        given.extend(all.iter().map(|it| Value::from(it.clone())));
    };
    any(WHO, &it.who, false);
    any("t.feed", &it.feeds, false);
    any(WHO, &it.not_who, true);
    any("t.feed", &it.not_feeds, true);
    if let Some(since) = it.since {
        ways.push("t.at >= ?".into());
        given.push(since.into());
    }
    if it.unread {
        ways.push("t.stand = 0".into());
    }
    (ways.join(" AND "), given)
}

/// Each talk with the newest of its messages that have the words.
const HITS: &str = "hits h CROSS JOIN talks t ON t.id = h.talk";

/// What one looks for, only in this direction.
struct Hits {
    words: String,
    mine: Option<bool>,
    common: Option<Common>,
}

/// Of words that many messages have: which messages, and which talks they are of. To read each of them would take far longer.
struct Common {
    entries: Bits,
    talks: Bits,
}

/// Gives all numbers of a question in one piece, 8 bytes each. Row by row they take twice as long.
struct Numbers;

impl Aggregate<Vec<u8>, Vec<u8>> for Numbers {
    fn init(&self, _: &mut Context<'_>) -> Result<Vec<u8>> {
        Ok(vec![])
    }

    fn step(&self, it: &mut Context<'_>, all: &mut Vec<u8>) -> Result<()> {
        all.extend(it.get::<i64>(0)?.to_le_bytes());
        Ok(())
    }

    fn finalize(&self, _: &mut Context<'_>, all: Option<Vec<u8>>) -> Result<Vec<u8>> {
        Ok(all.unwrap_or_default())
    }
}

/// Which numbers are among these.
#[derive(Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn adds(&mut self, it: i64) {
        let at = it as usize / 64;
        if at >= self.0.len() {
            self.0.resize(at + 1, 0);
        }
        self.0[at] |= 1 << (it % 64);
    }

    fn has(&self, it: i64) -> bool {
        self.0.get(it as usize / 64).is_some_and(|all| all >> (it % 64) & 1 == 1)
    }
}

impl Hits {
    fn all(&self) -> String {
        let direction = self.mine.map_or(String::new(), |it| format!("AND e.mine = {}", u8::from(it)));
        format!(
            "WITH hits AS MATERIALIZED (SELECT e.talk, e.mine, e.person, max(e.at) FROM words CROSS JOIN entries e ON e.id = words.rowid
             WHERE words MATCH ? {direction} GROUP BY e.talk)"
        )
    }
}

const TALK: &str = "SELECT t.id, t.feed, f.kind, t.title, coalesce(p.name, ''), t.line, t.at, t.many, t.stand, t.waits, t.bulk, \
    t.until, t.url, t.thing, t.topic, t.worth, t.why, t.ext, t.mine, t.answer_at, \
    CASE WHEN t.waits THEN (SELECT e.text FROM entries e WHERE e.talk = t.id AND e.mine = 0 ORDER BY e.at DESC, e.id DESC LIMIT 1) END, t.twin, t.long, t.broke, \
    CASE WHEN f.kind = 'meeting' THEN (SELECT json_group_array(name) FROM (SELECT q.name FROM entries e JOIN people q ON q.id = e.person \
    WHERE e.talk = t.id GROUP BY q.id ORDER BY min(e.at), min(e.id))) END, \
    CASE WHEN f.kind = 'mail' THEN (SELECT e.others FROM entries e WHERE e.talk = t.id ORDER BY e.mine, e.at DESC, e.id DESC LIMIT 1) END, \
    CASE WHEN f.kind = 'mail' AND NOT t.mine THEN (SELECT e.alone FROM entries e WHERE e.talk = t.id ORDER BY e.at DESC, e.id DESC LIMIT 1) END \
    FROM talks t CROSS JOIN feeds f ON f.key = t.feed LEFT JOIN people p ON p.id = t.person";

/// In place of how many others get an answer: nobody reads one.
const DEAF: i64 = -1;

fn talk(row: &rusqlite::Row<'_>) -> Result<Talk> {
    let (kinds, things): (String, Option<String>) = (row.get(2)?, row.get(13)?);
    let (feed, kind): (String, _) = (row.get(1)?, talk_kind(&kinds));
    // A talk with an agent is of one computer alone, and so is the number of a card. A meeting is known by its words.
    let named = matches!(kind, Kind::Mail | Kind::Message | Kind::Service) && feed != nova_model::MAIL;
    let twin = if kind == Kind::Meeting { row.get::<_, Option<String>>(21)? } else { None };
    let others = row.get::<_, Option<i64>>(25)?;
    let met = |who: String| -> Result<Box<Met>> {
        let who = serde_json::from_str(&who).unwrap_or_default();
        Ok(Box::new(Met { who, long: row.get(22)?, broke: row.get(23)? }))
    };
    Ok(Talk {
        id: row.get(0)?,
        same: if named { row.get(17)? } else { twin.unwrap_or_default() },
        feed,
        kind,
        // Whoever keeps the cards knows.
        card: None,
        title: row.get(3)?,
        who: row.get(4)?,
        line: row.get(5)?,
        at: row.get(6)?,
        many: row.get(7)?,
        mine: row.get(18)?,
        answer_at: row.get(19)?,
        hit_mine: None,
        hit_who: None,
        stand: stand(row.get(8)?),
        waits: row.get(9)?,
        bulk: row.get(10)?,
        others: others.and_then(|it| it.try_into().ok()),
        deaf: others == Some(DEAF),
        alone: row.get::<_, Option<bool>>(26)? == Some(true),
        until: row.get(11)?,
        url: row.get(12)?,
        thing: things.and_then(|it| it.parse().ok()),
        topic: row.get(14)?,
        worth: row.get(15)?,
        why: row.get(16)?,
        met: row.get::<_, Option<String>>(24)?.map(met).transpose()?,
        asks: row.get::<_, Option<String>>(20)?.and_then(|it| rules::question(&it)).unwrap_or_default(),
    })
}

fn person(w: &Transaction<'_>, handle: &str, name: &str) -> Result<Option<i64>> {
    let handle = handle.trim().to_lowercase();
    if handle.is_empty() {
        return Ok(None);
    }
    let name = if name.trim().is_empty() { handle.as_str() } else { name.trim() };
    // A name is better than an address, whichever came first.
    w.prepare_cached(
        "INSERT INTO people (handle, name) VALUES (?1, ?2) ON CONFLICT (handle) DO UPDATE SET name = excluded.name
         WHERE people.name = people.handle AND excluded.name <> people.handle",
    )?
    .execute(params![handle, name])?;
    w.prepare_cached("SELECT id FROM people WHERE handle = ?")?.query_row([handle], |r| r.get(0)).optional()
}

/// Of nobody whom nothing here knows any more the name stays.
fn person_goes(w: &Transaction<'_>, id: i64) -> Result<()> {
    w.prepare_cached(
        "DELETE FROM people WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM habits WHERE person = ?1) AND NOT EXISTS (SELECT 1 FROM entries WHERE person = ?1)
         AND NOT EXISTS (SELECT 1 FROM people WHERE same = ?1)",
    )?
    .execute([id])
    .map(drop)
}

fn talk_goes(w: &Transaction<'_>, id: i64) -> Result<()> {
    let people: Vec<i64> = w
        .prepare_cached("SELECT DISTINCT person FROM entries WHERE talk = ? AND person IS NOT NULL")?
        .query_map([id], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for of in [
        "facts WHERE talk",
        "was WHERE talk",
        "given WHERE talk",
        "ruled WHERE talk",
        "entries WHERE talk",
        "talks WHERE id",
    ] {
        w.prepare_cached(&format!("DELETE FROM {of} = ?"))?.execute([id])?;
    }
    people.into_iter().try_for_each(|it| person_goes(w, it))
}

/// The talk is then as if it had never been said. With the last one the talk goes.
fn entry_goes(w: &Transaction<'_>, id: i64) -> Result<()> {
    let (talk, who): (i64, Option<i64>) = w
        .prepare_cached("SELECT talk, person FROM entries WHERE id = ?")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    w.prepare_cached("DELETE FROM entries WHERE id = ?")?.execute([id])?;
    latest(w, talk)?;
    who.map_or(Ok(()), |it| person_goes(w, it))
}

/// It says what its last message says. With none it goes.
fn latest(w: &Transaction<'_>, talk: i64) -> Result<()> {
    let last = w
        .prepare_cached(
            "SELECT at, text, mine, bulk, machine FROM entries WHERE talk = ? ORDER BY at DESC, id DESC LIMIT 1",
        )?
        .query_row([talk], |r| {
            Ok((
                r.get::<_, Ms>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<bool>>(3)?,
                r.get::<_, Option<bool>>(4)?,
            ))
        })
        .optional()?;
    let Some((at, text, mine, bulk, machine)) = last else {
        return talk_goes(w, talk);
    };
    let title: String = w.query_row("SELECT title FROM talks WHERE id = ?", [talk], |r| r.get(0))?;
    let words = preview::line(&text, &title);
    w.prepare_cached(
        "UPDATE talks SET many = (SELECT count(*) FROM entries WHERE talk = ?1), stand = max(stand, ?4),
         waits = waits AND NOT ?4 AND line = ?3,
         at = ?2, line = ?3, mine = ?4, known = 1, bulk = coalesce(?5, bulk), machine = coalesce(?6, machine),
         person = (SELECT person FROM entries WHERE talk = ?1 AND mine = 0 ORDER BY at DESC, id DESC LIMIT 1)
         WHERE id = ?1",
    )?
    .execute(params![talk, at, words, mine, bulk, machine])?;
    waits_for(w, talk)
}

/// What was done with this talk at that time is taken back, and somebody waited in it then. A line of theirs that came in
/// since let that go. They wait again, unless the person has answered or the last word says that it is over.
fn asks_again(w: &Connection, talk: i64, since: Ms) -> Result<()> {
    let last: Option<String> = w
        .prepare_cached(
            "SELECT e.text FROM talks t JOIN entries e ON e.talk = t.id
             WHERE t.id = ?1 AND t.waits = 0 AND t.mine = 0 AND (t.said < 3 OR t.worth)
             AND NOT EXISTS (SELECT 1 FROM entries WHERE talk = ?1 AND mine = 1 AND at >= ?2)
             ORDER BY e.at DESC, e.id DESC LIMIT 1",
        )?
        .query_row([talk, since], |r| r.get(0))
        .optional()?;
    if last.is_some_and(|it| !rules::is_over(&it)) {
        w.prepare_cached("UPDATE talks SET waits = 1 WHERE id = ?")?.execute([talk])?;
    }
    Ok(())
}

/// Says anew since when somebody owes the person an answer there.
fn waits_for(w: &Connection, talk: i64) -> Result<()> {
    let due = rules::answer_due(w, talk)?;
    w.prepare_cached("UPDATE talks SET answer_at = ?2 WHERE id = ?1 AND answer_at IS NOT ?2")?
        .execute(params![talk, due])
        .map(drop)
}

/// Of one talk so many letters are marked as read, the newest.
const MARKED: i64 = 50;
/// So long a mailbox that nobody reaches is waited for.
const WAITS_FOR_IT: Ms = 30 * 86_400_000;

impl Brain {
    pub fn open(file: &Path) -> Result<Self> {
        // Other people's words lie in it, and in what SQLite puts beside it, which gets the same rights.
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            _ = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(file);
            _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
        }
        let db = Connection::open(file)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > VERSION {
            let why = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN);
            return Err(Error::SqliteFailure(why, Some("it was changed by a newer version of Nova".into())));
        }
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.set_prepared_statement_cache_capacity(48);
        db.execute_batch(include_str!("schema.sql"))?;
        // One from before that was asked: nobody has said yes to it, and to a mailbox in here neither.
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('feeds') WHERE name = 'asks'", [], |r| r.get(0))? {
            db.execute_batch(
                "BEGIN; ALTER TABLE feeds ADD COLUMN asks INTEGER NOT NULL DEFAULT 0;
                 UPDATE feeds SET agents = 0 WHERE key LIKE 'mail:%'; COMMIT;",
            )?;
        }
        // Before that a question mark anywhere in a letter was enough to say that somebody waits for the person.
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('feeds') WHERE name = 'away'", [], |r| r.get(0))? {
            db.execute_batch(
                "BEGIN; ALTER TABLE feeds ADD COLUMN away INTEGER NOT NULL DEFAULT 0;
                 UPDATE talks SET waits = 0 WHERE waits = 1; COMMIT;",
            )?;
        }
        if db
            .query_row("SELECT count(*) = 0 FROM pragma_table_info('people') WHERE name = 'wrote'", [], |r| r.get(0))?
        {
            let w = db.unchecked_transaction()?;
            w.execute_batch("ALTER TABLE people ADD COLUMN wrote INTEGER NOT NULL DEFAULT 0")?;
            rules::begin(&w)?;
            w.commit()?;
        }
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('talks') WHERE name = 'worth'", [], |r| r.get(0))? {
            db.execute_batch(
                "BEGIN; ALTER TABLE people ADD COLUMN worth INTEGER; ALTER TABLE facts ADD COLUMN told INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE talks ADD COLUMN worth INTEGER NOT NULL DEFAULT 1; ALTER TABLE talks ADD COLUMN said INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE talks ADD COLUMN why TEXT NOT NULL DEFAULT ''; ALTER TABLE talks ADD COLUMN brief INTEGER NOT NULL DEFAULT 0;
                 UPDATE talks SET worth = 0 WHERE bulk = 1 AND waits = 0; COMMIT;",
            )?;
        }
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('talks') WHERE name = 'read'", [], |r| r.get(0))? {
            db.execute_batch("ALTER TABLE talks ADD COLUMN read INTEGER NOT NULL DEFAULT 0;")?;
        }
        // Who wrote last, when an answer is due, and whether that is worked out. For what is from before `sorts_old` does it,
        // beside everything else: there can be hundreds of thousands of letters.
        for (table, column) in [
            ("talks", "mine INTEGER NOT NULL DEFAULT 0"),
            ("talks", "answer_at INTEGER"),
            ("talks", "known INTEGER NOT NULL DEFAULT 0"),
            // Of the letters from before nobody knows these: they are no question that waits until they are read again.
            ("entries", "bulk INTEGER"),
            ("entries", "machine INTEGER"),
            ("entries", "whom INTEGER"),
            ("entries", "re INTEGER"),
            // How many more an answer to all goes to, or that nobody reads one.
            ("entries", "others INTEGER"),
            // A person wrote it to this person alone.
            ("entries", "alone INTEGER"),
            // Of a meeting: how long it took, whether it broke off, and what every computer calls it that has it.
            ("talks", "long INTEGER"),
            ("talks", "broke INTEGER NOT NULL DEFAULT 0"),
            ("talks", "twin TEXT"),
            // Whether somebody waited in it, for what was done with it. Older ones do not say it.
            ("was", "waits INTEGER NOT NULL DEFAULT 0"),
        ] {
            let name = column.split(' ').next();
            let there = db.query_row(
                "SELECT count(*) > 0 FROM pragma_table_info(?) WHERE name = ?",
                params![table, name],
                |r| r.get::<_, bool>(0),
            )?;
            if !there {
                db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column};"))?;
            }
        }
        db.execute_batch(include_str!("counts.sql"))?;
        // What was done before that knows only what was. It is taken back whole.
        if db.query_row("SELECT count(*) = 0 FROM pragma_table_info('was') WHERE name = 'says'", [], |r| r.get(0))? {
            db.execute_batch(
                "BEGIN; ALTER TABLE was ADD COLUMN set_stand INTEGER; ALTER TABLE was ADD COLUMN set_topic TEXT;
                 ALTER TABLE was ADD COLUMN says TEXT NOT NULL DEFAULT ''; COMMIT;",
            )?;
        }
        if version == 0 {
            db.pragma_update(None, "user_version", VERSION)?;
        }
        let turned = Arc::new(AtomicU64::new(0));
        let turns = turned.clone();
        db.create_scalar_function("turned", 0, FunctionFlags::SQLITE_UTF8, move |_| {
            turns.fetch_add(1, Relaxed);
            Ok(0)
        })?;
        let placed = Arc::new(Mutex::new(None));
        let all = placed.clone();
        db.create_scalar_function("placed", 2, FunctionFlags::SQLITE_UTF8, move |it| {
            let mut all: MutexGuard<'_, Placed> = all.lock().unwrap_or_else(PoisonError::into_inner);
            match (it.get::<Option<i64>>(0)?, it.get::<Option<i64>>(1)?) {
                (Some(entry), Some(talk)) => all.iter_mut().for_each(|all| places(all, entry, talk)),
                // One went to another talk, and that can still be taken back. All of it is read again.
                _ => *all = None,
            }
            Ok(0)
        })?;
        db.create_aggregate_function("numbers", 1, FunctionFlags::SQLITE_UTF8, Numbers)?;
        db.execute_batch(TURNS)?;
        Ok(Self { db, file: file.into(), turned, placed: Some(placed), spaces: HashMap::new(), agents: HashSet::new() })
    }

    /// The same file once more, for a question that may take a while.
    pub fn beside(&self) -> Result<Self> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(&self.file, flags)?;
        db.create_aggregate_function("numbers", 1, FunctionFlags::SQLITE_UTF8, Numbers)?;
        Ok(Self {
            db,
            file: self.file.clone(),
            turned: Arc::default(),
            placed: None,
            spaces: HashMap::new(),
            agents: HashSet::new(),
        })
    }

    /// Works out for so many conversations from before who wrote last in them, the newest first. True: there are more.
    pub fn sorts_old(&mut self, many: usize) -> Result<bool> {
        let w = self.db.transaction()?;
        let all = w
            .prepare_cached(
                "SELECT id, coalesce((SELECT mine FROM entries WHERE talk = t.id ORDER BY at DESC, id DESC LIMIT 1), 0)
                 FROM talks t WHERE known = 0 ORDER BY at DESC LIMIT ?",
            )?
            .query_map([many as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)))?
            .collect::<Result<Vec<_>>>()?;
        for (id, mine) in &all {
            let due = if *mine { rules::answer_due(&w, *id)? } else { None };
            w.prepare_cached(
                "UPDATE talks SET mine = ?2, answer_at = ?3, known = 1, waits = waits AND NOT ?2, stand = max(stand, ?2) WHERE id = ?1",
            )?
            .execute(params![id, mine, due])?;
        }
        w.commit()?;
        let more = all.len() == many;
        if !more && !all.is_empty() {
            // Nothing says any more that it goes on.
            self.turned.fetch_add(1, Relaxed);
        }
        Ok(more)
    }

    /// Another number when something in it is another one than at the last call.
    pub fn turned(&self) -> u64 {
        self.turned.load(Relaxed)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// What it has of its file in memory goes. The next question reads the file through its map and is no slower.
    pub fn rests(&self) {
        _ = self.db.release_memory();
    }

    /// It is there from now on. What the person chose about it stays.
    pub fn feed(&mut self, key: &str, kind: Kind, name: &str, place: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO feeds (key, kind, name, place, agents) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (key) DO UPDATE SET name = excluded.name,
             cursor = CASE WHEN place = excluded.place THEN cursor ELSE '' END, place = excluded.place",
            params![key, kind_name(kind), name, place, kind == Kind::Agent],
        )?;
        Ok(())
    }

    /// What the site is called where one finds these letters.
    pub fn is_on(&mut self, key: &str, site: &str) -> Result<()> {
        self.db.execute("UPDATE feeds SET place = ?2 WHERE key = ?1 AND place <> ?2", [key, site]).map(drop)
    }

    pub fn place(&self, key: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT place FROM feeds WHERE key = ?", [key], |r| r.get(0)).optional()
    }

    /// All that came of it goes with it.
    pub fn drop_feed(&mut self, key: &str) -> Result<()> {
        let w = self.db.transaction()?;
        w.execute("DELETE FROM facts WHERE talk IN (SELECT id FROM talks WHERE feed = ?)", [key])?;
        w.execute("DELETE FROM was WHERE talk IN (SELECT id FROM talks WHERE feed = ?)", [key])?;
        w.execute("DELETE FROM given WHERE talk IN (SELECT id FROM talks WHERE feed = ?)", [key])?;
        w.execute("DELETE FROM ruled WHERE talk IN (SELECT id FROM talks WHERE feed = ?)", [key])?;
        w.execute("DELETE FROM talks WHERE feed = ?", [key])?;
        w.execute("DELETE FROM entries WHERE feed = ?", [key])?;
        w.execute("DELETE FROM marks WHERE feed = ?", [key])?;
        w.execute("DELETE FROM feeds WHERE key = ?", [key])?;
        w.execute(
            "DELETE FROM people WHERE id NOT IN (SELECT person FROM entries WHERE person IS NOT NULL)
             AND id NOT IN (SELECT same FROM people WHERE same IS NOT NULL)",
            [],
        )?;
        // The number of somebody who is gone can be that of the next one who writes.
        w.execute("DELETE FROM habits WHERE person NOT IN (SELECT id FROM people)", [])?;
        w.commit()
    }

    /// Where it came from is connected no more, or is again. What came of it stays in the file, and meanwhile nobody sees or
    /// counts it. The person says anew whether agents may read it.
    pub fn is_away(&mut self, key: &str, away: bool) -> Result<()> {
        self.db
            .execute(
                "UPDATE feeds SET away = ?2, agents = agents AND NOT ?2, asks = asks AND NOT ?2 WHERE key = ?1 AND away <> ?2",
                params![key, away],
            )
            .map(drop)
    }

    pub fn lets_agents(&mut self, key: &str, may: bool) -> Result<()> {
        self.db.execute("UPDATE feeds SET agents = ?2, asks = asks AND ?2 WHERE key = ?1", params![key, may]).map(drop)
    }

    /// What a person calls the kinds of what agents may read there, but for their own talks. A service has a name.
    pub fn open_to_agents(&self) -> Result<Vec<String>> {
        self.db
            .prepare_cached(
                "SELECT DISTINCT CASE kind WHEN 'mail' THEN 'mail' WHEN 'message' THEN 'messages' WHEN 'meeting' THEN 'meetings'
                 ELSE name END AS says FROM feeds WHERE agents = 1 AND away = 0 AND kind <> 'agent' ORDER BY kind = 'service', says",
            )?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    /// What is new there goes to a model once a day. Only where agents may read.
    pub fn lets_ask(&mut self, key: &str, may: bool) -> Result<()> {
        self.db.execute("UPDATE feeds SET asks = agents AND ?2 WHERE key = ?1", params![key, may]).map(drop)
    }

    pub fn cursor(&self, key: &str) -> Result<String> {
        let had = self.db.query_row("SELECT cursor FROM feeds WHERE key = ?", [key], |r| r.get(0)).optional()?;
        Ok(had.unwrap_or_default())
    }

    /// Somebody looked there. `wrong`: and why it brought nothing.
    pub fn looked(&mut self, key: &str, now: Ms, wrong: &str) -> Result<()> {
        self.db.execute("UPDATE feeds SET looked = ?2, wrong = ?3 WHERE key = ?1", params![key, now, wrong]).map(drop)
    }

    /// Takes a talk a message at a time. Failure leaves its cursor where it was.
    pub fn put_messages(
        &mut self,
        feed: &str,
        messages: impl Iterator<Item = Came>,
        cursor: Option<&str>,
        now: Ms,
    ) -> Result<usize> {
        self.put_all(feed, &mut messages.map(Cow::Owned), cursor, now)
    }

    /// Takes in what came, and how far that was, in one step: what is cut off in between comes again, and is there
    /// once. Gives how many new messages came from others.
    pub fn put(&mut self, feed: &str, all: &[Came], cursor: Option<&str>, now: Ms) -> Result<usize> {
        self.put_all(feed, &mut all.iter().map(Cow::Borrowed), cursor, now)
    }

    fn put_all(
        &mut self,
        feed: &str,
        all: &mut dyn Iterator<Item = Cow<'_, Came>>,
        cursor: Option<&str>,
        now: Ms,
    ) -> Result<usize> {
        let w = self.db.transaction()?;
        let kinds: String = w.query_row("SELECT kind FROM feeds WHERE key = ?", [feed], |r| r.get(0))?;
        let kind = talk_kind(&kinds);
        let agent = kind == Kind::Agent;
        let mut fresh = 0;
        let at_work = learns::AtWork { spaces: &self.spaces, agents: &self.agents, now, names: OnceCell::new() };
        let mut answered = HashSet::new();
        for mut message in all {
            let it = message.as_ref();
            let had = || {
                w.prepare_cached("SELECT text FROM entries WHERE feed = ? AND ext = ?")?
                    .query_row([feed, &it.ext], |r| r.get::<_, String>(0))
                    .optional()
            };
            let had = if it.part { had()? } else { None };
            let whole = had.map(|had| lines(&had, &it.text));
            let text = cut(whole.as_deref().unwrap_or(&it.text), LONG);
            let who = person(&w, &it.handle, &it.name)?;
            let find = |way: &str, by: &str| {
                w.prepare_cached(&format!("SELECT id, stand, at, ?3 NOT IN ('', title) FROM talks WHERE {way}"))?
                    .query_row([feed, by, &it.title], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?))
                    })
                    .optional()
            };
            let mut had = find("feed = ?1 AND ext = ?2", &it.talk)?;
            // Its mailbox says which conversation it is in, also when the letter itself does not say it.
            if let (None, Kind::Mail, Some(url)) = (had, kind, &it.url) {
                had = find("url = ?2 AND feed = ?1 ORDER BY id LIMIT 1", url)?;
            }
            let old = it.at < now - OLD;
            let id = match had {
                Some((id, ..)) => id,
                None => {
                    let begins = if old || agent { Stand::Done } else { Stand::Seen };
                    w.prepare_cached("INSERT INTO talks (feed, ext, title, at, stand) VALUES (?, ?, ?, 0, ?)")?
                        .execute(params![feed, it.talk, it.title, number(begins)])?;
                    w.last_insert_rowid()
                }
            };
            let robot = it.auto || machine(&it.handle);
            let back = if it.back.is_empty() { &it.handle } else { &it.back };
            let others = it.others.map(|many| if !it.mine && machine(back) { DEAF } else { many.into() });
            let alone = it.alone && !it.mine && !it.bulk && !robot && !is_place(&it.handle);
            let whom_all = it.mine.then_some(it.to.len() as i64);
            let new = w
                .prepare_cached(
                    "INSERT INTO entries (talk, feed, ext, person, mine, at, text, bulk, machine, whom, re, others, alone) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                     ON CONFLICT (feed, ext) DO NOTHING",
                )?
                .execute(params![id, feed, it.ext, who, it.mine, it.at, text, it.bulk, robot, whom_all, it.re, others, alone])?
                > 0;
            if !new && others.is_some() {
                w.prepare_cached("UPDATE entries SET others = ?3 WHERE feed = ?1 AND ext = ?2 AND others IS NOT ?3")?
                    .execute(params![feed, it.ext, others])?;
            }
            if !new && (it.alone || others.is_some()) {
                w.prepare_cached("UPDATE entries SET alone = ?3 WHERE feed = ?1 AND ext = ?2 AND alone IS NOT ?3")?
                    .execute(params![feed, it.ext, alone])?;
            }
            // A copy from the inbox may have an alias. The Sent folder is stronger evidence in either order.
            let mut corrected = false;
            if !new && kind == Kind::Mail {
                let (mine, at): (bool, Ms) = w
                    .prepare_cached("SELECT mine, at FROM entries WHERE feed = ? AND ext = ?")?
                    .query_row(params![feed, it.ext], |r| Ok((r.get(0)?, r.get(1)?)))?;
                if it.mine && !mine {
                    corrected = true;
                    w.prepare_cached("UPDATE entries SET mine = 1, person = NULL WHERE feed = ? AND ext = ?")?
                        .execute(params![feed, it.ext])?;
                }
                if mine && !it.mine || it.at != at {
                    let copy = message.to_mut();
                    copy.mine |= mine;
                    copy.at = at;
                }
            }
            let it = message.as_ref();
            let text = cut(whole.as_deref().unwrap_or(&it.text), LONG);
            let other = !new
                && w.prepare_cached("UPDATE entries SET text = ?3, bulk = ?4, machine = ?5, whom = coalesce(?6, whom) WHERE feed = ?1 AND ext = ?2 AND (text, bulk, machine) IS NOT (?3, ?4, ?5)")?
                    .execute(params![feed, it.ext, text, it.bulk, robot, whom_all])?
                    > 0;
            let mut whom = None;
            if new && it.mine && !agent {
                rules::knows(&w, id)?;
                if !old && kind == Kind::Mail {
                    answered.insert(id);
                }
                for to in &it.to {
                    if let Some(to) = person(&w, to, "")? {
                        whom = whom.or(Some(to));
                        w.prepare_cached("UPDATE people SET wrote = 1 WHERE id = ?")?.execute([to])?;
                    }
                }
            }
            // The person read it there, or put it away there.
            let latest = match had {
                // A letter has whole seconds, so two of one talk can have the same time. What is only read again is not its last
                // word when another one came after it, or the talk says now this and now that with each look.
                Some((_, _, at, _)) if !new && it.at == at => w
                    .prepare_cached(
                        "SELECT NOT EXISTS (SELECT 1 FROM entries WHERE talk = ?1 AND at = ?2
                         AND id > (SELECT id FROM entries WHERE feed = ?3 AND ext = ?4))",
                    )?
                    .query_row(params![id, at, feed, it.ext], |r| r.get(0))?,
                Some((_, _, at, _)) => it.at >= at,
                None => true,
            };
            let was = had.map_or(Stand::Seen, |it| stand(it.1));
            let now_stands = match () {
                // Once: whoever opens it again has it open.
                () if it.over => (new || other).then_some(Stand::Done),
                () if agent || old || !latest => None,
                // It was written better, and nobody said anything more.
                () if kind == Kind::Meeting && it.seen => None,
                // The person goes on with it, so it is neither over nor for later any more.
                () if new && it.mine => match was {
                    Stand::Seen => None,
                    Stand::New => Some(Stand::Seen),
                    Stand::Done | Stand::Later => {
                        let since: Option<Ms> = w
                            .prepare_cached(
                                "SELECT at FROM was WHERE talk = ?1 AND set_stand = ?2 ORDER BY batch DESC LIMIT 1",
                            )?
                            .query_row(params![id, number(was)], |r| r.get(0))
                            .optional()?;
                        since.is_none_or(|since| it.at > since).then_some(Stand::Seen)
                    }
                },
                () if new && !it.seen => Some(Stand::New),
                () if new && was != Stand::New => Some(Stand::Seen),
                () if it.seen && was == Stand::New => Some(Stand::Seen),
                () => None,
            };
            let mut ruled = None;
            if new || latest || now_stands.is_some() {
                let theirs = latest && !it.mine && !agent && !it.over;
                let last =
                    rules::Last { talk: id, person: who, handle: &it.handle, title: &it.title, text, alone: it.alone };
                let asks = theirs && !it.bulk && !robot;
                let asks = asks && it.asks.map_or_else(|| rules::waits(&w, kind, &last), Ok)?;
                let waits = asks || theirs && it.asks.is_none() && rules::still_waits(&w, id, text)?;
                let mut worth = rules::worth(&w, kind, &last, it, robot, waits, &at_work)?;
                ruled = worth.ruled.take().filter(|_| latest);
                let waits = waits && worth.worth;
                // In one step: every index is written once.
                w.prepare_cached(
                    "UPDATE talks SET many = many + ?2, url = coalesce(?3, url), thing = coalesce(?4, thing), space = coalesce(?5, space),
                     bulk = CASE WHEN ?10 THEN ?6 ELSE bulk END, machine = CASE WHEN ?10 THEN ?7 ELSE machine END,
                     title = CASE WHEN ?8 = '' OR NOT ?10 THEN title ELSE ?8 END,
                     stand = max(coalesce(?9, stand), CASE WHEN ?10 THEN ?20 ELSE mine END), until = CASE WHEN ?9 IS NULL THEN until END,
                     at = CASE WHEN ?10 AND ?15 THEN ?11 ELSE at END, person = CASE WHEN ?10 THEN coalesce(?12, person, ?21) ELSE coalesce(person, ?21) END,
                     line = CASE WHEN ?10 THEN ?13 ELSE line END, mine = CASE WHEN ?10 THEN ?20 ELSE mine END,
                     known = CASE WHEN ?10 THEN 1 ELSE known END,
                     waits = CASE WHEN ?10 THEN ?14 AND (?18 = 3 OR said < 3 OR worth) ELSE waits END,
                     brief = CASE WHEN ?10 THEN ?16 ELSE brief END,
                     worth = CASE WHEN ?10 AND (?18 = 3 OR said < 2 OR ?15 AND said = 2) THEN ?17 ELSE worth END,
                     why = CASE WHEN ?10 AND (?18 = 3 OR said < 2 OR ?15 AND said = 2) THEN ?19 ELSE why END,
                     said = CASE WHEN ?10 AND (?18 = 3 OR said < 2 OR ?15 AND said = 2) THEN ?18 ELSE said END WHERE id = ?1",
                )?
                .execute(params![
                    id,
                    new,
                    it.url,
                    it.thing,
                    it.space,
                    it.bulk,
                    robot,
                    it.title,
                    now_stands.map(number),
                    latest,
                    it.at,
                    who.filter(|_| !it.mine),
                    preview::line(text, &it.title),
                    waits,
                    // What is only read again goes nowhere.
                    new || other,
                    rules::brief(&it.title, text),
                    worth.worth,
                    worth.said,
                    worth.why,
                    it.mine,
                    whom
                ])?;
            }
            if (new || other || corrected) && matches!(kind, Kind::Mail | Kind::Message) {
                waits_for(&w, id)?;
            }
            // It can be the answer to what they were asked in another conversation.
            if new && !it.mine && it.re && kind == Kind::Mail && !it.title.is_empty() {
                w.prepare_cached(
                    "UPDATE talks SET answer_at = NULL WHERE feed = ?1 AND title = ?2 AND id <> ?3 AND at < ?4 AND answer_at IS NOT NULL",
                )?
                .execute(params![feed, it.title, id, it.at])?;
            }
            if let Some(it) = ruled {
                w.prepare_cached("INSERT OR REPLACE INTO ruled (talk, worth, said, why) VALUES (?, ?, ?, ?)")?
                    .execute(params![id, it.worth, it.said, it.why])?;
            }
            if had.is_some_and(|it| it.3) {
                w.prepare_cached(&format!("{INDEX} WHERE e.talk = ? ORDER BY e.at DESC LIMIT 200"))?.execute([id])?;
            }
            if new || other || corrected {
                w.prepare_cached(&format!("{INDEX} WHERE e.feed = ? AND e.ext = ?"))?.execute([feed, &it.ext])?;
            }
            fresh += usize::from(new && !it.mine);
        }
        if let Some(cursor) = cursor {
            w.execute("UPDATE feeds SET cursor = ?2 WHERE key = ?1", [feed, cursor])?;
        }
        let mut people = HashSet::new();
        for talk in answered {
            let mut of = w.prepare_cached(
                "SELECT DISTINCT person FROM entries WHERE talk = ? AND person IS NOT NULL AND mine = 0",
            )?;
            people.extend(of.query_map([talk], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>>>()?);
        }
        learns::weighs(&w, &people, None, now)?;
        w.commit()?;
        Ok(fresh)
    }

    /// What its source calls this talk, where it is on the web, and what its messages are called: that which it is named
    /// after first, and then from the newest on.
    pub fn named(&self, id: i64) -> Result<Option<(String, String, Option<String>, Vec<String>)>> {
        let mut talk = self.db.prepare_cached("SELECT feed, ext, url FROM talks WHERE id = ?")?;
        let it = talk.query_row([id], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?))).optional()?;
        let Some((feed, ext, url)) = it else { return Ok(None) };
        let mut all = vec![ext.clone()];
        let mut sql = self
            .db
            .prepare_cached("SELECT ext FROM entries WHERE talk = ?1 AND ext <> ?2 ORDER BY at DESC, id DESC")?;
        for it in sql.query_map(params![id, ext], |r| r.get(0))? {
            all.push(it?);
        }
        Ok(Some((feed, ext, url, all)))
    }

    /// Of a letter: its source, and what it is called there.
    pub fn letter(&self, entry: i64) -> Result<Option<(String, String)>> {
        let mut one = self.db.prepare_cached("SELECT feed, ext FROM entries WHERE id = ?")?;
        one.query_row([entry], |r| Ok((r.get(0)?, r.get(1)?))).optional()
    }

    /// Where it is on the web is known now.
    pub fn is_at(&mut self, id: i64, url: &str) -> Result<()> {
        self.db.execute("UPDATE talks SET url = ?2 WHERE id = ?1 AND url IS NOT ?2", params![id, url]).map(drop)
    }

    /// These belong to this talk, as their mailbox says. What stood as a talk of its own and is none is one with it.
    pub fn joins(&mut self, id: i64, all: &[Came], now: Ms) -> Result<()> {
        let Some((feed, ext, ..)) = self.named(id)? else { return Ok(()) };
        let all: Vec<_> = all.iter().map(|it| Came { talk: ext.clone(), ..it.clone() }).collect();
        self.put(&feed, &all, None, now)?;
        let w = self.db.transaction()?;
        let how = |talk: i64| -> Result<(Ms, bool)> {
            w.query_row("SELECT at, waits FROM talks WHERE id = ?", [talk], |r| Ok((r.get(0)?, r.get(1)?)))
        };
        // Whoever had the newest message says whether somebody waits. And a question is still open that nobody answered since,
        // that was not cleared, and of which the last word does not say that it is over.
        let open = |talk: i64| -> Result<Option<Ms>> {
            w.query_row("SELECT at FROM talks WHERE id = ? AND waits AND stand < 3", [talk], |r| r.get(0)).optional()
        };
        let (mut newest, mut from) = (how(id)?, std::collections::BTreeSet::new());
        let mut asked = open(id)?;
        for it in &all {
            let had: Option<(i64, i64)> = w
                .prepare_cached("SELECT id, talk FROM entries WHERE feed = ? AND ext = ? AND talk <> ?")?
                .query_row(params![feed, it.ext, id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((entry, talk)) = had else { continue };
            if from.insert(talk) {
                (newest, asked) = (newest.max(how(talk)?), asked.max(open(talk)?));
                // What was open there is open here.
                w.execute(
                    "UPDATE talks SET stand = min(stand, (SELECT stand FROM talks WHERE id = ?2)) WHERE id = ?1",
                    [id, talk],
                )?;
            }
            w.execute("UPDATE entries SET talk = ?2 WHERE id = ?1", [entry, id])?;
        }
        if !from.is_empty() {
            from.iter().chain([&id]).try_for_each(|it| latest(&w, *it))?;
            let last: Option<String> = w
                .query_row("SELECT text FROM entries WHERE talk = ? ORDER BY at DESC, id DESC LIMIT 1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            let asked = asked.filter(|_| !last.is_some_and(|it| rules::is_over(&it)));
            w.execute(
                "UPDATE talks SET waits = NOT mine AND (?2 OR ?3 IS NOT NULL
                 AND NOT EXISTS (SELECT 1 FROM entries WHERE talk = ?1 AND mine = 1 AND at >= ?3)) WHERE id = ?1",
                params![id, newest.1, asked],
            )?;
        }
        w.commit()
    }

    /// All of one talk as it is now. What is not in it any more goes.
    pub fn replace(&mut self, feed: &str, talk: &str, all: &[Came], now: Ms) -> Result<usize> {
        let new = self.put(feed, all, None, now)?;
        let w = self.db.transaction()?;
        let had: Vec<(i64, String)> = w
            .prepare("SELECT e.id, e.ext FROM entries e JOIN talks t ON t.id = e.talk WHERE t.feed = ? AND t.ext = ?")?
            .query_map([feed, talk], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let there: std::collections::HashSet<_> = all.iter().map(|it| it.ext.as_str()).collect();
        for (id, _) in had.iter().filter(|it| !there.contains(it.1.as_str())) {
            entry_goes(&w, *id)?;
        }
        w.commit()?;
        Ok(new)
    }

    /// All of one meeting as it is written now: also who said what, when their program has found better names for them. It
    /// stays where the person put it, unless more was said since.
    pub fn meeting(&mut self, feed: &str, talk: &str, all: &[Came], met: &Met, twin: &str, now: Ms) -> Result<()> {
        self.replace(feed, talk, all, now)?;
        let w = self.db.transaction()?;
        let id: Option<i64> =
            w.query_row("SELECT id FROM talks WHERE feed = ? AND ext = ?", [feed, talk], |r| r.get(0)).optional()?;
        let Some(id) = id else { return Ok(()) };
        let mut gone = HashSet::new();
        for it in all {
            let who = person(&w, &it.handle, &it.name)?;
            let had: Option<i64> = w
                .prepare_cached("SELECT person FROM entries WHERE feed = ? AND ext = ?")?
                .query_row([feed, &it.ext], |r| r.get(0))?;
            w.prepare_cached(
                "UPDATE entries SET at = ?3, person = ?4 WHERE feed = ?1 AND ext = ?2 AND (at, person) IS NOT (?3, ?4)",
            )?
            .execute(params![feed, it.ext, it.at, who])?;
            if had != who {
                gone.extend(had);
                w.prepare_cached(&format!("{INDEX} WHERE e.feed = ? AND e.ext = ?"))?.execute([feed, &it.ext])?;
            }
        }
        gone.into_iter().try_for_each(|it| person_goes(&w, it))?;
        latest(&w, id)?;
        w.execute(
            "UPDATE talks SET long = ?2, broke = ?3, twin = ?4 WHERE id = ?1",
            params![id, met.long, met.broke, twin],
        )?;
        w.commit()
    }

    /// The meeting with these words: what its talk is called, when it was over, and whether it says how long it took.
    pub fn met_as(&self, feed: &str, twin: &str) -> Result<Option<(String, Ms, bool)>> {
        self.db
            .prepare_cached("SELECT ext, at, long IS NOT NULL FROM talks WHERE feed = ? AND twin = ? LIMIT 1")?
            .query_row([feed, twin], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
    }

    /// Whether some line of these was said in this talk already.
    pub fn shares(&self, feed: &str, talk: &str, all: &[Came]) -> Result<bool> {
        let lines: HashSet<_> = all.iter().flat_map(|it| it.text.lines()).filter(|it| it.len() > SAYS).collect();
        let mut had = self.db.prepare_cached(
            "SELECT e.text FROM talks t JOIN entries e ON e.talk = t.id WHERE t.feed = ? AND t.ext = ?",
        )?;
        let mut had = had.query([feed, talk])?;
        while let Some(row) = had.next()? {
            if row.get_ref(0)?.as_str()?.lines().any(|it| lines.contains(it)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// These were deleted where they come from. All that is kept of them goes, also what was learned from them.
    pub fn gone(&mut self, feed: &str, talks: &[String], entries: &[String]) -> Result<()> {
        let w = self.db.transaction()?;
        let id = |sql: &str, ext: &str| -> Result<Option<i64>> {
            w.prepare_cached(sql)?.query_row([feed, ext], |r| r.get(0)).optional()
        };
        for ext in talks {
            if let Some(id) = id("SELECT id FROM talks WHERE feed = ? AND ext = ?", ext)? {
                talk_goes(&w, id)?;
            }
        }
        for ext in entries {
            if let Some(id) = id("SELECT id FROM entries WHERE feed = ? AND ext = ?", ext)? {
                entry_goes(&w, id)?;
            }
        }
        w.commit()
    }

    /// These talks are in these projects now. Who asks from the one before finds them no more.
    pub fn now_in<'a>(&mut self, feed: &str, all: impl Iterator<Item = (&'a str, &'a str)>) -> Result<()> {
        let w = self.db.transaction()?;
        for (ext, space) in all {
            w.prepare_cached("UPDATE talks SET space = ?3 WHERE feed = ?1 AND ext = ?2 AND space IS NOT ?3")?
                .execute([feed, ext, space])?;
        }
        w.commit()
    }

    /// Only these talks are there still. Whatever was missed goes now.
    pub fn only(&mut self, feed: &str, there: impl Fn(&str) -> bool) -> Result<()> {
        let mut all: Vec<String> = self
            .db
            .prepare_cached("SELECT ext FROM talks WHERE feed = ?")?
            .query_map([feed], |r| r.get(0))?
            .collect::<Result<_>>()?;
        all.retain(|it| !there(it));
        if all.is_empty() { Ok(()) } else { self.gone(feed, &all, &[]) }
    }

    /// The person decided it elsewhere in Nova. What came after that is still open.
    pub fn decided(&mut self, feed: &str, url: &str) -> Result<usize> {
        self.stands(feed, url, 3)
    }

    /// And took that back. Whoever does that has read it.
    pub fn taken_back(&mut self, feed: &str, url: &str) -> Result<usize> {
        self.stands(feed, url, 1)
    }

    /// Done is 3, and all before that is open.
    fn stands(&mut self, feed: &str, url: &str, to: i64) -> Result<usize> {
        let w = self.db.transaction()?;
        let mut done = 0;
        {
            let mut all =
                w.prepare("SELECT id, url FROM talks WHERE feed = ? AND (stand < 3) = (? = 3) AND url IS NOT NULL")?;
            let all: Vec<(i64, String)> =
                all.query_map(params![feed, to], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
            for (id, _) in all.iter().filter(|it| page(&it.1) == page(url)) {
                done += w.execute("UPDATE talks SET stand = ?2, until = NULL WHERE id = ?1", params![id, to])?;
            }
        }
        w.commit()?;
        Ok(done)
    }

    /// All that waits for the person now, the newest first.
    pub fn waiting(&self) -> Result<Vec<Talk>> {
        self.db
            .prepare_cached(&format!(
                "{TALK} WHERE t.waits = 1 AND t.stand < 2 AND f.away = 0 ORDER BY t.at DESC, t.id"
            ))?
            .query_map([], talk)?
            .collect()
    }

    /// The talk in which this letter stands, in whichever mailbox.
    pub fn talk_of(&self, letter: &str) -> Result<Option<i64>> {
        self.db
            .prepare_cached(
                "SELECT e.talk FROM feeds f CROSS JOIN entries e ON e.feed = f.key AND e.ext = ?
                 WHERE f.kind = 'mail' AND f.away = 0 LIMIT 1",
            )?
            .query_row([letter], |r| r.get(0))
            .optional()
    }

    /// The number of this letter in its talk.
    pub fn in_talk(&self, talk: i64, letter: &str) -> Result<Option<i64>> {
        let mut one = self.db.prepare_cached("SELECT id FROM entries WHERE talk = ? AND ext = ?")?;
        one.query_row(params![talk, letter], |r| r.get(0)).optional()
    }

    /// The person was through with this letter elsewhere in Nova. What came in its talk after it is still open.
    pub fn letter_done(&mut self, letter: &str) -> Result<()> {
        let Some(talk) = self.talk_of(letter)? else { return Ok(()) };
        self.db
            .execute(
                "UPDATE talks SET stand = 3, until = NULL WHERE id = ?1 AND at <= (SELECT max(at) FROM entries WHERE talk = ?1 AND ext = ?2)",
                params![talk, letter],
            )
            .map(drop)
    }

    /// And took that back. Whoever does that has read it.
    pub fn letter_back(&mut self, letter: &str) -> Result<()> {
        let Some(talk) = self.talk_of(letter)? else { return Ok(()) };
        self.db.execute("UPDATE talks SET stand = 1, until = NULL WHERE id = ? AND stand = 3", [talk]).map(drop)
    }

    /// Only these still wait there. The others are done.
    pub fn over(&mut self, feed: &str, open: &[String]) -> Result<usize> {
        let w = self.db.transaction()?;
        let had: Vec<(i64, String)> = w
            .prepare("SELECT id, ext FROM talks WHERE feed = ? AND stand < 3")?
            .query_map([feed], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let gone: Vec<_> = had.into_iter().filter(|it| !open.contains(&it.1)).collect();
        for (id, _) in &gone {
            w.execute("UPDATE talks SET stand = 3, until = NULL WHERE id = ?", [id])?;
        }
        w.commit()?;
        Ok(gone.len())
    }

    /// All that was ever taken in, also what is away.
    pub fn keys(&self) -> Result<Vec<String>> {
        self.db.prepare_cached("SELECT key FROM feeds ORDER BY key")?.query_map([], |r| r.get(0))?.collect()
    }

    pub fn feeds(&self, now: Ms) -> Result<Vec<Feed>> {
        let mut all: Vec<Feed> = self
            .db
            .prepare_cached(
                "SELECT key, kind, name, agents, looked, wrong, coalesce(o.many, 0), asks, coalesce(o.worth, 0), coalesce(o.later, 0), iif(kind = 'mail', place, ''), coalesce(o.new, 0),
                 iif(kind IN ('mail','message'), coalesce(o.sent, 0), 0) FROM feeds LEFT JOIN
                 (SELECT feed, sum(n * (stand < 2)) AS many, sum(n * (stand = 2)) AS later, sum(n * (stand = 0)) AS new, sum(n * (stand < 2 AND mine)) AS sent,
                  sum(n * (stand < 2 AND (waits OR worth AND NOT brief))) +
                  (SELECT count(*) FROM talks WHERE feed = c.feed AND stand < 2 AND waits = 0 AND worth = 1 AND brief = 1 AND at > ?) AS worth
                  FROM counts c GROUP BY feed) o ON o.feed = key WHERE away = 0 ORDER BY key",
            )?
            .query_map([now - DAY], |r| {
                let kinds: String = r.get(1)?;
                Ok(Feed {
                    key: r.get(0)?,
                    kind: talk_kind(&kinds),
                    name: r.get(2)?,
                    on: true,
                    agents: r.get(3)?,
                    asks: r.get(7)?,
                    looked: r.get(4)?,
                    wrong: r.get(5)?,
                    open: r.get(6)?,
                    worth: r.get(8)?,
                    later: r.get(9)?,
                    new: r.get(11)?,
                    sent: r.get(12)?,
                    site: r.get(10)?,
                    parts: vec![0; PARTS],
                })
            })?
            .collect::<Result<_>>()?;
        // By the time, of which a week is little: an index of its own would read every letter there is once.
        let begins = now - PARTS as Ms * PART;
        let mut parts = self.db.prepare_cached(
            "SELECT count(*) FROM entries INDEXED BY entries_at WHERE at > ?2 AND at <= ?3 AND feed = ?1 AND mine = 0",
        )?;
        for feed in &mut all {
            let mut start = begins;
            for slot in &mut feed.parts {
                *slot = parts.query_row(params![feed.key, start, start + PART], |r| r.get(0))?;
                start += PART;
            }
        }
        Ok(all)
    }

    /// What the person says of this talk, or with `always` of all that comes from who wrote it. It counts from now on, over
    /// the rules and over a model.
    pub fn is_worth(&mut self, talk: i64, worth: bool, always: bool) -> Result<()> {
        let w = self.db.transaction()?;
        let set = "UPDATE talks SET worth = ?2, said = 3, why = '', waits = waits AND ?2";
        w.execute(&format!("{set} WHERE id = ?1"), params![talk, worth])?;
        if always {
            w.execute(
                "UPDATE people SET worth = ?2 WHERE id = (SELECT person FROM talks WHERE id = ?1)",
                params![talk, worth],
            )?;
            w.execute(
                &format!("{set} WHERE person = (SELECT person FROM talks WHERE id = ?1) AND stand < 3"),
                params![talk, worth],
            )?;
        }
        w.commit()
    }

    /// The person has seen this over the list. It stays among what was learned.
    pub fn told(&mut self, fact: i64) -> Result<()> {
        self.db.execute("UPDATE facts SET told = 1 WHERE id = ?", [fact]).map(drop)
    }

    /// What was put away until now is there again.
    pub fn wake(&mut self, now: Ms) -> Result<usize> {
        self.db.execute("UPDATE talks SET stand = mine, until = NULL WHERE stand = 2 AND until <= ?", [now])
    }

    /// The first word when it is the name of a place or of a kind of them, and what is looked for there.
    fn within<'a>(&self, words: &'a str) -> Result<(Option<&'a str>, &'a str)> {
        let words = words.trim();
        let (first, rest) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
        let name = first.to_lowercase();
        let there: bool = self
            .db
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM feeds WHERE away = 0 AND (kind = ? OR lower(name) = ?))")?
            .query_row(params![called(&name), name], |r| r.get(0))?;
        Ok(if there { (Some(first), rest) } else { (None, words) })
    }

    /// Which talks this look is about, before anything is let through or held back. Whether they have the words is asked apart.
    fn ways(&self, look: &Look, now: Ms) -> Result<(String, Vec<Value>)> {
        let mut ways = vec![match look.which {
            // What the person sent is there also when the conversation was cleared.
            Which::Open if look.way == Some(MailWay::Sent) => "t.stand < 4",
            Which::Open => "t.stand < 2",
            Which::Later => "t.stand = 2",
            // A search looks everywhere, and this is the list without words.
            Which::Done => "t.stand = 3",
        }];
        let mut given: Vec<Value> = vec![];
        let (place, words) = self.within(&look.words)?;
        let matching = matching(words);
        if matching.is_some() {
            ways.clear();
        }
        if let Some(way) = look.way {
            ways.push("f.kind IN ('mail','message')");
            if matching.is_none() || way == MailWay::NoAnswer {
                ways.push(if way == MailWay::Received { "t.mine = 0" } else { "t.mine = 1" });
            }
        }
        if look.ways && look.way.is_none() && look.which == Which::Open && matching.is_none() {
            ways.push(CAME);
        }
        if look.way == Some(MailWay::NoAnswer) {
            ways.push("t.answer_at <= ?");
            given.push(now.into());
        }
        ways.push("f.away = 0");
        if let Some(feed) = &look.feed {
            ways.push("t.feed = ?");
            given.push(feed.clone().into());
        }
        if let Some(place) = place {
            ways.push("(f.kind = ? OR lower(f.name) = ?)");
            let place = place.to_lowercase();
            given.extend([called(&place).to_owned().into(), place.into()]);
        }
        if look.worth && look.which == Which::Open && matching.is_none() {
            ways.push(WORTH);
            given.push((now - DAY).into());
        }
        if let Some(pile) = look.pile {
            ways.push(match pile {
                Pile::People => PEOPLE,
                Pile::Updates => UPDATES,
                Pile::Letters => LETTERS,
            });
        }
        Ok((ways.join(" AND "), given))
    }

    /// Each kind is counted as if nothing of it were chosen, so that one sees what else there is. All of it in one walk:
    /// there can be a hundred thousand of them. `shown`: with a common word that walk also says which ones the list has.
    fn sifts(
        &self,
        look: &Look,
        hits: Option<&Hits>,
        (ways, given): (&str, &[Value]),
        shown: &mut Option<Vec<(Ms, i64)>>,
    ) -> Result<Sifts> {
        let mut sum = Sifts { days: vec![0; look.days.len()], ..Sifts::default() };
        if look.days.is_empty() {
            return Ok(sum);
        }
        let sift = &look.sift;
        let has = |all: &[String], it: &str| all.iter().any(|one| one == it);
        let adds = |all: &mut HashMap<String, u32>, it: &str| match all.get_mut(it) {
            Some(many) => *many += 1,
            None => _ = all.insert(it.to_owned(), 1),
        };
        let (mut who, mut feeds) = (HashMap::new(), HashMap::new());
        let (mut not_who, mut not_feeds) = (HashMap::new(), HashMap::new());
        let common = hits.filter(|it| it.mine.is_none()).and_then(|it| it.common.as_ref());
        let hits = hits.filter(|_| common.is_none());
        *shown = common.map(|_| vec![]);
        let (with, from) = hits.map_or_else(|| (String::new(), "talks t"), |it| (it.all(), HITS));
        let sql = format!(
            "{with} SELECT {WHO}, t.feed, t.at, t.stand = 0, t.waits, t.id FROM {from} CROSS JOIN feeds f ON f.key = t.feed \
             LEFT JOIN people p ON p.id = t.person WHERE {ways}"
        );
        let mut asks = self.db.prepare_cached(&sql)?;
        let words = hits.map(|it| Value::from(it.words.clone()));
        let mut rows = asks.query(params_from_iter(words.into_iter().chain(given.iter().cloned())))?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(5)?;
            if common.is_some_and(|it| !it.talks.has(id)) {
                continue;
            }
            let (name, feed) = (row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?);
            let (at, unread, waits): (Ms, bool, bool) = (row.get(2)?, row.get(3)?, row.get(4)?);
            let mut shows = |it: bool| shown.iter_mut().filter(|_| it).for_each(|all| all.push((at, id)));
            let keeps = look.keep == Some(id);
            if !waits {
                let hides = [has(&sift.not_who, name), has(&sift.not_feeds, feed)];
                if hides[0] {
                    adds(&mut not_who, name);
                }
                if hides[1] {
                    adds(&mut not_feeds, feed);
                }
                if hides.contains(&true) {
                    shows(keeps);
                    continue;
                }
            }
            let of = sift.who.is_empty() || has(&sift.who, name);
            let from = sift.feeds.is_empty() || has(&sift.feeds, feed);
            let since = sift.since.is_none_or(|it| at >= it);
            let new = !sift.unread || unread;
            if from && since && new {
                adds(&mut who, name);
            }
            if of && since && new {
                adds(&mut feeds, feed);
            }
            if of && from && new {
                sum.days.iter_mut().zip(&look.days).filter(|it| at >= *it.1).for_each(|it| *it.0 += 1);
            }
            sum.unread += u32::from(of && from && since && unread);
            sum.all += u32::from(of && from && since && new);
            shows(keeps || of && from && since && new);
        }
        let most = |all: HashMap<String, u32>| {
            let mut all: Vec<_> = all.into_iter().collect();
            all.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            all.truncate(NAMED);
            all
        };
        (sum.who, sum.feeds) = (most(who), most(feeds));
        let hidden = |all: &[String], had: &HashMap<String, u32>| {
            all.iter().map(|it| (it.clone(), had.get(it).copied().unwrap_or(0))).collect()
        };
        (sum.not_who, sum.not_feeds) = (hidden(&sift.not_who, &not_who), hidden(&sift.not_feeds, &not_feeds));
        Ok(sum)
    }

    /// The messages with the words that one looks for, when one does.
    fn hits(&self, look: &Look) -> Result<Option<Hits>> {
        let Some(words) = matching(self.within(&look.words)?.1) else { return Ok(None) };
        let mine = match look.way {
            Some(MailWay::Received) => Some(false),
            Some(MailWay::Sent) => Some(true),
            _ => None,
        };
        let ids: Vec<u8> = self
            .db
            .prepare_cached("SELECT numbers(rowid) FROM words WHERE words MATCH ?")?
            .query_row([&words], |r| r.get(0))?;
        // Fewer are read at once.
        let common = if ids.len() > 8 * MANY { Some(self.common(&ids)?) } else { None };
        Ok(Some(Hits { words, mine, common }))
    }

    fn common(&self, ids: &[u8]) -> Result<Common> {
        let mut kept = self.placed.as_ref().map(|it| it.lock().unwrap_or_else(PoisonError::into_inner));
        let mut own = None;
        let placed = kept.as_deref_mut().unwrap_or(&mut own);
        if placed.is_none() {
            let mut all = vec![];
            // Only the index is read, and not one message.
            let mut asks = self.db.prepare("SELECT id, talk FROM entries INDEXED BY entries_talk")?;
            let mut rows = asks.query([])?;
            while let Some(row) = rows.next()? {
                places(&mut all, row.get(0)?, row.get(1)?);
            }
            *placed = Some(all);
        }
        let placed = placed.as_deref().unwrap_or_default();
        let (mut entries, mut talks) = (Bits::default(), Bits::default());
        for id in ids.as_chunks().0.iter().map(|it| i64::from_le_bytes(*it)) {
            entries.adds(id);
            talks.adds(placed.get(id as usize).copied().unwrap_or_default().into());
        }
        Ok(Common { entries, talks })
    }

    /// The newest message of this talk that has the words.
    fn newest(&self, talk: i64, common: &Common, mine: Option<bool>) -> Result<Option<i64>> {
        let mut asks = self.db.prepare_cached("SELECT id FROM entries WHERE talk = ? ORDER BY at DESC, id DESC")?;
        let mut whose = self.db.prepare_cached("SELECT mine FROM entries WHERE id = ?")?;
        let mut rows = asks.query([talk])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let fits = |mine| whose.query_row([id], |r| Ok(r.get::<_, bool>(0)? == mine));
            if common.entries.has(id) && mine.map_or(Ok(true), fits)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Whether these words are common.
    fn many(&self, words: &str) -> Result<bool> {
        self.db
            .prepare_cached("SELECT 1 FROM words WHERE words MATCH ? LIMIT 1 OFFSET ?")?
            .exists(params![words, MANY as i64])
    }

    /// All that this look finds without words and that waits for nobody, however many they are.
    pub fn all_of(&self, look: &Look, now: Ms) -> Result<Vec<Talk>> {
        if !look.words.trim().is_empty() {
            return Ok(vec![]);
        }
        let (ways, mut given) = self.ways(look, now)?;
        let (fits, sifts) = sifted(&look.sift);
        given.extend(sifts);
        let mut asks = self.db.prepare(&format!("{TALK} WHERE {ways} AND ({fits}) AND t.waits = 0"))?;
        asks.query_map(params_from_iter(given), talk)?.collect()
    }

    pub fn stream(&self, look: &Look, now: Ms) -> Result<Stream> {
        let count = look.count.clamp(1, MOST) as usize;
        let (ways, given) = self.ways(look, now)?;
        let order = match look.which {
            // Of letters of one moment none changes its place because it was read.
            Which::Open if look.worth => "t.waits DESC, t.bulk, t.at DESC, t.id",
            // Everything goes by time, also what went to many.
            Which::Open => "t.waits DESC, t.at DESC, t.id",
            Which::Later => "t.until",
            Which::Done => "t.at DESC",
        };
        let hits = self.hits(look)?;
        let order = if hits.is_some() || look.way.is_some() { "t.at DESC, t.id DESC" } else { order };
        let order = if look.way == Some(MailWay::NoAnswer) { "t.at, t.id" } else { order };
        let mut shown = None;
        let sums = self.sifts(look, hits.as_ref(), (&ways, &given), &mut shown)?;
        let (fits, sifts) = sifted(&look.sift);
        let filter = format!("{ways} AND ({fits} OR t.id = ?)");
        let fit: Vec<Value> = given.iter().cloned().chain(sifts).chain([Value::from(look.keep.unwrap_or(0))]).collect();
        let most = Value::from((count + 1) as i64);
        let ask = |sql: &str, all: Vec<Value>| -> Result<Vec<Talk>> {
            let mut asks = self.db.prepare_cached(sql)?;
            let one = |row: &rusqlite::Row<'_>| {
                let mut it = talk(row)?;
                if hits.is_some() {
                    it.hit_mine = Some(row.get(27)?);
                    it.hit_who = row.get(28)?;
                }
                Ok(it)
            };
            asks.query_map(params_from_iter(all), one)?.collect()
        };
        let list = |with: &str, from: &str| {
            let select = TALK.replace(" FROM talks t", from);
            format!("{with} {select} WHERE {filter} ORDER BY {order} LIMIT ?")
        };
        let who = ", h.mine, (SELECT name FROM people WHERE id = h.person)";
        // All that came, from everywhere: who waits, and then what is new or was read. Each of the three lies by its time in an
        // index, so a page of it is read and not all there is, to be put in order. What is chosen by more than that can be rare.
        let all =
            Look { count: look.count, days: look.days.clone(), keep: look.keep, bare: look.bare, ..Look::default() };
        let mut talks = match &hits {
            None if *look == all => {
                let of = |which: &str, index: &str| {
                    let select = TALK.replace(" FROM talks t", &format!(" FROM talks t INDEXED BY {index}"));
                    let sql = format!("{select} WHERE {which} AND {filter} ORDER BY t.at DESC, t.id LIMIT ?");
                    ask(&sql, [fit.clone(), vec![most.clone()]].concat())
                };
                let mut talks = of("t.waits = 1", "talks_waits")?;
                if talks.len() <= count {
                    let mut more = of("t.waits = 0 AND t.stand = 0", "talks_stand")?;
                    more.extend(of("t.waits = 0 AND t.stand = 1", "talks_stand")?);
                    more.sort_by_key(|it| (Reverse(it.at), it.id));
                    talks.extend(more);
                }
                talks
            }
            None => ask(&list("", " FROM talks t"), [fit, vec![most]].concat())?,
            Some(Hits { common: Some(common), mine, .. }) => {
                let from = format!("{who} FROM entries h CROSS JOIN talks t ON t.id = h.talk");
                let one = format!("{} WHERE h.id = ?", TALK.replace(" FROM talks t", &from));
                let mut talks = vec![];
                let mut full = |talk: i64| -> Result<bool> {
                    if common.talks.has(talk)
                        && let Some(id) = self.newest(talk, common, *mine)?
                    {
                        talks.extend(ask(&one, vec![id.into()])?);
                    }
                    Ok(talks.len() > count)
                };
                if let Some(mut all) = shown {
                    all.sort_unstable();
                    if look.way != Some(MailWay::NoAnswer) {
                        all.reverse();
                    }
                    for (_, talk) in all {
                        if full(talk)? {
                            break;
                        }
                    }
                } else {
                    let sql = format!(
                        "SELECT t.id FROM talks t CROSS JOIN feeds f ON f.key = t.feed LEFT JOIN people p ON p.id = t.person
                         WHERE {filter} ORDER BY {order}"
                    );
                    let mut asks = self.db.prepare_cached(&sql)?;
                    let mut rows = asks.query(params_from_iter(fit))?;
                    while let Some(row) = rows.next()? {
                        if full(row.get(0)?)? {
                            break;
                        }
                    }
                }
                talks
            }
            Some(it) => {
                let from = format!("{who} FROM {HITS}");
                ask(&list(&it.all(), &from), [vec![Value::from(it.words.clone())], fit, vec![most]].concat())?
            }
        };
        let more = talks.len() > count;
        talks.truncate(count);
        let mut many = Stream {
            ways: true,
            sorting: self
                .db
                .prepare_cached("SELECT EXISTS (SELECT 1 FROM talks WHERE known = 0)")?
                .query_row([], |r| r.get(0))?,
            feeds: self.feeds(now)?,
            talks,
            more,
            dream: self.dreamt()?,
            sorted: self.sorted(now - DAY)?,
            habits: self.habits(now)?,
            sifts: Some(sums),
            now,
            ..Stream::default()
        };
        let sql = format!(
            "SELECT coalesce(sum(n * (t.stand < 2)),0), coalesce(sum(n * (t.stand < 2 AND t.waits)),0), coalesce(sum(n * (t.stand = 2)),0),
             coalesce(sum(n * (t.stand < 2 AND {PEOPLE})),0), coalesce(sum(n * (t.stand < 2 AND {UPDATES})),0),
             coalesce(sum(n * (t.stand < 2 AND {LETTERS})),0),
             (SELECT count(*) FROM facts a JOIN talks t ON t.id = a.talk JOIN feeds f ON f.key = t.feed WHERE f.away = 0)
             FROM counts t CROSS JOIN feeds f ON f.key = t.feed WHERE t.stand < 3 AND f.away = 0"
        );
        self.db.prepare_cached(&sql)?.query_row([], |r| {
            (many.open, many.waits, many.later) = (r.get(0)?, r.get(1)?, r.get(2)?);
            (many.piles, many.learned) = ([r.get(3)?, r.get(4)?, r.get(5)?], r.get(6)?);
            Ok(())
        })?;
        many.worth = many.feeds.iter().map(|it| it.worth).sum();
        Ok(many)
    }

    pub fn talk(&self, id: i64) -> Result<(Vec<Entry>, Vec<Fact>)> {
        let mut entries: Vec<Entry> = self
            .db
            .prepare_cached(
                "SELECT e.id, coalesce(p.name, ''), e.mine, e.at, e.text FROM entries e LEFT JOIN people p ON p.id = e.person
                 WHERE e.talk = ?1 ORDER BY e.at DESC, e.id DESC
                 LIMIT iif((SELECT f.kind FROM talks t JOIN feeds f ON f.key = t.feed WHERE t.id = ?1) = 'meeting', 2000, 200)",
            )?
            .query_map([id], |r| {
                Ok(Entry { id: r.get(0)?, who: r.get(1)?, mine: r.get(2)?, at: r.get(3)?, text: r.get(4)? })
            })?
            .collect::<Result<_>>()?;
        entries.reverse();
        Ok((entries, self.facts("a.talk = ?", id, 12)?))
    }

    /// The last words of these talks, the first of them first, as many as fit into so many bytes.
    pub fn said(&self, talks: &[i64], entries: usize, most: usize) -> Result<Vec<(i64, Vec<Entry>)>> {
        let (mut all, mut bytes) = (vec![], 0);
        for id in talks {
            let (mut said, _) = self.talk(*id)?;
            said.drain(..said.len().saturating_sub(entries));
            for it in &mut said {
                it.text.truncate(cut(&it.text, SAID).len());
                bytes += it.text.len() + it.who.len() + 60;
            }
            if bytes > most {
                break;
            }
            all.push((*id, said));
        }
        Ok(all)
    }

    /// All that was learned, the newest first.
    pub fn learned(&self) -> Result<Vec<Fact>> {
        self.facts("a.id > ?", 0, SHOWN)
    }

    pub fn forget(&mut self, fact: i64) -> Result<bool> {
        Ok(self.db.execute("DELETE FROM facts WHERE id = ?", [fact])? > 0)
    }

    fn facts(&self, way: &str, given: i64, most: usize) -> Result<Vec<Fact>> {
        self.db
            .prepare(&format!(
                "SELECT a.id, a.text, a.talk, a.at, t.feed, t.title, coalesce(p.name, ''), t.line FROM facts a JOIN talks t ON t.id = a.talk
                 JOIN feeds f ON f.key = t.feed AND f.away = 0 LEFT JOIN people p ON p.id = t.person WHERE {way} ORDER BY a.at DESC, a.id LIMIT {most}"
            ))?
            .query_map([given], |r| {
                Ok(Fact {
                    id: r.get(0)?,
                    text: r.get(1)?,
                    talk: r.get(2)?,
                    at: r.get(3)?,
                    feed: r.get(4)?,
                    about: r.get(5)?,
                    who: r.get(6)?,
                    said: r.get(7)?,
                })
            })?
            .collect()
    }

    /// Does this with all of them in one step, and gives the number with which it is taken back.
    pub fn does(&mut self, talks: &[i64], does: &DoTalk, by: &str, now: Ms) -> Result<i64> {
        self.does_since(talks, does, by, now, now)
    }

    /// `pressed`: when the person did it, on a computer from which this one hears it only now.
    fn does_since(&mut self, talks: &[i64], does: &DoTalk, by: &str, now: Ms, pressed: Ms) -> Result<i64> {
        let w = self.db.transaction()?;
        w.execute("DELETE FROM was WHERE at < ?", [now - BACK])?;
        w.execute("DELETE FROM backs WHERE at < ?", [now - BACK])?;
        if let Some(batch) = twice(&w, talks, does, by)? {
            return Ok(batch);
        }
        // Never one that was there already: what is taken back twice would take back something else.
        let batch: i64 = w.query_row("SELECT max(coalesce(max(batch), 0) + 1, ?) FROM was", [now], |r| r.get(0))?;
        let (to, until, topic) = match does {
            DoTalk::New => (Some(Stand::New), None, None),
            DoTalk::Seen => (Some(Stand::Seen), None, None),
            DoTalk::Done => (Some(Stand::Done), None, None),
            DoTalk::Later(at) => (Some(Stand::Later), Some((*at).max(now + 60_000)), None),
            DoTalk::Topic(topic) => (None, None, Some(cut(topic.trim(), 60))),
        };
        // To have looked at it says nothing about one that is put away.
        let only = match does {
            DoTalk::Seen => " AND stand = 0",
            // What the person sent opens again, and is never new.
            DoTalk::New => " AND (mine = 0 OR stand >= 2)",
            _ => "",
        };
        let (mut keeps, mut sets) = (
            w.prepare_cached(&format!(
                "INSERT OR IGNORE INTO was (batch, talk, stand, until, topic, by, at, set_stand, set_topic, says, waits)
                 SELECT ?1, id, stand, until, topic, ?3, ?4, iif(?5 = 0, mine, ?5), ?6, ?7, waits AND stand < 3 FROM talks WHERE id = ?2{only}"
            ))?,
            w.prepare_cached(&format!(
                "UPDATE talks SET stand = coalesce(iif(?2 = 0, mine, ?2), stand), until = iif(?2 IS NULL, until, ?3), topic = coalesce(?4, topic)
                 WHERE id = ?1{only}"
            ))?,
        );
        for id in talks {
            keeps.execute(params![batch, id, by, pressed, to.map(number), topic, does.to()])?;
            sets.execute(params![id, to.map(number), until, topic])?;
        }
        drop((keeps, sets));
        if by == "you" && *does == DoTalk::Done {
            // Of one that is to be unread again nobody knows whether the mailbox has done that already. The mailboxes
            // themselves say which letters were not read.
            let mut reads = w.prepare_cached(
                "INSERT INTO marks (feed, ext, batch, at, state)
                 SELECT e.feed, e.ext, ?2, ?3, 0 FROM entries e WHERE e.talk = ?1 AND e.feed LIKE 'mail:%' AND e.mine = 0
                 ORDER BY e.at DESC LIMIT ?4
                 ON CONFLICT (feed, ext) DO UPDATE SET batch = excluded.batch, at = excluded.at, state = iif(state = 2, 3, state)",
            )?;
            for id in talks {
                reads.execute(params![id, batch, now, MARKED])?;
            }
        }
        if by == "you" && matches!(does, DoTalk::Done | DoTalk::Seen) {
            let mut who = w.prepare_cached("SELECT person FROM talks WHERE id = ? AND person IS NOT NULL")?;
            let mut people = HashSet::new();
            for id in talks {
                people.extend(who.query_row([id], |r| r.get::<_, i64>(0)).optional()?);
            }
            drop(who);
            learns::weighs(&w, &people, Some(batch), now)?;
        }
        w.commit()?;
        Ok(batch)
    }

    /// What this mailbox has not heard yet: letters that are read now, and those that are to be unread again.
    pub fn unmarked(&mut self, feed: &str, now: Ms) -> Result<(Vec<String>, Vec<String>)> {
        // By then nobody takes it back any more, and a mailbox that was away for so long is let be.
        self.db.execute("DELETE FROM marks WHERE at < ? AND state = 1", [now - BACK])?;
        self.db.execute("DELETE FROM marks WHERE at < ?", [now - WAITS_FOR_IT])?;
        let mut all = self
            .db
            .prepare_cached("SELECT ext FROM marks WHERE feed = ?1 AND state IN (?2, ?3) ORDER BY at LIMIT 200")?;
        let mut of =
            |a: i64, b: i64| all.query_map(params![feed, a, b], |r| r.get(0))?.collect::<Result<Vec<String>>>();
        Ok((of(0, 3)?, of(2, 2)?))
    }

    /// The mailbox has heard it of all of these, and of `changed` it was not so before.
    pub fn marked(&mut self, feed: &str, all: &[String], changed: &[String], seen: bool, now: Ms) -> Result<()> {
        let w = self.db.transaction()?;
        for ext in all {
            if seen {
                // Nova had marked it before, so it is Nova's to turn back, also when it was still read there.
                w.execute("UPDATE marks SET state = 1 WHERE feed = ? AND ext = ? AND state = 3", [feed, ext])?;
            }
            if !seen {
                w.execute("DELETE FROM marks WHERE feed = ? AND ext = ? AND state = 2", [feed, ext])?;
            } else if changed.contains(ext) {
                // Taken back while it was on its way: then it is to be unread again.
                w.execute(
                    "INSERT INTO marks (feed, ext, batch, at, state) VALUES (?1, ?2, 0, ?3, 2)
                     ON CONFLICT (feed, ext) DO UPDATE SET state = 1 WHERE state = 0",
                    params![feed, ext, now],
                )?;
            } else {
                // The person had read it themselves, so there is nothing to turn back.
                w.execute("DELETE FROM marks WHERE feed = ? AND ext = ? AND state = 0", [feed, ext])?;
            }
        }
        w.commit()
    }

    /// The same for a window whose computer was away. With a key that was here before nothing is done any more, and a talk
    /// in which something came that the person did not know stays as it is. Gives also which ones it was.
    pub fn does_once(&mut self, talks: &[i64], does: &DoTalk, how: &How, by: &str, now: Ms) -> Result<(i64, Vec<i64>)> {
        let key = how.key.map(|it| it.to_string());
        if let Some(key) = &key {
            let was = self.db.query_row("SELECT batch FROM once WHERE key = ?", [key], |r| r.get(0)).optional()?;
            if let Some(batch) = was {
                return Ok((batch, vec![]));
            }
        }
        // The time is in the key. Without one it is now, and so is one of the last minute: no two clocks are the same.
        let pressed = how.key.and_then(|it| it.get_timestamp()).map(|it| {
            let (seconds, nanos) = it.to_unix();
            seconds as Ms * 1000 + Ms::from(nanos / 1_000_000)
        });
        let pressed = pressed.filter(|at| how.sorted.is_none() && (now - BACK..now - LATE).contains(at)).unwrap_or(now);
        let mut talks = talks.to_vec();
        let mut knew = how.at.clone();
        if !how.same.is_empty() {
            knew.resize(talks.len(), Ms::MAX);
            let mut is = self.db.prepare_cached(
                "SELECT t.id FROM feeds f CROSS JOIN talks t ON t.feed = f.key AND t.ext = ?2
                 WHERE f.away = 0 AND (f.key = ?1 OR f.kind = 'mail' AND lower(f.name) = ?1) LIMIT 1",
            )?;
            let mut met = self.db.prepare_cached(
                "SELECT t.id FROM feeds f CROSS JOIN talks t ON t.feed = f.key AND t.twin = ?2
                 WHERE f.away = 0 AND f.key = ?1 AND f.kind = 'meeting' LIMIT 1",
            )?;
            for it in &how.same {
                let mut id: Option<i64> = is.query_row(params![it.source, it.talk], |r| r.get(0)).optional()?;
                if id.is_none() {
                    id = met.query_row(params![it.source, it.talk], |r| r.get(0)).optional()?;
                }
                if let Some(id) = id.filter(|id| !talks.contains(id)) {
                    talks.push(id);
                    knew.push(it.at);
                }
            }
        }
        if !knew.is_empty() {
            // What the person wrote themself before that is no news to them.
            let mut known =
                self.db.prepare_cached("SELECT 1 FROM talks WHERE id = ?1 AND (at <= ?2 OR mine AND at <= ?3)")?;
            let mut stays = vec![];
            for (talk, knew) in talks.iter().zip(&knew) {
                if known.exists(params![talk, knew, pressed])? {
                    stays.push(*talk);
                }
            }
            talks = stays;
        }
        // What the person did with it since, on this computer, counts more.
        if let Some(then) = how.sorted.or((pressed < now).then_some(pressed)) {
            // To have looked at it is no word about where it belongs.
            let mut newer = self.db.prepare_cached(
                "SELECT 1 FROM was WHERE talk = ?1 AND by = 'you' AND at > ?2 AND set_stand IS NOT ?3 LIMIT 1",
            )?;
            let mut stays = vec![];
            for talk in talks {
                if !newer.exists(params![talk, then, number(Stand::Seen)])? {
                    stays.push(talk);
                }
            }
            talks = stays;
        }
        let batch = self.does_since(&talks, does, by, now, pressed)?;
        if let Some(key) = key {
            self.db.execute("DELETE FROM once WHERE at < ?", [now - BACK])?;
            self.db
                .execute("INSERT OR IGNORE INTO once (key, batch, at) VALUES (?, ?, ?)", params![key, batch, now])?;
        }
        Ok((batch, talks))
    }

    /// What was done with this key. Nothing: it was not done, and never will be from now on.
    pub fn keyed(&self, key: &str, now: Ms) -> Result<Option<i64>> {
        self.db.execute("INSERT OR IGNORE INTO once (key, batch, at) VALUES (?, 0, ?)", params![key, now])?;
        let batch: i64 = self.db.query_row("SELECT batch FROM once WHERE key = ?", [key], |r| r.get(0))?;
        Ok((batch > 0).then_some(batch))
    }

    /// What agents did after `since` with talks that another computer can have, and what was taken back of it after `back`.
    pub fn moved(&self, since: i64, back: i64) -> Result<(Vec<Moved>, Vec<(i64, i64)>)> {
        let mut all = self.db.prepare_cached(
            "SELECT w.batch, w.at, w.set_stand, w.set_topic, coalesce(t.until, w.at),
             iif(f.kind = 'meeting', 9223372036854775807, min(t.at, w.at)), iif(f.kind = 'meeting', t.twin, t.ext),
             iif(f.kind = 'mail' AND instr(f.name, '@') > 0, lower(f.name), f.key)
             FROM was w CROSS JOIN talks t ON t.id = w.talk CROSS JOIN feeds f ON f.key = t.feed
             WHERE w.batch > ?1 AND w.by >= ?2 AND w.by < ?2 || 'g' AND f.away = 0 AND f.key <> ?3
             AND (f.kind IN ('mail', 'message', 'service') OR t.twin IS NOT NULL) AND (w.set_stand IS NULL OR w.set_stand = t.stand) ORDER BY w.batch",
        )?;
        let mut rows = all.query(params![since, SESSION, nova_model::MAIL])?;
        let mut sorted: Vec<Moved> = vec![];
        while let Some(r) = rows.next()? {
            let (batch, at, stand): (i64, Ms, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let does = match stand {
                Some(0) => DoTalk::New,
                Some(1) => DoTalk::Seen,
                Some(2) => DoTalk::Later(r.get(4)?),
                Some(_) => DoTalk::Done,
                None => DoTalk::Topic(r.get::<_, Option<String>>(3)?.unwrap_or_default()),
            };
            let same = Same { at: r.get(5)?, talk: r.get(6)?, source: r.get(7)? };
            match sorted.last_mut().filter(|it| it.batch == batch) {
                Some(it) => it.same.push(same),
                None => sorted.push(Moved { batch, at, does, same: vec![same] }),
            }
        }
        let mut gone = self.db.prepare_cached("SELECT n, batch FROM backs WHERE n > ? ORDER BY n")?;
        let gone = gone.query_map([back], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
        Ok((sorted, gone))
    }

    /// Who did it. Nothing: it was taken back, or is too long ago.
    pub fn by(&self, batch: i64) -> Result<Option<String>> {
        self.db.query_row("SELECT by FROM was WHERE batch = ? LIMIT 1", [batch], |r| r.get(0)).optional()
    }

    /// As it was before. Gives with how many talks that was. With `by` only what this one did.
    ///
    /// What was done with a talk since then stays, and going back from that leads to what was before all of it.
    pub fn undo(&mut self, batch: i64, by: Option<&str>) -> Result<usize> {
        let w = self.db.transaction()?;
        let all = w
            .prepare_cached(
                "SELECT talk, stand, until, topic, set_stand, set_topic, waits, at FROM was WHERE batch = ?1 AND (?2 IS NULL OR by = ?2)",
            )?
            .query_map(params![batch, by], |r| {
                let was: (i64, i64, Option<Ms>, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                let set: (Option<i64>, Option<String>) = (r.get(4)?, r.get(5)?);
                Ok((was, set, (r.get(6)?, r.get(7)?)))
            })?
            .collect::<Result<Vec<_>>>()?;
        for ((talk, stand, until, topic), set, (waited, at)) in &all {
            let old = *set == (None, None);
            if old || set.0.is_some() {
                let later = w
                    .prepare_cached(
                        "UPDATE was SET stand = ?3, until = ?4, waits = max(waits, ?5 AND NOT EXISTS
                         (SELECT 1 FROM entries WHERE talk = ?2 AND mine = 1 AND at >= ?6)) WHERE talk = ?2 AND batch =
                         (SELECT min(batch) FROM was WHERE talk = ?2 AND batch > ?1 AND (set_stand IS NOT NULL OR set_topic IS NULL))",
                    )?
                    .execute(params![batch, talk, stand, until, waited, at])?;
                if later == 0 && *waited {
                    asks_again(&w, *talk, *at)?;
                }
                if later == 0 {
                    w.prepare_cached(
                        "UPDATE talks SET stand = max(?2, mine), until = ?3 WHERE id = ?1 AND stand = coalesce(?4, stand)",
                    )?
                    .execute(params![talk, stand, until, set.0])?;
                }
            }
            if old || set.1.is_some() {
                let later = w
                    .prepare_cached(
                        "UPDATE was SET topic = ?3 WHERE talk = ?2 AND batch =
                         (SELECT min(batch) FROM was WHERE talk = ?2 AND batch > ?1 AND set_stand IS NULL)",
                    )?
                    .execute(params![batch, talk, topic])?;
                if later == 0 {
                    w.prepare_cached("UPDATE talks SET topic = ?2 WHERE id = ?1 AND topic = coalesce(?3, topic)")?
                        .execute(params![talk, topic, set.1])?;
                }
            }
        }
        if !all.is_empty() {
            w.execute("DELETE FROM marks WHERE batch = ? AND state = 0", [batch])?;
            w.execute("UPDATE marks SET state = 2 WHERE batch = ? AND state IN (1, 3)", [batch])?;
            w.execute(
                "INSERT INTO backs (batch, at) SELECT batch, max(at) FROM was WHERE batch = ?1 AND by >= ?2 AND by < ?2 || 'g' GROUP BY batch",
                params![batch, SESSION],
            )?;
            w.execute("DELETE FROM was WHERE batch = ?", [batch])?;
            let talks: Vec<_> = all.iter().map(|it| it.0.0).collect();
            learns::undoes(&w, batch, &talks, batch)?;
        }
        w.commit()?;
        Ok(all.len())
    }

    /// What agents did since then, the newest first. A number is the time when it was given, or a little more.
    fn sorted(&self, since: Ms) -> Result<Vec<Sorting>> {
        self.db
            .prepare_cached(
                "SELECT batch, max(by), count(*), max(says), max(at) FROM was WHERE batch >= ?1 AND by >= ?2 AND by < ?2 || 'g'
                 GROUP BY batch ORDER BY batch DESC LIMIT 8",
            )?
            .query_map(params![since, SESSION], |r| {
                let by: String = r.get(1)?;
                let Some(by) = by.strip_prefix(SESSION).and_then(|it| it.parse().ok()) else { return Ok(None) };
                Ok(Some(Sorting { batch: r.get(0)?, by, many: r.get(2)?, to: r.get(3)?, at: r.get(4)? }))
            })?
            .filter_map(Result::transpose)
            .collect()
    }

    fn dreamt(&self) -> Result<Option<Dream>> {
        let last = self
            .db
            .query_row("SELECT at, came, waits, sorted FROM dreams ORDER BY at DESC LIMIT 1", [], |r| {
                Ok(Dream { at: r.get(0)?, came: r.get(1)?, waits: r.get(2)?, sorted: r.get(3)?, facts: vec![] })
            })
            .optional()?;
        let Some(mut last) = last else { return Ok(None) };
        last.facts = self.facts("a.told = 0 AND a.at >= ?", last.at, 12)?;
        Ok(Some(last))
    }
}

/// A new version can fall back to the one before, and then that one has to open the work. Whoever raises `VERSION` leaves
/// `<file>-before-<version>` from before the change, and says here if the file is called otherwise.
#[test]
#[allow(clippy::unwrap_used)]
fn whoever_raises_the_version_leaves_a_copy_for_the_one_before() {
    let leaves = |before: i64| {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("it.db");
        drop(Brain::open(&file).unwrap());
        Connection::open(&file).unwrap().pragma_update(None, "user_version", before).unwrap();
        drop(Brain::open(&file).unwrap());
        let copy = folder.path().join(format!("it.db-before-{before}"));
        let version = |db: Connection| db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0));
        copy.is_file() && Connection::open(copy).and_then(version) == Ok(before)
    };
    assert!((1..VERSION).all(leaves), "the version before could not open the work any more");
    // There is none before the first, so this finds nothing.
    assert!(!leaves(0));
}
