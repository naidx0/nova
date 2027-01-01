//! Whether somebody waits for a word of the person, as far as that can be told without a model: a person whom they know
//! asks them something, or for something. What a shop, a machine or a list writes never does, however it asks.

use crate::{Came, Result, learns, machine, talk_kind};
use nova_model::{
    begins_large,
    brain::{Kind, past_greeting},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::borrow::Cow;

/// With these begins what stands under every letter of a shop. Nobody means the person with it.
const EVERYBODY: &[&str] = &[
    "question",
    "any question",
    "have question",
    "have a question",
    "have any question",
    "got question",
    "got a question",
    "do you have question",
    "do you have any question",
    "still have question",
    "need help",
    "need more help",
    "need any help",
    "need assistance",
    "need support",
    "problem",
    "having trouble",
    "trouble",
    "not you",
    "wasnt you",
    "wasnt this you",
    "didnt request",
    "didnt ask",
    "dont want",
    "no longer want",
    "want to unsubscribe",
    "forgot your",
    "cant see",
    "cant read",
    "was this helpful",
    "was this email",
    "how did we do",
    "did you know",
];

/// The head of a letter that somebody passed on, as many programs write it: "From: Bo", and more such lines under it.
fn is_head(lines: &[&str]) -> bool {
    let name = |line: &&str| line.split_once(':').map(|it| it.0.trim_matches(['*', ' ']).to_lowercase());
    let from = lines.first().and_then(name).is_some_and(|it| ["from", "von", "de", "da", "van"].contains(&&*it));
    let more = |line: &&&str| name(line).is_some_and(|it| !it.is_empty() && it.split_whitespace().count() < 3);
    from && lines.iter().skip(1).take(4).filter(more).count() > 1
}

/// The words of whoever wrote it: without what is quoted, and without what stands under their name.
fn own(text: &str) -> String {
    let lines: Vec<_> = text.lines().collect();
    let head = (0..lines.len()).find(|n| is_head(&lines[*n..])).unwrap_or(lines.len());
    let ends = |line: &&str| {
        let it = line.trim();
        let low = it.to_lowercase();
        let quotes =
            it.ends_with(':') && ["wrote:", "schrieb:", "crit :", "crit:"].iter().any(|end| low.ends_with(end));
        let passed_on = low.contains("original message") && it.starts_with('-') || low.contains("forwarded message");
        !(quotes || passed_on || *line == "--" || *line == "-- " || it.starts_with("_____"))
    };
    let own = lines[..head].iter().copied().take_while(ends).filter(|line| !line.trim_start().starts_with('>'));
    own.collect::<Vec<_>>().join("\n")
}

/// What a text asks: whether there is a question in it to the person, and whether it ends with one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Asks {
    any: bool,
    last: bool,
    /// The last of them.
    says: String,
}

/// After the question may stand so many words: "Thanks, Bo".
const GOODBYE: usize = 8;

/// A question longer than this is no line that one reads at a glance.
const LINE: usize = 90;

/// The last sentence that asks the person something, or for something.
pub(crate) fn question(text: &str) -> Option<String> {
    let it = asks(text);
    let says = if it.any { it.says } else { request(text)? };
    (says.chars().count() <= LINE).then_some(says)
}

/// It ends with a question to the person.
pub(crate) fn ends_asking(text: &str) -> bool {
    asks(text).last
}

fn asks(text: &str) -> Asks {
    let own = own(text);
    let (mut it, mut sentence, mut after) = (Asks::default(), vec![], 0);
    for line in own.lines() {
        for word in line.split_whitespace() {
            after += 1;
            // The mark in an address is no question.
            let address = word.contains("://") || word.starts_with("www.");
            sentence.push(word);
            let bare = word.trim_end_matches([')', '"', '\'', '!', '*', '_', '\u{201d}', '\u{2019}']);
            if !address && bare.ends_with('?') {
                if !to_everybody(&sentence) {
                    (it.any, after) = (true, 0);
                    it.says = begins_large(past_greeting(&sentence.join(" ")));
                }
                sentence.clear();
            } else if !address && bare.ends_with(['.', '!', ':']) {
                sentence.clear();
            }
        }
        // A head or a line of a list ends with its line. A sentence that was only broken goes on.
        if line.trim().is_empty() {
            sentence.clear();
        }
    }
    it.last = it.any && after <= GOODBYE;
    it
}

