//! Everything that came in, from everywhere, as one kind of thing: a talk with people in it. The words lie in a file of
//! their own (`nova-brain`), and a window gets only what it shows.

use crate::{
    DecisionId, HostId, Ms, Pick, ThingId,
    wrote::{DoLetter, Wrote},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Parts of the week in the river, three hours each.
pub const PARTS: usize = 56;
pub const PART: Ms = 3 * 3_600_000;
/// What was done with talks can be taken back for so long.
pub const BACK: Ms = 30 * 24 * 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Mail,
    Message,
    Meeting,
    Agent,
    /// GitHub, Linear and whatever else brings cards.
    Service,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    #[default]
    New,
    Seen,
    Later,
    Done,
}

/// Where things come from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub on: bool,
    /// Agents may read it. Anybody can have written what is in it, so the person says so first.
    pub agents: bool,
    /// Once a day newer talks of it go to the model of Nova. The person says that by itself, and `agents` first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    /// How many talks of it are open, and of these worth the person's time.
    pub open: u32,
    #[serde(default)]
    pub worth: u32,
    #[serde(default)]
    pub later: u32,
    /// How many of the open ones nobody has read.
    #[serde(default)]
    pub new: u32,
    /// In how many of the open ones the person wrote last. They stand in Sent and not among what came.
    #[serde(default, skip_serializing_if = "no_one")]
    pub sent: u32,
    pub looked: Ms,
    /// What the site is called where its letters can be opened. Empty: nobody knows one, or the engine is older.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
    /// Why the last look brought nothing. Empty: it went well.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wrong: String,
    /// How much came in each part of the last week, the oldest first.
    pub parts: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    pub id: i64,
    pub feed: String,
    pub kind: Kind,
    /// What it is called where it came from. On another computer with the same mailbox or service it is the same talk. Empty:
    /// it is only here, or an older engine says it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub same: String,
    pub title: String,
    pub who: String,
    pub line: String,
    pub at: Ms,
    pub many: u32,
    /// The person wrote the latest entry, breaking ties by insertion order.
    #[serde(default)]
    pub mine: bool,
    /// When it belongs in No answer yet if nobody else writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_at: Option<Ms>,
    /// Author of the newest matching entry, which can differ from the latest writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_mine: Option<bool>,
    /// Author of the matching entry, which can precede the latest one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_who: Option<String>,
    pub stand: Stand,
    /// Somebody waits for a word of the person.
    pub waits: bool,
    /// The sentence that asks, in what came last. Empty: nobody waits, or it is too long for a line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub asks: String,
    /// Sent to many at once.
    pub bulk: bool,
    /// So many more get an answer to all than an answer. Nothing: nobody knows it, or an older engine says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub others: Option<u32>,
    /// A program wrote it, and nobody reads an answer to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deaf: bool,
    /// A person wrote it to this person alone. An older engine does not say it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<ThingId>,
    /// The card that it came as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<DecisionId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub topic: String,
    /// It is worth the person's time, and why or why not.
    #[serde(default)]
    pub worth: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// Of a meeting: who spoke, and how long it took. Nothing: it is none, or an older engine says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub met: Option<Box<Met>>,
}

impl Talk {
    /// What goes for all that needs nobody is not for this: a person wrote it to this person alone, and nobody has read it.
    pub fn stays(&self) -> bool {
        self.alone && self.stand == Stand::New
    }
}

/// The place of what was said in meetings.
pub const MEETINGS: &str = "meetings";

/// What one knows of a meeting beside its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Met {
    /// Who spoke first stands first.
    pub who: Vec<String>,
    /// From the first word to the last. Nothing: when each was said is not written there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<Ms>,
    /// It was not written down to its end.
    pub broke: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: i64,
    pub who: String,
    pub mine: bool,
    pub at: Ms,
    pub text: String,
}

fn no_one(many: &u32) -> bool {
    *many == 0
}

/// With these a letter begins. In more than one word: "Good morning Ada".
const GREETINGS: &[&str] = &[
    "hi",
    "hello",
    "hey",
    "dear",
    "good morning",
    "good afternoon",
    "good evening",
    "greetings",
    "hallo",
    "liebe",
    "lieber",
    "guten tag",
    "guten morgen",
    "bonjour",
    "bonsoir",
    "salut",
    "cher",
    "ch\u{e8}re",
    "hola",
    "buenos d\u{ed}as",
    "ciao",
];
/// A greeting and a name have no more letters.
const GREETED: usize = 48;

