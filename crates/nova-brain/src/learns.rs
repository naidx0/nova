//! What Nova learns of whom the person likes to hear, by counting what they do. No model reads anything for it, nothing of
//! it leaves this file, and the word of the person counts over all of it.
//!
//! Down, so that what somebody sends is found only under Everything: five of their letters in a row were cleared unread,
//! three when it is a list or a machine. Whoever asked something, or was ever answered, is never one of these.
//! Up, so that it is important: three of their letters were answered, given to an agent, or opened within an hour.

use crate::{BACK, Brain, DAY, Ms, Result, Stand, number, rules};
use nova_model::brain::{Habit, counted};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

const CLEARED: usize = 5;
/// Of a list or a machine.
const CLEARED_LISTS: usize = 3;
const LIKED: usize = 3;
const SOON: Ms = 3_600_000;
/// For so long it is said, unless it is taken back before.
const SAID: Ms = SOON;
/// The sessions of these days say what the person is at.
const AT_WORK: Ms = 14 * DAY;
/// In so many letters a name can be a word that is in everything.
const NAME: usize = 4;

/// What one person sent, and what became of it.
#[derive(Default)]
struct Sent {
    /// What was done after the first of these counts, up to the second.
    since: Ms,
    until: Option<Ms>,
    goes: Option<bool>,
    cleared: HashSet<i64>,
    /// The streak is over: before that something else was done with one of theirs.
    ends: bool,
    /// One of them was no list.
    letter: bool,
    /// Whether the newest of them was important. What is not goes nowhere.
    worth: Option<bool>,
    liked: HashSet<i64>,
    answered: bool,
}

impl Sent {
    fn is_silenced(&self) -> bool {
        self.cleared.len() >= if self.letter { CLEARED } else { CLEARED_LISTS }
    }
}

/// Something was done with letters of these people, or they were answered. `batch`: with which that is taken back.
pub(crate) fn weighs(w: &Connection, people: &HashSet<i64>, batch: Option<i64>, now: Ms) -> Result<()> {
    let mut all: HashMap<i64, Sent> = HashMap::new();
    for person in people {
        let is = w
            .prepare_cached(
                "SELECT p.id, coalesce(h.at, 0), h.goes FROM people a JOIN people p ON p.id = coalesce(a.same, a.id)
                 LEFT JOIN habits h ON h.person = p.id WHERE a.id = ?1 AND coalesce(h.never, 0) = 0
                 AND NOT EXISTS (SELECT 1 FROM people b WHERE coalesce(b.same, b.id) = p.id AND b.worth IS NOT NULL)",
            )?
            .query_row([person], |r| Ok((r.get(0)?, Sent { since: r.get(1)?, goes: r.get(2)?, ..Sent::default() })))
            .optional()?;
        all.extend(is);
    }
    if all.is_empty() {
        return Ok(());
    }
    does(w, &mut all)?;
    for (person, mut it) in all {
        let down = it.goes != Some(false) && it.worth == Some(true) && it.is_silenced();
        if down && !rules::wrote(w, Some(person))? {
            learns(w, person, (false, it.cleared.len(), false), it.since, batch, now)?;
            continue;
        }
        answers(w, person, &mut it, now)?;
        if it.goes != Some(true) && it.liked.len() >= LIKED {
            learns(w, person, (true, it.liked.len(), it.answered), it.since, batch, now)?;
        }
    }
    Ok(())
}