/// What a letter of the person means for whether somebody owes them an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wants {
    /// It asks.
    Now,
    /// It asks for something without a question, so it has time.
    Soon,
    /// It opens the conversation, and an answer would be usual.
    First,
    /// Neither.
    Nothing,
    /// It ends what was before, or nobody can tell whether it does.
    Ends,
}

/// With one of these somebody takes back what they asked.
const TAKES_BACK: &[&str] = &[
    "no reply needed",
    "no need to reply",
    "no response needed",
    "no action needed",
    "that settles it",
    "nothing else needed",
    "never mind",
    "nevermind",
    "found it",
];

/// Whoever writes one of these, or of the others here, waits for nothing.
const CLOSES: &[&str] = &["any questions", "if you have", "for your information", "for your records"];
const WISHES: &[&str] = &[
    "see you",
    "talk soon",
    "take care",
    "good luck",
    "congratulations",
    "happy birthday",
    "happy new year",
    "merry christmas",
    "have a good",
    "have a great",
    "have a nice",
];

/// Only these, and it is over. So is one that begins with thanks.
const OVER: &[&str] = &[
    "done",
    "all done",
    "resolved",
    "fixed",
    "all set",
    "sounds good",
    "got it",
    "yes",
    "no",
    "ok",
    "okay",
    "perfect",
    "that works",
    "works for me",
    "approved",
    "confirmed",
    "no problem",
    "will do",
    "agreed",
    "fyi",
];
const THANKS: &[&str] = &["thanks", "thank you", "many thanks"];
/// What can stand after them, and it is still only thanks. With one of the others there is more to it.
const SO: &[&str] = &["for", "a lot", "so much", "very much", "again"];
const MORE: &[&str] = &["advance", "ahead", "beforehand", "and", "but", "by", "before", "until", "need", "still", "if"];

const BILL: &[&str] = &["invoice", "receipt", "bill", "payment"];

/// What a calendar calls its letters.
const CALENDAR: &[&str] =
    &["invitation:", "updated invitation:", "accepted:", "declined:", "tentative:", "canceled:", "cancelled:"];

/// These say that somebody is asked for something, without what is only polite.
const REQUESTS: &[&str] =
    &["please", "could you", "can you", "would you", "let me know", "send me", "tell me", "get back to me"];
const POLITE: &[&str] =
    &["please find", "please see", "please note", "please ignore", "please disregard", "please enjoy"];

/// These stand under every letter, and nobody asks for anything with them.
const MANNERS: &[&str] =
    &["any questions", "if you have", "if you need", "if anything", "feel free", "hesitate", "please accept"];

/// With one of these it has its time: "until Wednesday". "May" and "march" are words of their own.
const DAYS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "today",
    "tonight",
    "tomorrow",
    "january",
    "february",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Words that are English and are in no language that looks like it: "is", "we" or "of" would be Dutch as well.
const ENGLISH: &[&str] = &[
    "the", "and", "you", "your", "this", "that", "with", "please", "attached", "from", "would", "could", "should",
    "when", "what", "which", "here", "there", "been", "our", "they", "them", "thanks", "thank", "yes", "done", "found",
    "it's", "i'm", "i've", "never", "all", "any",
];

fn words_of(own: &str) -> Vec<&str> {
    own.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|it| it.chars().any(char::is_alphabetic)).collect()
}

/// What they wrote themselves, in small letters.
fn small(text: &str) -> String {
    own(text).to_lowercase().replace('\u{2019}', "'")
}

/// Whether what they wrote says that it is over: thanks, "never mind", or only a yes.
pub(crate) fn ends(text: &str) -> bool {
    let own = small(text);
    let plain = format!(" {} ", words_of(&own).join(" "));
    let mut parts = own.split([',', '!', '.', '\n']).map(str::trim).filter(|it| !it.is_empty());
    THANKS.iter().any(|it| plain[1..].starts_with(&format!("{it} ")))
        || CLOSES.iter().chain(WISHES).chain(TAKES_BACK).any(|it| plain.contains(&format!(" {it} ")))
        // One without words, as with only a picture, says nothing of it.
        || !own.trim().is_empty() && parts.all(|it| OVER.contains(&it) || THANKS.contains(&it))
}