/// "Ada", "Mr. Byron" and "team" are whom one greets. "can you send it by Friday" is what one says.
fn is_name(it: &str) -> bool {
    let words: Vec<_> = it.split_whitespace().collect();
    words.len() < 2 || words.len() < 4 && words.iter().all(|it| it.starts_with(char::is_uppercase))
}

/// The words of a letter after whom it greets: "is Thursday fine?" of "Hello Ada, is Thursday fine?".
pub fn past_greeting(text: &str) -> &str {
    let text = text.trim_start();
    let low = text.chars().take(GREETED).flat_map(char::to_lowercase).collect::<String>();
    let greets = |it: &&&str| low.strip_prefix(**it).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    let Some(greeting) = GREETINGS.iter().find(greets) else { return text };
    let begins = text.char_indices().nth(greeting.chars().count()).map_or(text.len(), |it| it.0);
    let ends = |it: &(usize, char)| {
        let title = ["Mr", "Mrs", "Ms", "Dr", "Prof"].iter().any(|title| text[..it.0].ends_with(title));
        matches!(it.1, ',' | '!' | ':' | '?' | '\n' | '\u{2013}' | '\u{2014}') || it.1 == '.' && !title
    };
    let end = text.char_indices().take(GREETED).skip(greeting.chars().count()).find(ends);
    let end = end.filter(|it| is_name(&text[begins..it.0]));
    // "Hi, is it ready?" has no name, and "Hello again?" is what it says itself.
    let rest = end.filter(|it| it.1 != '?').map_or(text, |(at, sign)| text[at + sign.len_utf8()..].trim_start());
    if rest.is_empty() { text } else { rest }
}

#[test]
fn a_line_begins_after_the_greeting() {
    for (text, says) in [
        ("Hello Ada, is Thursday fine?", "is Thursday fine?"),
        ("Good morning Ada! The paper is out.", "The paper is out."),
        ("Hi, the paper is out", "the paper is out"),
        ("Ch\u{e8}re Ada, le papier est l\u{e0}", "le papier est l\u{e0}"),
        ("Highlights of the week, and more", "Highlights of the week, and more"),
        ("Hello Ada", "Hello Ada"),
        ("Dear Mr. Byron, is Thursday fine?", "is Thursday fine?"),
        ("Hi team, the paper is out", "the paper is out"),
        ("Hi can you send it by Friday, please?", "Hi can you send it by Friday, please?"),
        ("Hey are you free Thursday, or Friday?", "Hey are you free Thursday, or Friday?"),
        ("Hello Ada,", "Hello Ada,"),
        (
            "Hi can you look at the third page of the long plan for me, please",
            "Hi can you look at the third page of the long plan for me, please",
        ),
        ("", ""),
    ] {
        assert_eq!(past_greeting(text), says);
    }
}

/// Where in a letter that begins what it only repeats of the ones before: all after it. Its length: it repeats nothing,
/// or answers in between, or passes something on, which is what it is about.
pub fn repeats_from(text: &str) -> usize {
    let begins = |line: &str| {
        let low = line.trim().to_lowercase();
        let wrote = ["wrote:", "schrieb:", "crit :", "crit:", "escribi\u{f3}:"].iter().any(|end| low.ends_with(end));
        wrote || low.starts_with('-') && low.contains("original message") || low.starts_with("_____")
    };
    let quote = |line: &str| line.trim_start().starts_with('>');
    let (mut at, mut lines) = (0, vec![]);
    for line in text.split_inclusive('\n') {
        lines.push((at, line));
        at += line.len();
    }
    let Some(first) = lines.iter().position(|it| begins(it.1) || quote(it.1)) else { return text.len() };
    let rest = &lines[first + usize::from(begins(lines[first].1))..];
    let marked = rest.iter().find(|it| !it.1.trim().is_empty()).is_none_or(|it| quote(it.1));
    let between = marked && rest.iter().any(|it| !it.1.trim().is_empty() && !quote(it.1) && !begins(it.1));
    // "On Monday Ada" and "wrote:" can be two lines.
    let two = first > 0 && begins(lines[first].1) && lines[first - 1].1.trim_start().starts_with("On ");
    let from = lines[first - usize::from(two)].0;
    if between || text[..from].trim().is_empty() { text.len() } else { from }
}

/// What was learned, with the talk that says so.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub id: i64,
    pub text: String,
    pub talk: i64,
    pub at: Ms,
    /// Of that talk: where it is from, what it is about, who said the last of it, and what.
    #[serde(default)]
    pub feed: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub said: String,
}