/// What the person did with their letters, the newest first.
fn does(w: &Connection, all: &mut HashMap<i64, Sent>) -> Result<()> {
    let mut rows = w.prepare_cached(
        "SELECT w.batch, w.at, w.talk, w.stand, w.set_stand, t.at, t.waits, t.bulk OR t.machine, t.worth, coalesce(p.same, p.id)
         FROM was w CROSS JOIN talks t ON t.id = w.talk JOIN feeds f ON f.key = t.feed JOIN people p ON p.id = t.person
         WHERE w.by = 'you' AND w.set_stand IN (1, 3) AND f.kind = 'mail' ORDER BY w.batch DESC, t.at DESC",
    )?;
    let mut rows = rows.query([])?;
    // Who clears a whole list says little of each who is in it: that is one letter of theirs, however many there were.
    let (mut at, mut these): (i64, Vec<(i64, Option<i64>)>) = (0, vec![]);
    let ends = |these: &mut Vec<(i64, Option<i64>)>, all: &mut HashMap<i64, Sent>| {
        let mixed = these.iter().any(|it| it.0 != these[0].0);
        let mut had = HashSet::new();
        for (person, talk) in these.drain(..) {
            let Some(talk) = talk else { continue };
            if let Some(it) = all.get_mut(&person).filter(|it| !it.ends && (had.insert(person) || !mixed)) {
                it.cleared.insert(talk);
            }
        }
    };
    while let Some(r) = rows.next()? {
        let (batch, did, talk): (i64, Ms, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if batch != at {
            ends(&mut these, all);
            at = batch;
        }
        let person: i64 = r.get(9)?;
        let new = r.get::<_, i64>(3)? == number(Stand::New);
        let clears = r.get::<_, i64>(4)? == number(Stand::Done);
        let unread = clears && new;
        let counts = |it: &&mut Sent| batch > it.since && it.until.is_none_or(|until| batch <= until);
        let Some(it) = all.get_mut(&person).filter(counts) else {
            if unread {
                these.push((person, None));
            }
            continue;
        };
        if !clears && new && (0..SOON).contains(&(did - r.get::<_, Ms>(5)?)) {
            it.liked.insert(talk);
        }
        let (waits, list): (bool, bool) = (r.get(6)?, r.get(7)?);
        if it.ends {
            // Only what they like is left to count.
        } else if !unread || waits || !list && asks(w, talk)? {
            it.ends = true;
        } else {
            it.letter |= !list;
            it.worth.get_or_insert(r.get(8)?);
            these.push((person, Some(talk)));
        }
    }
    ends(&mut these, all);
    Ok(())
}

fn asks(w: &Connection, talk: i64) -> Result<bool> {
    let last = "SELECT text FROM entries WHERE talk = ? AND mine = 0 ORDER BY at DESC, id DESC LIMIT 1";
    let text: Option<String> = w.prepare_cached(last)?.query_row([talk], |r| r.get(0)).optional()?;
    Ok(text.is_some_and(|it| rules::ends_asking(&it)))
}

/// Which of their letters the person answered, or gave to an agent.
fn answers(w: &Connection, person: i64, it: &mut Sent, now: Ms) -> Result<()> {
    let mut rows = w.prepare_cached(
        "SELECT DISTINCT e.talk, g.talk IS NULL FROM people p JOIN entries e ON e.person = p.id JOIN talks t ON t.id = e.talk
         JOIN feeds f ON f.key = t.feed LEFT JOIN given g ON g.talk = e.talk AND g.at > ?2
         WHERE coalesce(p.same, p.id) = ?1 AND e.mine = 0 AND e.at > ?3 AND f.kind = 'mail' AND (g.talk IS NOT NULL OR EXISTS
         (SELECT 1 FROM entries m WHERE m.talk = e.talk AND m.mine = 1 AND m.at >= e.at AND m.at > ?2))",
    )?;
    let mut rows = rows.query(params![person, it.since, now - BACK])?;
    while let Some(r) = rows.next()? {
        it.liked.insert(r.get(0)?);
        it.answered |= r.get::<_, bool>(1)?;
    }
    Ok(())
}

fn learns(
    w: &Connection,
    person: i64,
    (goes, many, answered): (bool, usize, bool),
    since: Ms,
    batch: Option<i64>,
    now: Ms,
) -> Result<()> {
    let name: String = w.query_row("SELECT name FROM people WHERE id = ?", [person], |r| r.get(0))?;
    let why = match (goes, answered) {
        (false, _) => format!("You cleared {} of theirs unread", counted(many)),
        (true, true) => format!("You answered {name}"),
        (true, false) => format!("You often open what {name} sends at once"),
    };
    // Whoever was important before is that now, too, and nobody has to hear it.
    let says = !goes
        || w.query_row(
            "SELECT NOT t.worth FROM talks t JOIN people p ON p.id = t.person WHERE coalesce(p.same, p.id) = ?
             ORDER BY t.at DESC LIMIT 1",
            [person],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    w.execute(
        "INSERT OR REPLACE INTO habits (person, goes, many, why, says, since, at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![person, goes, many as i64, why, says, since, batch.unwrap_or(now).max(now)],
    )?;
    Ok(())
}

/// What was learned of whoever wrote it, and why.
pub(crate) fn learned(w: &Connection, person: Option<i64>) -> Result<Option<(bool, String)>> {
    w.prepare_cached(
        "SELECT h.goes, h.why FROM people p JOIN habits h ON h.person = coalesce(p.same, p.id)
         WHERE p.id = ? AND h.goes IS NOT NULL",
    )?
    .query_row([person], |r| Ok((r.get(0)?, r.get(1)?)))
    .optional()
}

/// It is not learned any more, and their letters stand where the rules alone had put them.
fn goes_back(w: &Connection, person: i64) -> Result<()> {
    w.execute(
        "UPDATE talks SET (worth, said, why) = (SELECT r.worth, r.said, r.why FROM ruled r WHERE r.talk = talks.id)
         WHERE stand < 3 AND said = 1 AND why = (SELECT why FROM habits WHERE person = ?1)
         AND id IN (SELECT talk FROM ruled) AND person IN (SELECT id FROM people WHERE coalesce(same, id) = ?1)",
        [person],
    )?;
    Ok(())
}

/// A press on these is taken back. What was learned stays as it is while what is left would be enough for it, that of then or
/// with what came since. Else it is not learned any more.
pub(crate) fn undoes(w: &Connection, batch: i64, talks: &[i64], now: Ms) -> Result<()> {
    let mut people: HashMap<i64, (bool, Ms, Ms)> = HashMap::new();
    for talk in talks {
        let who = "SELECT h.person, h.goes, h.since, h.at FROM talks t JOIN people p ON p.id = t.person
                   JOIN habits h ON h.person = coalesce(p.same, p.id) WHERE t.id = ?1 AND h.goes IS NOT NULL AND ?2 > h.since";
        let one =
            w.prepare_cached(who)?.query_row([*talk, batch], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))));
        people.extend(one.optional()?);
    }
    for (person, (goes, since, at)) in people {
        let mut stays = false;
        for until in [Some(at), None] {
            let mut one = HashMap::from([(person, Sent { since, until, ..Sent::default() })]);
            does(w, &mut one)?;
            for it in one.values_mut() {
                answers(w, person, it, now)?;
                stays |= if goes { it.liked.len() >= LIKED } else { it.is_silenced() };
            }
        }
        if !stays {
            goes_back(w, person)?;
            w.execute("DELETE FROM habits WHERE person = ?", [person])?;
        }
    }
    Ok(())
}