/// The last sentence in which they ask for something without a question.
fn request(text: &str) -> Option<String> {
    if !is_english(&words_of(&small(text))) {
        return None;
    }
    let own = own(text);
    let (mut all, mut sentence) = (vec![], vec![]);
    for line in own.lines() {
        for word in line.split_whitespace() {
            sentence.push(word);
            if word.ends_with(['.', '!', ':', '?']) {
                all.push(std::mem::take(&mut sentence).join(" "));
            }
        }
        if line.trim().is_empty() {
            all.push(std::mem::take(&mut sentence).join(" "));
        }
    }
    all.push(sentence.join(" "));
    let asks = |it: &String| {
        let plain = format!(" {} ", words_of(&small(it)).join(" "));
        requests(&plain) && !MANNERS.iter().any(|it| plain.contains(&format!(" {it} ")))
    };
    all.into_iter().rfind(asks).map(|it| begins_large(past_greeting(&it)))
}

/// A day of the week, a month, or "the 4th".
fn has_day(sentence: &str) -> bool {
    let low = sentence.to_lowercase();
    let nth = |it: &str| {
        let n = it.trim_end_matches(char::is_alphabetic);
        n.parse::<u8>().is_ok_and(|n| (1..32).contains(&n)) && ["st", "nd", "rd", "th"].contains(&&it[n.len()..])
    };
    low.split(|c: char| !c.is_alphanumeric()).any(|it| DAYS.contains(&it) || nth(it))
}

fn is_calendar(title: &str) -> bool {
    let title = title.trim().to_lowercase();
    CALENDAR.iter().any(|it| title.starts_with(it))
}

/// Only what is surely English can be read.
fn is_english(words: &[&str]) -> bool {
    let has = words.iter().filter(|it| ENGLISH.contains(it)).count();
    has > 0 && has * 8 >= words.len()
}

/// It asks for something without a question. `plain`: its words, with a space around each.
fn requests(plain: &str) -> bool {
    let asked = POLITE.iter().fold(plain.to_owned(), |all, it| all.replace(it, ""));
    REQUESTS.iter().any(|it| asked.contains(&format!(" {it} ")))
}

/// Only thanks: "thanks a lot", "thank you, Bo", "thanks for your help". Not "thanks in advance".
fn only_thanks(part: &str) -> bool {
    let Some(rest) = THANKS.iter().find_map(|it| part.strip_prefix(it)) else { return false };
    let plain = format!("{} ", words_of(rest).join(" "));
    let so = plain.split(' ').count() <= 2 || SO.iter().any(|it| plain.starts_with(&format!("{it} ")));
    (rest.is_empty() || rest.starts_with(' ')) && so && !plain.split(' ').any(|it| MORE.contains(&it))
}

/// Whether this line of theirs ends the question that they asked before: they take it back, or it is thanks, a yes or a
/// wish and nothing else. One question too many is seen, and one that is gone is not.
pub(crate) fn is_over(text: &str) -> bool {
    let own = small(text);
    let plain = format!(" {} ", words_of(&own).join(" "));
    if asks(text).any || requests(&plain) {
        return false;
    }
    let parts: Vec<_> = own.split([',', '!', '.', '\n']).map(str::trim).filter(|it| !it.is_empty()).collect();
    let over = |it: &&str| OVER.contains(it) || only_thanks(it) || WISHES.iter().any(|wish| it.starts_with(wish));
    // Below it can stand who wrote it.
    let named =
        parts.len() > 1 && !own.trim_end().ends_with(['.', '!']) && parts.last().is_some_and(|it| !it.contains(' '));
    TAKES_BACK.iter().any(|it| plain.contains(&format!(" {it} ")))
        || !parts.is_empty() && parts[..parts.len() - usize::from(named)].iter().all(over)
}

/// A question that waits stays open when whoever asked it adds a line, unless that says that it is over.
pub(crate) fn still_waits(w: &Connection, talk: i64, text: &str) -> Result<bool> {
    let open: bool =
        w.prepare_cached("SELECT waits AND stand < 3 FROM talks WHERE id = ?")?.query_row([talk], |r| r.get(0))?;
    Ok(open && !is_over(text))
}

/// `whom`: to how many it went, if that is known. `answers`: somebody else wrote before in this conversation.
fn wants(title: &str, text: &str, whom: Option<i64>, answers: bool) -> Wants {
    if is_calendar(title) {
        return Wants::Ends;
    }
    // A question has its sign in every language.
    if asks(text).any {
        return Wants::Now;
    }
    let own = small(text);
    let words = words_of(&own);
    let has = |all: &[&str]| words.iter().filter(|it| all.contains(it)).count();
    let plain = format!(" {} ", words.join(" "));
    // In every other language, only a question is one.
    if ends(text) || !is_english(&words) {
        return Wants::Ends;
    }
    if whom != Some(1)
        || has(BILL) > 0
        || BILL.iter().any(|it| title.to_lowercase().split_whitespace().any(|word| word == *it))
    {
        return Wants::Nothing;
    }
    if requests(&plain) {
        Wants::Soon
    } else if answers {
        Wants::Nothing
    } else {
        Wants::First
    }
}