/// What was put in order while nobody looked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dream {
    pub at: Ms,
    pub came: u32,
    pub waits: u32,
    pub sorted: u32,
    pub facts: Vec<Fact>,
}

/// An agent did this with so many talks, all at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sorting {
    /// With this number it is taken back.
    pub batch: i64,
    pub by: ThingId,
    pub many: u32,
    /// "to done"
    pub to: String,
    pub at: Ms,
}

/// What Nova learned of somebody from what the person did with their letters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Habit {
    pub person: i64,
    /// By this it is the same person on another computer.
    pub handle: String,
    pub who: String,
    /// They are important from now on, or are not.
    pub worth: bool,
    /// After so many letters.
    pub many: u32,
}

/// As one says it in a sentence.
pub fn counted(many: usize) -> String {
    const WORDS: [&str; 11] = ["none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.get(many).map_or_else(|| many.to_string(), |it| (*it).into())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stream {
    /// This engine understands Received, Sent and No Answer.
    #[serde(default)]
    pub ways: bool,
    /// Of what is from before that it still works out who wrote last. Until then it stands among what came.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sorting: bool,
    pub feeds: Vec<Feed>,
    pub talks: Vec<Talk>,
    /// There are more like these.
    pub more: bool,
    /// Open now, and of these who waits.
    pub open: u32,
    pub waits: u32,
    /// Open and worth the person's time.
    #[serde(default)]
    pub worth: u32,
    /// Open cards of letters that have their talk here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub letters: Vec<DecisionId>,
    #[serde(default)]
    pub later: u32,
    /// How many of the open ones lie in each pile, in the order of `Pile`.
    #[serde(default)]
    pub piles: [u32; 3],
    /// Everything that was learned of what came in.
    #[serde(default)]
    pub learned: u32,
    pub dream: Option<Dream>,
    /// What agents did in the last day, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sorted: Vec<Sorting>,
    /// What was learned in the last hour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub habits: Vec<Habit>,
    /// The model that reads what the rules leave open. Nothing: the person chose none. And which agents can,
    /// each with who gets the words. Empty: that hangs on the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader: Option<Pick>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readers: Vec<(String, String)>,
    /// What one can choose among these. Nothing: this engine is older and knows no filters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sifts: Option<Sifts>,
    /// The letters that the person writes, the newest first, and those that went a moment ago.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrote: Vec<Wrote>,
    /// This engine keeps and sends them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes: bool,
    /// The end of the last part of the river.
    pub now: Ms,
}

/// Whose name what the reading of letters took has in Usage, in the place of an agent.
pub const LETTERS: &str = "letters";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    #[default]
    Open,
    Later,
    Done,
}

/// What is looked at first, and what can wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pile {
    /// Somebody wrote it.
    People,
    /// A service, an agent or a machine did.
    Updates,
    /// It went to many at once.
    Letters,
}

/// A pull request as it stands there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    /// `open`, `draft`, `merged` or `closed`.
    pub state: String,
    pub who: String,
    pub from: String,
    pub into: String,
    pub body: String,
    pub at: Ms,
    /// Whether it goes in without a conflict. Nothing: GitHub is still at it.
    pub fits: Option<bool>,
    pub commits: Vec<String>,
    /// Lines added and removed in each.
    pub files: Vec<(String, u32, u32)>,
    /// Passed, failed, or nothing while it runs.
    pub checks: Vec<(String, Option<bool>)>,
    pub said: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MailWay {
    Received,
    Sent,
    NoAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    /// Who asks has a place for what was sent. An older window says nothing of it: what came and what was sent are one
    /// list for it, and nothing goes from there.
    #[serde(default)]
    pub ways: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<MailWay>,
    #[serde(default)]
    pub words: String,
    #[serde(default)]
    pub feed: Option<String>,
    #[serde(default)]
    pub which: Which,
    #[serde(default)]
    pub pile: Option<Pile>,
    /// Of what is open only what is worth the person's time.
    #[serde(default)]
    pub worth: bool,
    /// Only an engine that says `Stream::sifts` is asked for this. An older one would answer as if nothing were chosen.
    #[serde(default, skip_serializing_if = "Sift::is_empty")]
    pub sift: Sift,
    /// The answer says how many came since each of these: only the window knows when a day begins at its wall.
    /// Without them nothing at all is counted: `Stream::sifts` is there and empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<Ms>,
    /// This one stays though no filter fits it: one reads it, and with that it is unread no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<i64>,
    /// Who asks shows nothing of what the person writes, so none of it goes there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bare: bool,
    pub count: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            ways: true,
            way: None,
            words: String::new(),
            feed: None,
            which: Which::Open,
            pile: None,
            worth: false,
            sift: Sift::default(),
            days: vec![],
            keep: None,
            bare: false,
            count: 0,
        }
    }
}