/// The two are one person from now on. That nothing is to be learned of one of them holds for both.
pub(crate) fn joins(w: &Connection, gone: i64, stays: i64) -> Result<()> {
    w.execute(
        "UPDATE OR IGNORE habits SET person = ?2 WHERE person = ?1 AND (never = 1 OR NOT EXISTS (SELECT 1 FROM habits WHERE person = ?2))",
        [gone, stays],
    )?;
    let never = "SELECT EXISTS (SELECT 1 FROM habits WHERE person = ? AND never = 1)";
    if w.query_row(never, [gone], |r| r.get(0))? {
        w.execute("UPDATE habits SET goes = NULL, never = 1, says = 0 WHERE person = ?", [stays])?;
    }
    w.execute("DELETE FROM habits WHERE person = ?", [gone]).map(drop)
}

/// Names of what the person is at, each with the session that says so.
pub(crate) struct AtWork<'a> {
    pub spaces: &'a HashMap<String, String>,
    pub agents: &'a HashSet<String>,
    pub now: Ms,
    pub names: OnceCell<Vec<Name>>,
}

pub(crate) struct Name {
    /// In small letters, with a blank before and after each of its words.
    says: String,
    title: String,
    /// As "AB-12".
    ticket: bool,
}

/// These begin with a large letter in the middle of a title, and name nothing that is only the person's.
const EVERYWHERE: &[&str] = &[
    "agent",
    "apple",
    "april",
    "august",
    "december",
    "desktop",
    "documents",
    "english",
    "february",
    "friday",
    "github",
    "gmail",
    "google",
    "home",
    "inbox",
    "invoice",
    "january",
    "july",
    "june",
    "linear",
    "linux",
    "main",
    "march",
    "monday",
    "november",
    "october",
    "order",
    "project",
    "readme",
    "saturday",
    "september",
    "session",
    "slack",
    "sunday",
    "test",
    "tests",
    "thursday",
    "tuesday",
    "update",
    "wednesday",
    "website",
    "windows",
    "work",
];

fn plain(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty());
    words.fold(String::from(" "), |all, it| all + &it.to_lowercase() + " ")
}

fn is_ticket(word: &str) -> bool {
    word.split_once('-').is_some_and(|(team, n)| {
        (2..=8).contains(&team.len())
            && team.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit())
    })
}

/// What a title names: tickets, all of it when it is a name itself, and what begins with a large letter within it.
fn named(title: &str) -> Vec<(String, bool)> {
    let words: Vec<_> = title
        .split_whitespace()
        .map(|it| it.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|it| !it.is_empty())
        .collect();
    let large = |it: &&&str| it.starts_with(char::is_uppercase);
    // Where every word begins large, that says nothing of any of them.
    let tells = words.iter().skip(1).any(|it| it.chars().count() >= NAME && !it.starts_with(char::is_uppercase));
    let names = words.iter().skip(1).filter(large).filter(|_| tells).map(|it| (plain(it), false));
    let whole = (words.len() <= 2).then(|| (plain(title), false));
    let tickets = words.iter().filter(|it| is_ticket(it)).map(|it| (plain(it), true));
    tickets.chain(names).chain(whole).collect()
}