/// So many letters of the person one after the other are looked at.
const OWN: usize = 20;

/// Since when somebody owes the person an answer in this talk. Nothing: nobody does, or nobody can tell. A wrong one is
/// worse than a missing one. A question is due at once, all else after two days.
///
/// What they wrote after a question of their own leaves the question open, unless it says that it is over.
pub(crate) fn answer_due(w: &Connection, talk: i64) -> Result<Option<i64>> {
    let mut letters = w.prepare_cached(
        "SELECT e.mine, e.at, e.text, e.whom, coalesce(e.bulk, t.bulk) OR coalesce(e.machine, t.machine), t.title, t.feed, f.kind
         FROM talks t JOIN feeds f ON f.key = t.feed AND f.kind IN ('mail', 'message') JOIN entries e ON e.talk = t.id
         WHERE t.id = ? ORDER BY e.at DESC, e.id DESC LIMIT ?",
    )?;
    let mut letters = letters.query(params![talk, OWN as i64 + 1])?;
    let (mut own, mut answers, mut of) = (vec![], false, None);
    while let Some(row) = letters.next()? {
        if !row.get::<_, bool>(0)? || own.len() == OWN {
            answers = true;
            break;
        }
        own.push((
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<i64>>(3)?,
            row.get::<_, bool>(4)?,
        ));
        of = Some((row.get::<_, String>(5)?, row.get::<_, String>(6)?, row.get::<_, String>(7)?));
    }
    let Some((title, feed, kind)) = of else { return Ok(None) };
    if own.first().is_some_and(|it| it.3) {
        return Ok(None);
    }
    let (mut due, mut last) = (None::<i64>, None);
    for (at, text, whom, _) in own.iter().filter(|it| !it.3) {
        let this = match wants(&title, text, *whom, answers) {
            Wants::Now => *at,
            Wants::Soon | Wants::First => at.saturating_add(2 * crate::DAY),
            Wants::Nothing => continue,
            Wants::Ends => break,
        };
        last = last.or(Some(*at));
        due = Some(due.map_or(this, |it| it.min(this)));
    }
    // Somebody answers from another address, and their program begins a new conversation. Of what is from before
    // nobody knows whether it was an answer.
    if let Some(last) = last.filter(|_| kind == "mail" && !title.is_empty()) {
        let elsewhere: bool = w
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM talks o JOIN entries e ON e.talk = o.id AND e.at > ?4 AND e.mine = 0 AND e.re IS NOT 0
                 WHERE o.feed = ?1 AND o.title = ?2 AND o.id <> ?3)",
            )?
            .query_row(params![feed, title, talk, last], |r| r.get(0))?;
        if elsewhere {
            return Ok(None);
        }
    }
    Ok(due)
}

fn to_everybody(sentence: &[&str]) -> bool {
    let plain = |word: &&str| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let says = sentence.iter().map(plain).filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ");
    says.is_empty() || EVERYBODY.iter().any(|it| says.starts_with(it))
}

/// The last of a talk, as whoever brought it knows it.
pub(crate) struct Last<'a> {
    pub talk: i64,
    pub person: Option<i64>,
    pub handle: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    /// It went to the person and to nobody else.
    pub alone: bool,
}

/// Whether the last of this talk waits for the person. The caller has seen that it is not theirs, and went not to many.
pub(crate) fn waits(w: &Connection, kind: Kind, it: &Last<'_>) -> Result<bool> {
    // Agents have their own questions, and what was said in a meeting was said to all.
    if matches!(kind, Kind::Agent | Kind::Meeting) || machine(it.handle) {
        return Ok(false);
    }
    let asks = asks(it.text);
    if !asks.any {
        let asked = request(it.text).filter(|says| kind == Kind::Mail && (it.alone || has_day(says)));
        return Ok(asked.is_some() && !is_calendar(it.title) && (took_part(w, it.talk)? || wrote(w, it.person)?));
    }
    let took_part = took_part(w, it.talk)?;
    if kind != Kind::Mail {
        return Ok(took_part);
    }
    Ok(took_part && asks.last || wrote(w, it.person)?)
}

/// Whether a talk is worth the person's time, who says so, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Worth {
    pub worth: bool,
    pub said: u8,
    pub why: Cow<'static, str>,
    /// What it would be without that which was learned.
    pub ruled: Option<Box<Worth>>,
}