/// What one lets through. Of one kind any of them is enough, and every kind that says something has to fit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Sift {
    /// Who wrote it, by the name that stands in the line: that of its source when nobody is named.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub who: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub feeds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<Ms>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    /// Out of sight until one takes that back. What waits for the person comes through all the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_who: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_feeds: Vec<String>,
}

impl Sift {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The same as the engine does it, for what a window has without asking. `who`: the name in the line.
    pub fn fits(&self, who: &str, feed: &str, at: Ms, unread: bool, waits: bool) -> bool {
        let has = |all: &[String], it: &str| all.iter().any(|one| one == it);
        (self.who.is_empty() || has(&self.who, who))
            && (self.feeds.is_empty() || has(&self.feeds, feed))
            && self.since.is_none_or(|since| at >= since)
            && (!self.unread || unread)
            && (waits || !has(&self.not_who, who) && !has(&self.not_feeds, feed))
    }
}

/// How many there would be with each filter, beside those of the other kinds that are chosen. Those of 0 are not named.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sifts {
    /// Those with the most first, and only the first of them.
    pub who: Vec<(String, u32)>,
    pub feeds: Vec<(String, u32)>,
    /// In the order in which they were asked for.
    pub days: Vec<u32>,
    pub unread: u32,
    /// All that fit, also those that are not in the answer.
    pub all: u32,
    /// What is hidden now, each with how many it hides.
    pub not_who: Vec<(String, u32)>,
    pub not_feeds: Vec<(String, u32)>,
}

/// What can be done with talks. All of it can be taken back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoTalk {
    New,
    Seen,
    Done,
    Later(Ms),
    Topic(String),
}

impl DoTalk {
    /// Where they went, for the end of a line: "to done".
    pub fn to(&self) -> String {
        match self {
            Self::New => "to new".into(),
            Self::Seen => "to read".into(),
            Self::Done => "to done".into(),
            Self::Later(_) => "to later".into(),
            Self::Topic(topic) if topic.is_empty() => "to no topic".into(),
            Self::Topic(topic) => format!("to {topic}"),
        }
    }
}

/// A talk by its name at the source, for a computer whose number of it a window does not know.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Same {
    /// The address of the mailbox in small letters, or the key of the service.
    pub source: String,
    pub talk: String,
    /// Up to when the person knew it.
    pub at: Ms,
}

/// What an agent did with talks that another computer of the person can have, too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub batch: i64,
    pub at: Ms,
    pub does: DoTalk,
    /// Only those that still stand so.
    pub same: Vec<Same>,
}

/// How something is done with talks while their computer is away. An older engine passes over it and does the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct How {
    /// With the same key it is done once, however often it is asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<Uuid>,
    /// Up to when the person knew each of the talks. One in which something came since stays as it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<Ms>,
    /// And with these, as far as they are here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub same: Vec<Same>,
    /// An agent did it then, on another computer. What the person did with a talk since counts more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sorted: Option<Ms>,
    /// And with all the others that this finds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<Box<Rest>>,
}

/// All that a look finds and that needs nobody, beside what whoever asks has before them already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rest {
    pub look: Look,
    /// These they have, and leave.
    pub but: Vec<i64>,
    /// Up to when it came, of what was written to them and of what went to many. What is newer they have not seen.
    pub upto: [Ms; 2],
}