impl AtWork<'_> {
    /// The session that names what this letter is about, or whoever wrote it.
    pub(crate) fn names(&self, w: &Connection, who: &str, title: &str, robot: bool) -> Result<Option<&str>> {
        if self.names.get().is_none() {
            _ = self.names.set(self.reads(w)?);
        }
        let text = plain(who) + &plain(title);
        let all = self.names.get().into_iter().flatten();
        // A machine writes names of everybody into its letters. What it says of a ticket is about that one.
        let mut all = all.filter(|it| it.ticket || !robot);
        Ok(all.find(|it| text.contains(&it.says)).map(|it| &*it.title))
    }

    fn reads(&self, w: &Connection) -> Result<Vec<Name>> {
        let mut rows = w.prepare_cached(
            "SELECT t.title, t.space FROM talks t CROSS JOIN feeds f ON f.key = t.feed WHERE t.at > ? AND f.kind = 'agent'
             ORDER BY t.at DESC LIMIT 500",
        )?;
        let mut rows = rows.query([self.now - AT_WORK])?;
        let (mut all, mut had) = (vec![], HashSet::new());
        while let Some(r) = rows.next()? {
            let (title, space): (String, Option<String>) = (r.get(0)?, r.get(1)?);
            let project = space.and_then(|it| self.spaces.get(&it)).map(|it| (plain(it), false));
            for (says, ticket) in named(&title).into_iter().chain(project) {
                let long = says.chars().filter(|c| *c != ' ').count() >= NAME;
                let everywhere = EVERYWHERE.contains(&says.trim()) || self.agents.contains(&says);
                if (long || ticket) && !everywhere && had.insert(says.clone()) {
                    all.push(Name { says, title: title.clone(), ticket });
                }
            }
        }
        Ok(all)
    }
}

impl Brain {
    /// What the projects are called in which agents work.
    pub fn projects(&mut self, all: impl Iterator<Item = (String, String)>) {
        self.spaces = all.collect();
    }

    /// What the agents are called, by themselves and by a person.
    pub fn agents(&mut self, all: impl Iterator<Item = (String, String)>) {
        self.agents = all.flat_map(|(name, label)| [plain(&name), plain(&label)]).collect();
    }

    /// What was learned, while it is news, the newest last.
    pub(crate) fn habits(&self, now: Ms) -> Result<Vec<Habit>> {
        self.db
            .prepare_cached(
                "SELECT h.person, p.handle, p.name, h.goes, h.many FROM habits h JOIN people p ON p.id = h.person
                 WHERE h.says = 1 AND h.goes IS NOT NULL AND h.at > ? ORDER BY h.at, h.person",
            )?
            .query_map([now - SAID], |r| {
                let (person, handle, who) = (r.get(0)?, r.get(1)?, r.get(2)?);
                Ok(Habit { person, handle, who, worth: r.get(3)?, many: r.get(4)? })
            })?
            .collect()
    }

    /// The person wants it as it was. Nothing is learned of this one any more.
    pub fn unlearns(&mut self, person: i64) -> Result<()> {
        let w = self.db.transaction()?;
        goes_back(&w, person)?;
        w.execute("UPDATE habits SET goes = NULL, never = 1, says = 0 WHERE person = ?", [person])?;
        w.commit()
    }

    /// An agent got these from the person.
    pub fn given(&mut self, talk: i64, now: Ms) -> Result<()> {
        let w = self.db.transaction()?;
        let person: Option<Option<i64>> =
            w.query_row("SELECT person FROM talks WHERE id = ?", [talk], |r| r.get(0)).optional()?;
        if let Some(person) = person.flatten() {
            w.execute("INSERT OR REPLACE INTO given (talk, at) VALUES (?, ?)", params![talk, now])?;
            weighs(&w, &HashSet::from([person]), None, now)?;
        }
        w.commit()
    }
}

#[test]
fn a_title_names_what_is_the_persons_and_not_what_is_in_every_letter() {
    let of = |title: &str| named(title).into_iter().map(|it| it.0.trim().to_owned()).collect::<Vec<_>>();
    assert_eq!(of("Checkout"), ["checkout"]);
    assert_eq!(of("Fix the slow page for Marlow"), ["marlow"]);
    // The ticket once more as a word with a large letter: it is one name.
    assert_eq!(of("Look at SHOP-41 again, please"), ["shop 41", "shop 41"]);
    assert!(of("Fix The Slow Page").is_empty(), "every word is large");
    assert!(of("fix the slow page").is_empty());
    assert_eq!(plain("Re: The check-out, of Bo"), " re the check out of bo ");
}