/// The rules are not sure, so a model may say it.
const OPEN: u8 = 0;
const SURE: u8 = 1;
const PERSON: u8 = 3;

pub(crate) fn worth(
    w: &Connection,
    kind: Kind,
    it: &Last<'_>,
    came: &Came,
    robot: bool,
    waits: bool,
    at_work: &learns::AtWork<'_>,
) -> Result<Worth> {
    let says = |worth, said, why: &'static str| Ok(Worth { worth, said, why: why.into(), ruled: None });
    if !came.mine
        && let Some(worth) = told(w, it.person)?
    {
        return says(worth, PERSON, "");
    }
    // Agents, meetings and services bring only what is about the person.
    if !matches!(kind, Kind::Mail | Kind::Message) || waits || came.mine {
        return says(true, SURE, "");
    }
    let mail = kind == Kind::Mail;
    if mail && took_part(w, it.talk)? {
        return says(true, SURE, "You wrote in this conversation");
    }
    if mail
        && let Some((worth, why)) = learns::learned(w, it.person)?
        && (worth
            || !(wrote(w, it.person)?
                || is_safety(&came.title, it.text)
                || !robot && !came.bulk && ends_asking(it.text)))
    {
        let ruled = Some(Box::new(by_rules(w, kind, it, came, robot, at_work)?));
        return Ok(Worth { worth, said: SURE, why: why.into(), ruled });
    }
    by_rules(w, kind, it, came, robot, at_work)
}

/// The same for a letter of which nothing was learned.
fn by_rules(
    w: &Connection,
    kind: Kind,
    it: &Last<'_>,
    came: &Came,
    robot: bool,
    at_work: &learns::AtWork<'_>,
) -> Result<Worth> {
    let says = |worth, said, why: &'static str| Ok(Worth { worth, said, why: why.into(), ruled: None });
    if came.aside {
        return says(false, SURE, "Your mailbox has it among adverts, networks and lists");
    }
    if came.important == Some(true) {
        return says(true, SURE, "Your mailbox calls it important");
    }
    if came.bulk {
        return says(false, SURE, "It went to many at once");
    }
    if kind == Kind::Message {
        return says(!robot, SURE, "");
    }
    if !robot && wrote(w, it.person)? {
        return says(true, SURE, "You have written to them");
    }
    if let Some(session) = at_work.names(w, &came.name, &came.title, robot)? {
        return Ok(Worth {
            worth: true,
            said: SURE,
            why: format!("It names what the session {session} is about").into(),
            ruled: None,
        });
    }
    // A mailbox that marks what is important did not mark this one. Of any other only a machine is told from a person.
    says(came.important.is_none() && !robot, OPEN, "")
}

/// What the person said of all that comes from there.
fn told(w: &Connection, person: Option<i64>) -> Result<Option<bool>> {
    let said = w
        .prepare_cached("SELECT worth FROM people WHERE id = ?")?
        .query_row([person], |r| r.get::<_, Option<bool>>(0))
        .optional()?;
    Ok(said.flatten())
}

fn took_part(w: &Connection, talk: i64) -> Result<bool> {
    w.prepare_cached("SELECT EXISTS (SELECT 1 FROM entries WHERE talk = ? AND mine = 1)")?
        .query_row([talk], |r| r.get(0))
}

pub(crate) fn wrote(w: &Connection, person: Option<i64>) -> Result<bool> {
    w.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM people a JOIN people b ON coalesce(b.same, b.id) = coalesce(a.same, a.id)
         WHERE a.id = ? AND b.wrote = 1)",
    )?
    .query_row([person], |r| r.get(0))
}

/// It is about who gets in where the person has an account. Nothing that is only learned hides that.
fn is_safety(title: &str, text: &str) -> bool {
    const SAYS: &[&str] = &[
        "security",
        "verification",
        "verify your",
        "password",
        "passcode",
        "one-time",
        " code",
        "sign-in",
        "signed in",
        "sign in to",
        "log in to",
        "login",
        "new device",
        "two-factor",
        "suspicious",
        "unusual activity",
        "sicherheit",
        "passwort",
        "anmeldung",
        "mot de passe",
        "connexion",
        "contrase\u{f1}a",
    ];
    let low = format!(" {title} {}", crate::cut(text, 400)).to_lowercase();
    SAYS.iter().any(|it| low.contains(it))
}