impl How {
    fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// A file that came with a letter. `part`: how its mailbox finds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    pub name: String,
    pub bytes: u64,
    pub part: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoFeed {
    /// This folder has what was said in meetings.
    Meetings(String),
    /// What the program Messages of this Mac has.
    Messages,
    /// With false it goes, and all that came of it.
    On(bool),
    Agents(bool),
    Asks(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskBrain {
    Look(Look),
    Talk(i64),
    /// The same, and before that what is still missing of the conversation is brought from its mailbox.
    Whole(i64),
    /// Where it is on the web, for one that does not say it itself.
    Place(i64),
    /// What is attached to this letter of a talk.
    Files(i64),
    /// The same of the letter that this card is about.
    CardFiles(DecisionId),
    /// This file of it is to lie on that computer, and where.
    Attached {
        letter: i64,
        file: Attached,
    },
    Do {
        talks: Vec<i64>,
        does: DoTalk,
        #[serde(default, skip_serializing_if = "How::is_plain")]
        how: How,
    },
    /// What a window at another computer of the person keeps, for when this one is away. `had`: what it has already.
    Copy {
        had: u64,
    },
    /// Somebody waits for the person, and the window at this computer could say so. Nobody has touched the computer for so
    /// long. All that ask in the same moment hear which one it is: the one that the person is at. `front`: they have Nova
    /// in front of them there, and then no other one says it.
    Tells {
        on: HostId,
        idle: Ms,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        front: bool,
    },
    /// What agents did after this number, and what of theirs was taken back after that one.
    Moved {
        since: i64,
        back: i64,
    },
    Undo(i64),
    /// What was done with this key is taken back. If it was not done yet it never is.
    Back(Uuid),
    /// All that was learned, the newest first.
    Facts,
    Forget(i64),
    /// This was learned, and the person has seen it over the list.
    Told(i64),
    /// The person says whether a talk is worth their time. `always`: all that comes from who wrote it.
    Worth {
        talk: i64,
        worth: bool,
        always: bool,
    },
    /// What was learned of this person is taken back, and nothing is learned of them again.
    Unlearn(i64),
    /// An agent got this talk from the person.
    Given(i64),
    /// The pull request that this card is about.
    Pull(DecisionId),
    /// A letter that the person writes. `Begin` gives it back, all others `Well`.
    Letter(DoLetter),
    /// Whom these letters are the beginning of, those first to whom the person wrote before.
    Names(String),
    Feed {
        key: String,
        does: DoFeed,
    },
    /// The person says who reads what the rules leave open. With this first words of letters go to that maker. Nothing: nobody
    /// does any more.
    Reads(Option<Pick>),
    /// Everything is looked at now, and put in order.
    Now,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GotBrain {
    Stream(Stream),
    Talk {
        id: i64,
        entries: Vec<Entry>,
        facts: Vec<Fact>,
    },
    Facts(Vec<Fact>),
    /// Nothing: it has no place there.
    Place(Option<String>),
    Files {
        letter: i64,
        files: Vec<Attached>,
    },
    /// Where the file lies.
    Attached(String),
    Pull(Box<Pull>),
    Letter(Box<Wrote>),
    /// `Ada Byron <ada@example.com>`, or the address alone.
    Names(Vec<String>),
    /// With this number it is taken back.
    Did(i64),
    /// The same with all the rest, and how many more of each source that were.
    DidAll {
        batch: i64,
        rest: Vec<(String, u32)>,
    },
    /// The newest talks that are open or put off, and of these the words of as many as there is room for. The same turn: it
    /// is what the window has.
    Copy {
        turn: u64,
        stream: Box<Stream>,
        said: Vec<(i64, Vec<Entry>)>,
    },
    Tells(HostId),
    /// `back`: each with a number of its own, and the number of what was done.
    Moved {
        sorted: Vec<Moved>,
        back: Vec<(i64, i64)>,
    },
    Well,
}

#[cfg(test)]
mod tests {
    use super::repeats_from;

    #[test]
    fn what_a_letter_only_repeats_is_known_and_what_it_says_never_is() {
        let own = |text: &'static str| text[..repeats_from(text)].trim_end();
        assert_eq!(own("Yes.\n\nOn Mon, Ada wrote:\n> Is it?\n> Ada\n"), "Yes.");
        assert_eq!(own("Yes.\nOn Mon, 1 Dec 2026, Ada\n<ada@example.com> wrote:\n\nIs it?\n"), "Yes.");
        assert_eq!(own("Yes.\n> Is it?\n"), "Yes.");
        assert_eq!(own("Yes.\n-----Original Message-----\nFrom: Ada\n\nIs it?"), "Yes.");
        for whole in [
            "Only this.",
            // Answers stand between the questions.
            "Hello.\nOn Mon, Ada wrote:\n> Is it?\nYes.\n> And that?\nNo.",
            // It is all there is.
            "> Is it?\n> Ada",
            "See this.\n---------- Forwarded message ----------\nFrom: Bo\n\nHello.",
            "",
        ] {
            assert_eq!(repeats_from(whole), whole.len(), "{whole}");
        }
    }
}