/// It matters while it happens, and a day later to nobody.
pub(crate) fn brief(title: &str, text: &str) -> bool {
    const NOW: &[&str] = &[
        "boarding",
        "check-in is open",
        "check in now",
        "time to check in",
        "gate change",
        "seat change",
        "out for delivery",
        "arriving today",
        "starts in ",
        "starting now",
        "starting soon",
        "happening now",
        "is live now",
        "verification code",
        "security code",
        "sign-in code",
        "login code",
        "one-time code",
        "one-time password",
        "ends today",
        "ends tonight",
        "today only",
        "last chance",
    ];
    let low = format!("{title} {}", crate::cut(text, 400)).to_lowercase();
    NOW.iter().any(|it| low.contains(it))
}

/// The person wrote to all who are in this talk, and by that knows them.
pub(crate) fn knows(w: &Connection, talk: i64) -> Result<()> {
    w.prepare_cached(
        "UPDATE people SET wrote = 1 WHERE wrote = 0 AND id IN (SELECT person FROM entries WHERE talk = ? AND mine = 0)",
    )?
    .execute([talk])
    .map(drop)
}

/// Of a file from before these rules: whom the person wrote to, and which of the open talks wait.
pub(crate) fn begin(w: &Connection) -> Result<()> {
    w.execute(
        "UPDATE people SET wrote = 1 WHERE id IN (SELECT e.person FROM entries e JOIN feeds f ON f.key = e.feed AND f.kind <> 'agent'
         WHERE e.mine = 0 AND EXISTS (SELECT 1 FROM entries m WHERE m.talk = e.talk AND m.mine = 1 AND m.at > e.at))",
        [],
    )?;
    let mut all = w.prepare(
        "SELECT t.id, f.kind, e.mine, e.person, coalesce(p.handle, ''), e.text, t.title FROM talks t JOIN feeds f ON f.key = t.feed
         JOIN entries e ON e.id = (SELECT id FROM entries WHERE talk = t.id ORDER BY at DESC, id DESC LIMIT 1)
         LEFT JOIN people p ON p.id = e.person WHERE t.stand < 3 AND t.bulk = 0 AND t.waits = 0",
    )?;
    let mut all = all.query([])?;
    while let Some(row) = all.next()? {
        let (talk, kinds, mine): (i64, String, bool) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let (person, handle, text): (Option<i64>, String, String) = (row.get(3)?, row.get(4)?, row.get(5)?);
        let title: String = row.get(6)?;
        let last = Last { talk, person, handle: &handle, title: &title, text: &text, alone: false };
        if !mine && waits(w, talk_kind(&kinds), &last)? {
            w.execute("UPDATE talks SET waits = 1 WHERE id = ?", params![talk])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_one_to_the_person_and_not_what_stands_under_every_letter_of_a_shop() {
        let of = |text: &str| {
            let it = asks(text);
            (it.any, it.last)
        };
        for text in [
            "Your order has shipped. Questions? Please see our page.",
            "Do you have any questions? Call us.",
            "Need help?",
            "Didn't request this? Ignore this mail.",
            "It is at https://example.com/?q=a and www.example.com/?",
            "Fine.\n\nOn Monday Ada wrote:\n> Is Thursday fine?",
            "Thanks.\n-- \nBo\nWhat can we do for you?",
            "See below.\n---------- Forwarded message ---------\nIs it ready?",
            "Please let me know.",
            "",
        ] {
            assert_eq!(of(text), (false, false), "{text}");
        }
        for text in [
            "Is Thursday fine?",
            "Hello,\n\nthe paper is out. Do you want\n350 g instead?\n\nThanks,\nBo",
            "Kommst du am Freitag?",
            "Questions? See our page. And you, are you coming on Friday?",
        ] {
            assert_eq!(of(text), (true, true), "{text}");
        }
        for (text, says) in [
            ("Hello Ada, is Thursday fine?\n\nThanks,\nBo", "Is Thursday fine?"),
            ("The paper is out. Do you want\n350 g instead?\n\nBo", "Do you want 350 g instead?"),
            ("Is it red? And is it large? I can wait.", "And is it large?"),
            ("Yes.\n\nOn Monday Ada wrote:\n> Is Thursday fine?", ""),
        ] {
            assert_eq!(question(text).unwrap_or_default(), says, "{text}");
        }
        assert_eq!(question(&format!("Is it {}?", "very ".repeat(20))), None, "no line is as long as that");
        let long = "Is it fast? I tried it on two of them, and both took longer than the one that we had before.";
        assert_eq!(of(long), (true, false));
    }
}
