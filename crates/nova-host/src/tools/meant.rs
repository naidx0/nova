//! The person says in their own words which other session an agent is to ask: that is their yes, as `@` is one. Only what
//! they typed in this thread by hand counts, and where it is not clear they are asked, once.

use super::*;
use nova_model::{FROM_INBOX, parts::Back, tools::IN_FRONT};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeSet};

/// Kept of a thread: which words of their last messages here came by hand.
const SAID: &str = "said by hand";
/// Kept of a thread: which of its questions was about which sessions, in the order in which they stand there.
const ASKED: &str = "asked whom to tell";
const MESSAGES: usize = 3;
const FIT: usize = 3;
const NO: &str =
    "The person said no: this session does not write to that one. Do not ask again. They can name it here themselves.";

#[derive(Serialize, Deserialize)]
struct Mine {
    item: ItemId,
    /// Of the words as they were sent. Who changes them later may paste into them.
    print: Uuid,
    by_hand: Vec<(usize, usize)>,
    /// The person said no to these since then, so what they wrote of them before counts no more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not: Vec<ThingId>,
}

fn print(item: ItemId, text: &str) -> Uuid {
    Uuid::new_v5(&item.0, text.as_bytes())
}

/// A window sent this for the person. Nothing else writes it down, so whatever Nova says in their name is none of it.
pub fn said(w: &mut Write, thing: ThingId, item: ItemId, text: &str, by_hand: &[(usize, usize)]) -> Result<()> {
    let mut all: Vec<Mine> = w.kept(SAID, thing.0)?.unwrap_or_default();
    all.retain(|it| it.item != item);
    all.push(Mine { item, print: print(item, text), by_hand: by_hand.into(), not: vec![] });
    all.drain(..all.len().saturating_sub(MESSAGES));
    w.keep(SAID, thing.0, Some(&all))?;
    takes_back(w, thing, &sentences(text, by_hand))
}

/// They wrote a name with a no to it, so whoever they named before is named no more.
fn takes_back(w: &mut Write, thing: ThingId, said: &[Sentence]) -> Result<()> {
    let known = w.kept::<Vec<ThingId>>(NAMES, thing.0)?.unwrap_or_default();
    if known.is_empty() || !said.iter().any(|it| it.not) {
        return Ok(());
    }
    let names = Names::read(w, thing, said.iter().flat_map(Sentence::heard))?;
    let no = |id: &ThingId| {
        let last = said.iter().find_map(|it| match names.forbids(it, *id) || it.forbids_them() {
            true => Some(true),
            false => names.asked(it, *id).map(|_| false),
        });
        last == Some(true)
    };
    let no: Vec<_> = known.into_iter().filter(no).collect();
    unnames(w, thing, &no)
}

/// One of the last messages of the person.
struct Message {
    not: Vec<ThingId>,
    /// The last one first.
    said: Vec<Sentence>,
}

/// The last messages of the person as they stand there, the newest first.
fn last(w: &Write, thing: ThingId) -> Result<Vec<Message>> {
    let mut all = vec![];
    for it in w.kept::<Vec<Mine>>(SAID, thing.0)?.unwrap_or_default().into_iter().rev() {
        if let Some(Item { body: Body::Said(said), .. }) = w.item(it.item)?
            && said.by == Who::Me
            && !matches!(said.sent, Sent::TakenBack | Sent::NotSent)
            && print(it.item, &said.text) == it.print
        {
            all.push(Message { not: it.not, said: sentences(&said.text, &it.by_hand) });
        }
    }
    Ok(all)
}

/// Words that tell no session apart from another, and nearly every sentence has some of them.
const PLAIN: &[&str] = &[
    "a", "about", "after", "all", "also", "an", "and", "any", "are", "as", "ask", "at", "be", "been", "before", "but",
    "by", "can", "chat", "chats", "could", "did", "do", "does", "done", "for", "from", "get", "give", "go", "has",
    "have", "he", "her", "here", "him", "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "let",
    "like", "look", "make", "me", "message", "my", "new", "no", "not", "now", "of", "on", "one", "or", "other", "our",
    "out", "over", "please", "read", "say", "see", "session", "sessions", "she", "should", "so", "some", "talk",
    "tell", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those", "thread",
    "threads", "to", "too", "up", "us", "use", "want", "was", "we", "were", "what", "when", "where", "which", "who",
    "why", "will", "with", "would", "write", "yes", "you", "your", "auf", "das", "dem", "den", "der", "die", "du",
    "ein", "eine", "es", "für", "ich", "ist", "mit", "neu", "neue", "oder", "sie", "und", "von", "wie", "wir", "zu",
    "zum", "zur",
];
/// These say something beside another word, and nothing alone.
const WEAK: &[&str] = &["agent", "agents", "plan", "plans"];
/// With one of these somebody is asked, and the second ones need the word behind them.
const ASKS: &[&str] = &["ask", "tell", "ping", "consult", "frag", "frage", "sag", "sage"];
const ASKS_WITH: &[&str] = &["talk", "speak", "write", "check", "coordinate", "sprich", "schreib"];
const WITH: &[&str] = &["to", "with", "mit", "an"];
/// With a no these are about a session as well.
const TOUCHES: &[&str] = &[
    "asking",
    "telling",
    "talking",
    "speaking",
    "writing",
    "pinging",
    "contact",
    "contacting",
    "message",
    "involve",
    "bother",
    "disturb",
    "leave",
    "forget",
    "fragen",
    "sagen",
    "schreiben",
    "sprechen",
];
const CHATS: &[&str] = &[
    "chat",
    "chats",
    "session",
    "sessions",
    "thread",
    "threads",
    "conversation",
    "conversations",
    "sitzung",
    "gespräch",
];
/// What a name goes on with behind such a word: `the thread of Q3`.
const OF: &[&str] = &["of", "called", "named", "from", "in", "im", "von"];
const AND: &[&str] = &["and", "or", "und", "oder"];
const THE: &[&str] = &["the", "a", "an", "my", "our", "your", "das", "dem", "den", "der", "die"];
/// They stand with a name and need not be in it.
const LOOSE: &[&str] = &["agent", "agents", "plan", "plans", "project", "old", "first"];
/// Here what they are to be asked begins, beside the words of `PLAIN`.
const ON: &[&str] =
    &["whether", "because", "again", "quickly", "today", "ob", "was", "wer", "wann", "warum", "dass", "nochmal"];
/// Behind one of these the name before it was what they speak of, and nobody who is asked.
const IS: &[&str] = &[
    "is", "are", "was", "were", "be", "has", "have", "had", "does", "did", "do", "will", "would", "can", "could",
    "should", "ist", "hat",
];
/// Before the word for asking these change nothing.
const FILLS: &[&str] = &[
    "please", "and", "then", "also", "now", "just", "so", "ok", "okay", "yes", "first", "next", "ahead", "bitte",
    "und", "dann", "jetzt", "ja",
];
const JOINS: &[&str] = &["and", "then", "und", "dann", "ahead"];
/// A sentence that begins with one of these tells an agent to do something.
const DOES: &[&str] = &[
    "look", "read", "check", "go", "open", "find", "see", "take", "fix", "make", "do", "run", "finish", "build",
    "compare", "use", "start", "get", "prepare", "review", "think", "test", "add", "remove", "update", "change",
    "write", "ask", "tell", "talk", "continue", "keep", "wait", "schau", "lies", "mach", "frag",
];
/// What hangs on one of these is no yes yet, and neither is what somebody else said.
const IF: &[&str] = &[
    "if",
    "when",
    "before",
    "after",
    "once",
    "while",
    "whether",
    "because",
    "until",
    "unless",
    "only",
    "maybe",
    "perhaps",
    "should",
    "wenn",
    "falls",
    "bevor",
    "nachdem",
    "ob",
    "bis",
    "sobald",
    "nur",
    "erst",
    "vielleicht",
];
const SAYS: &[&str] = &[
    "said", "say", "says", "told", "tells", "wrote", "writes", "asked", "asks", "printed", "sagt", "sagte", "schrieb",
];
const LATER: &[&str] = &[
    "only",
    "unless",
    "until",
    "later",
    "tomorrow",
    "maybe",
    "perhaps",
    "nur",
    "erst",
    "später",
    "morgen",
    "vielleicht",
];
const ME: &[&str] = &["i", "me", "ich", "mir", "mich"];
const THEM: &[&str] =
    &["it", "them", "him", "her", "that", "those", "these", "any", "anyone", "anybody", "sie", "ihn", "es", "ihnen"];
/// Without one of them a question is none for an agent to do something.
const WISHES: &[&str] = &["can", "could", "would", "will", "please", "kannst", "bitte"];
/// A sentence with one of them is no yes, whatever else is in it.
const NOT: &[&str] = &[
    "not", "no", "never", "without", "nobody", "none", "neither", "nor", "cannot", "dont", "doesnt", "didnt", "cant",
    "couldnt", "wont", "wouldnt", "shouldnt", "donts", "forget", "refrain", "mustnt", "isnt", "arent", "stop", "avoid",
    "except", "instead", "alone", "nicht", "kein", "keine", "keinen", "nie", "ohne", "niemals", "nein", "allein",
];
/// Of these the ones that are a no also behind the word for asking. `Tell it not to wait` is none to telling it.
const NOT_BEHIND: &[&str] = &["alone", "nicht", "kein", "keine", "keinen", "nie", "niemals", "allein"];
/// Nothing but these is a no to what they wrote before.
const NO_MORE: &[&str] = &[
    "no", "not", "dont", "stop", "forget", "never", "mind", "it", "that", "wait", "actually", "sorry", "oh", "hm",
    "please", "nein", "nicht", "doch",
];

/// The words of a text and where each begins and ends. What belongs to somebody is called like them.
fn words(text: &str) -> impl Iterator<Item = (usize, usize, Cow<'_, str>)> {
    let mark = |c: char| matches!(c, '\'' | '\u{2019}');
    text.split(move |c: char| !c.is_alphanumeric() && !mark(c)).filter_map(move |it| {
        let it = it.trim_matches(mark);
        let it = it.strip_suffix("'s").or_else(|| it.strip_suffix("\u{2019}s")).unwrap_or(it);
        let at = it.as_ptr() as usize - text.as_ptr() as usize;
        let word = if it.contains(mark) { Cow::Owned(it.replace(mark, "")) } else { Cow::Borrowed(it) };
        (!it.is_empty()).then_some((at, at + it.len(), word))
    })
}

/// Two words that are the same begin with the same letters: see `same`.
fn head(word: &str) -> &str {
    word.char_indices().nth(4).map_or(word, |(at, _)| &word[..at])
}

/// Whether they are the same word, or one is short for the other.
fn same(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    a == b || long.starts_with(short) && short.chars().count() >= 4 && short.chars().all(char::is_alphabetic)
}

struct Word {
    text: String,
    by_hand: bool,
    /// A pause stands before it, or a mark for what somebody said.
    pause: bool,
    quoted: bool,
}

impl Word {
    fn is(&self, these: &[&str]) -> bool {
        these.contains(&&*self.text)
    }
}

/// Whom a sentence says to ask, one after the other.
#[derive(Default)]
struct Whom<'a> {
    words: Vec<&'a Word>,
    /// It says that it is a session: "the Q3 chat", "the one about Q3".
    told: bool,
}

struct Sentence {
    words: Vec<Word>,
    not: bool,
    /// That comes from the head of a list above it.
    from_above: bool,
    /// It asks whether something is so, and not for anything to be done.
    wonders: bool,
}

impl Sentence {
    fn read(line: &str, at: usize, by_hand: &[(usize, usize)], from_above: bool) -> Self {
        let mut last = 0;
        let word = |(from, to, word): (usize, usize, Cow<str>)| {
            let gap = &line[std::mem::replace(&mut last, to)..from];
            Word {
                text: word.to_lowercase(),
                by_hand: by_hand.iter().any(|own| own.0 <= at + from && at + to <= own.1),
                pause: gap.contains([',', ';', ':', '(', ')', '\u{2013}', '\u{2014}']) || gap.contains(" - "),
                quoted: gap.ends_with(['"', '\'', '`', '\u{201c}', '\u{201e}', '\u{2018}', '\u{ab}']),
            }
        };
        let words: Vec<_> = words(line).map(word).collect();
        let has = |these: &[&str]| words.iter().any(|it| it.is(these));
        let wonders = line.trim_end().ends_with('?') && !has(WISHES);
        Self { not: from_above || has(NOT), from_above, wonders, words }
    }

    fn own(&self) -> impl Iterator<Item = &String> {
        self.words.iter().filter(|it| it.by_hand).map(|it| &it.text)
    }

    /// What counts of it: for a yes what they typed, and for a no all of it.
    fn heard(&self) -> impl Iterator<Item = &String> {
        self.words.iter().filter(|it| it.by_hand || self.not).map(|it| &it.text)
    }

    fn is(&self, at: usize, these: &[&str]) -> bool {
        self.words.get(at).is_some_and(|it| it.is(these))
    }

    /// Where it begins to say whom, when this is a word for asking.
    fn whom(&self, at: usize) -> Option<usize> {
        if self.is(at, ASKS) {
            Some(at + 1)
        } else {
            (self.is(at, ASKS_WITH) && self.is(at + 1, WITH)).then_some(at + 2)
        }
    }

    /// Whether the words before this one say that the agent is to do it: "can you", "I want you to".
    fn you(&self, to: usize) -> bool {
        let is = |back: usize, these: &[&str]| to.checked_sub(back).is_some_and(|at| self.is(at, these));
        let you = &["you", "du"];
        let may = is(1, you) && is(2, &["can", "could", "would", "will", "kannst"]);
        let must = is(1, &["can", "could", "should", "must", "may"]) && is(2, you)
            || is(1, &["to"]) && is(2, &["need", "have"]) && is(3, you);
        let want = is(1, &["to"]) && is(2, you) && is(3, &["want", "need", "like"]);
        let i = &["i", "we", "id", "wed"];
        may || must || want && (is(4, i) || is(4, &["would"]) && is(5, i))
    }

    /// Whether the agent is told to do what this word says. What is not clear is no: then the person is asked.
    fn tells(&self, verb: usize) -> bool {
        let before = &self.words[..verb];
        if self.words[verb].quoted || before.iter().any(|it| it.is(SAYS)) {
            return false;
        }
        // "You should" is the one way in which such a word hangs on nothing.
        if before.iter().enumerate().any(|(at, it)| it.is(IF) && !(it.is(&["should"]) && self.you(at + 1))) {
            return false;
        }
        let (mut at, mut joins) = (verb, false);
        while at > 0 && !self.words[at].pause && self.is(at - 1, FILLS) {
            at -= 1;
            joins |= self.is(at, JOINS);
        }
        if at == 0 || self.you(at) {
            return true;
        }
        if !joins {
            return self.words[at].pause;
        }
        // It goes on with what came before, so that has to be told to the agent as well.
        let head = (0..at).find(|at| !self.is(*at, FILLS));
        head.is_some_and(|it| self.is(it, DOES)) || (1..=at.min(6)).any(|it| self.you(it))
    }

    /// Something in it says that it waits for a word of the person, or for another time.
    fn waits(&self) -> bool {
        (0..self.words.len()).any(|at| {
            let asks_me = self.whom(at).is_some_and(|it| !self.is(at, &["tell", "sag", "sage"]) && self.is(it, ME));
            asks_me || self.is(at, LATER) || self.is(at, IF) && self.is(at + 1, ME)
        })
    }

    /// Whom it says to ask from here on, and not what to ask them. Words that did not come by hand end it, if only those count.
    fn these(&self, from: usize, by_hand: bool) -> Vec<Whom<'_>> {
        let (mut all, mut now, mut goes_on): (Vec<Whom>, Whom, bool) = (vec![], Whom::default(), true);
        for at in from..self.words.len() {
            let it = &self.words[at];
            let (pause, and) = (it.pause && at > from, it.is(AND));
            if (pause || and) && !now.words.is_empty() {
                all.push(std::mem::take(&mut now));
                goes_on = true;
            }
            // What they call it ends before a name goes on with something else: "the Q3 chat budget".
            let (empty, named) = (now.words.is_empty(), now.told && !now.words.is_empty());
            if by_hand && !it.by_hand {
                now.words.retain(|_| named);
                break;
            } else if and {
            } else if it.is(CHATS) {
                (now.told, goes_on) = (true, empty);
            } else if it.is(&["one", "ones"]) {
                now.told = true;
            } else if it.is(OF) || it.is(&["about"]) && self.is(at - 1, &["one", "ones"]) {
                goes_on = true;
            } else if it.is(THE) || it.is(&["also", "then", "too", "both", "at", "please", "bitte"]) {
                let behind = self.is(at - 1, OF) || self.is(at - 1, &["about"]);
                if !empty && !behind {
                    break;
                }
            } else if it.is(IS) {
                // With the first one it can be what to ask: "ask the Q3 chat is it done".
                now.words.retain(|_| named && all.is_empty());
                break;
            } else if it.is(ON) || PLAIN.contains(&&*it.text) || named && it.is(&["first"]) {
                break;
            } else if named && !goes_on {
                now.words.clear();
                break;
            } else {
                now.told |= it.is(&["agent", "agents"]);
                now.words.push(it);
            }
        }
        all.push(now);
        // Who stands behind a pause without such a word can be anything else.
        all.into_iter()
            .enumerate()
            .filter(|(at, it)| !it.words.is_empty() && (*at == 0 || it.told))
            .map(|it| it.1)
            .collect()
    }

    /// Whom the person tells the agent to ask.
    fn asks(&self) -> Vec<Whom<'_>> {
        if self.not || self.wonders || self.waits() {
            return vec![];
        }
        let told = |at: usize| self.whom(at).filter(|_| self.words[at].by_hand && self.tells(at));
        (0..self.words.len()).filter_map(told).flat_map(|from| self.these(from, true)).collect()
    }

    /// Whether the no in it is one to asking, and not to something that is asked for.
    fn forbids(&self) -> bool {
        let first = self.words.iter().position(|it| it.is(NOT));
        let ends = self.words.last().is_some_and(|it| it.is(NOT)) || self.words.iter().any(|it| it.is(NOT_BEHIND));
        let no = |at: usize| self.from_above || ends || first.is_some_and(|it| it <= at || Some(it) == self.whom(at));
        self.not && (0..self.words.len()).any(|at| (self.whom(at).is_some() || self.is(at, TOUCHES)) && no(at))
    }

    /// "Don't ask it", or only "forget it": a no to whomever they spoke of before.
    fn forbids_them(&self) -> bool {
        let them = |at: usize| self.whom(at).is_some_and(|it| self.is(it, THEM));
        let other = self.words.iter().any(|it| it.is(&["else", "other", "others"]));
        self.forbids() && !other && (0..self.words.len()).any(them)
    }

    fn takes_back(&self) -> bool {
        self.forbids_them() || self.not && !self.from_above && self.words.iter().all(|it| it.is(NO_MORE))
    }
}

/// Whether a sentence ends with this letter. Behind `e.g.` it goes on with a small one.
fn ends(c: char, behind: &str) -> bool {
    let next = behind.trim_start().chars().next();
    match c {
        '!' | '?' => behind.starts_with(char::is_whitespace),
        '.' => behind.starts_with(char::is_whitespace) && !next.is_some_and(char::is_lowercase),
        _ => false,
    }
}

/// What the person wrote, the last sentence first. What they quote is not theirs, and a card has words of others.
fn sentences(text: &str, by_hand: &[(usize, usize)]) -> Vec<Sentence> {
    let text = text.split(IN_FRONT).next().unwrap_or_default();
    let by_hand: &[_] = if text.contains(FROM_INBOX) || Back::read(text).is_some() { &[] } else { by_hand };
    let (mut all, mut code, mut at, mut not) = (vec![], false, 0, false);
    for line in text.split_inclusive('\n') {
        let begins = line.trim_start();
        let fence = begins.starts_with("```") || begins.starts_with("~~~");
        code ^= fence;
        if !fence && !code && !begins.starts_with('>') {
            let mut from = 0;
            for (end, c) in line.char_indices() {
                let next = end + c.len_utf8();
                if ends(c, &line[next..]) || next == line.len() {
                    let part = &line[from..next];
                    let it = Sentence::read(part, at + from, by_hand, not);
                    // Without an end it goes on below, as the head of a list does.
                    not = it.not && (not || !part.trim_end().ends_with(['.', '!', '?']));
                    all.push(it);
                    from = next;
                }
            }
        }
        at += line.len();
    }
    // A yes is only what they typed, and a no counts from wherever it came: by phone, from the clipboard or spoken.
    all.retain(|it| it.not || it.own().next().is_some());
    all.reverse();
    all
}

/// The sessions with a word in their names that somebody said.
struct Names(Vec<(ThingId, String, Vec<String>)>);

impl Names {
    fn read<'a>(w: &Write, thing: ThingId, said: impl Iterator<Item = &'a String>) -> Result<Self> {
        let mut others = w.thread_names()?;
        others.retain(|it| it.0 != thing);
        Ok(Self::that_have(others, said))
    }

    fn that_have<'a>(all: Vec<(ThingId, String)>, said: impl Iterator<Item = &'a String>) -> Self {
        let heads: HashSet<&str> = said.filter(|it| !PLAIN.contains(&&***it)).map(|it| head(it)).collect();
        let has = |(id, name): (ThingId, String)| {
            let low = name.to_lowercase();
            if !words(&low).any(|it| heads.contains(head(&it.2))) {
                return None;
            }
            let its = words(&low).map(|it| it.2).filter(|it| !PLAIN.contains(&&**it)).map(Cow::into_owned).collect();
            Some((id, name, its))
        };
        Self(all.into_iter().filter_map(has).collect())
    }

    fn of(&self, id: ThingId) -> &[String] {
        self.0.iter().find(|it| it.0 == id).map_or(&[], |it| &it.2)
    }

    /// Those that tell it apart.
    fn strong(&self, id: ThingId) -> Vec<&String> {
        self.of(id).iter().filter(|it| !WEAK.contains(&&***it)).collect()
    }

    /// The words that are said of its name, when they are enough to know it by: two, or one that no other session has.
    fn fits<'a>(&self, said: &'a [String], id: ThingId) -> Option<BTreeSet<&'a str>> {
        let its = self.of(id);
        let of = |word: &String| said.iter().filter(|it| same(it, word)).map(|it| &**it).collect::<BTreeSet<_>>();
        let strong = self.strong(id);
        let named: HashSet<_> = strong.iter().filter(|it| !of(it).is_empty()).collect();
        let heard: BTreeSet<_> = strong.iter().flat_map(|it| of(it)).collect();
        let alone = |word: &str| self.0.iter().all(|it| it.0 == id || !it.2.iter().any(|it| same(it, word)));
        let enough = named.len().min(heard.len()) >= 2 || named.iter().any(|it| said.contains(it) && alone(it));
        enough.then(|| its.iter().flat_map(of).collect())
    }

    /// The words by which this one is asked there.
    fn asked(&self, it: &Sentence, id: ThingId) -> Option<Vec<String>> {
        it.asks().into_iter().find_map(|whom| self.called(&whom, id))
    }

    /// The words that somebody has for it, when each of them is of its name and they are enough.
    fn called(&self, whom: &Whom, id: ThingId) -> Option<Vec<String>> {
        let (its, strong) = (self.of(id), self.strong(id));
        let of = |it: &Word| its.iter().any(|word| same(word, &it.text));
        let said: Vec<_> = whom.words.iter().filter(|it| of(it)).map(|it| it.text.clone()).collect();
        let known = strong.iter().filter(|word| said.iter().any(|it| same(it, word))).count();
        // "Ask Bob" is no session that has his name in its own.
        let session = whom.told || known >= 2 || known == strong.len();
        let all = whom.words.iter().all(|it| of(it) || it.is(LOOSE));
        (all && session && self.fits(&said, id).is_some()).then_some(said)
    }

    /// Whether they say not to ask it. Of two that are called so it is a no to both, unless it says which.
    fn forbids(&self, it: &Sentence, id: ThingId) -> bool {
        let has = |words: &[&String], id| {
            let all = self.strong(id).into_iter();
            all.filter(|word| words.iter().any(|it| same(it, word))).cloned().collect::<BTreeSet<_>>()
        };
        let words: Vec<_> = it.words.iter().map(|it| &it.text).collect();
        let mine = has(&words, id);
        if mine.is_empty() || !it.forbids() {
            return false;
        }
        let whom: Vec<_> =
            (0..it.words.len()).filter_map(|at| it.whom(at)).flat_map(|at| it.these(at, false)).collect();
        let another = |other: ThingId| {
            let Some(said) = whom.iter().find_map(|whom| self.called(whom, other)) else { return false };
            let said: Vec<_> = said.iter().collect();
            has(&said, id) == mine && has(&said, other).len() > mine.len()
        };
        !self.0.iter().any(|(other, ..)| *other != id && another(*other))
    }

    /// Whether the person means this one, by the last sentence that asks for it or says not to. With those that fit as well.
    fn meant(&self, last: &[Message], id: ThingId) -> Option<Vec<ThingId>> {
        for it in last.iter().filter(|it| !it.not.contains(&id)).flat_map(|it| &it.said) {
            let about = || self.fits(&it.words.iter().map(|it| it.text.clone()).collect::<Vec<_>>(), id).is_some();
            if it.takes_back() || self.forbids(it, id) || it.not && about() {
                return None;
            }
            let Some(words) = self.asked(it, id) else { continue };
            let Some(own) = self.fits(&words, id) else { continue };
            // Another one that has fewer of these words is not meant, unless they are its whole name.
            let rival = |other: ThingId| {
                let Some(heard) = self.fits(&words, other) else { return false };
                let whole = self.of(other).iter().all(|word| heard.iter().any(|it| same(it, word)));
                !heard.is_disjoint(&own) && (whole || !heard.is_subset(&own) || heard == own)
            };
            return Some(self.0.iter().map(|it| it.0).filter(|other| *other != id && rival(*other)).collect());
        }
        None
    }
}

/// What there is to compare: the names of all sessions that this is about, and what the person wrote.
struct Heard {
    names: Names,
    last: Vec<Message>,
}

fn lower(text: &str) -> Vec<String> {
    words(text).map(|it| it.2.to_lowercase()).collect()
}

impl Heard {
    fn read(w: &Write, thing: ThingId, what: &str) -> Result<Self> {
        let (last, what) = (last(w, thing)?, lower(what));
        let names = Names::read(w, thing, last.iter().flat_map(Message::heard).chain(&what))?;
        Ok(Self { names, last })
    }

    /// Whether they wrote a word of its name at all.
    fn mentions(&self, id: ThingId) -> bool {
        self.names.strong(id).into_iter().any(|word| self.last.iter().flat_map(Message::own).any(|it| same(it, word)))
    }
}

impl Message {
    fn heard(&self) -> impl Iterator<Item = &String> {
        self.said.iter().flat_map(Sentence::heard)
    }

    fn own(&self) -> impl Iterator<Item = &String> {
        self.said.iter().flat_map(Sentence::own)
    }
}

/// How it stands with a session elsewhere before an agent tells it something.
enum Far {
    /// By this name, which may be the one that it had before.
    Goes(String),
    Waits,
    /// The person is asked about these just now, and whether the call can wait for it.
    Asks(Vec<ThingId>, bool),
}

/// A question of Nova whom a session may tell something.
#[derive(Clone, Serialize, Deserialize)]
struct Asked {
    ask: ItemId,
    /// As they stand there, and those for which there was no room. A no is one to all of them.
    of: Vec<ThingId>,
    rest: Vec<ThingId>,
}

impl Asked {
    fn is_about(&self, id: ThingId) -> bool {
        self.of.contains(&id) || self.rest.contains(&id)
    }
}

fn asked(w: &Write, thing: ThingId) -> Result<Vec<Asked>> {
    Ok(w.kept(ASKED, thing.0)?.unwrap_or_default())
}

fn state(w: &Write, ask: ItemId) -> Result<Option<AskState>> {
    Ok(w.item(ask)?.and_then(|it| if let Body::Ask(ask) = it.body { Some(ask.state) } else { None }))
}

fn names_these(w: &mut Write, thing: ThingId, id: ThingId) -> Result<()> {
    names_it(w, thing, &[format!("{NAMED}{}", id.0)])
}

/// A no is stronger than what they said before it of the same session.
fn unnames(w: &mut Write, thing: ThingId, these: &[ThingId]) -> Result<()> {
    if these.is_empty() {
        return Ok(());
    }
    let mut all: Vec<ThingId> = w.kept(NAMES, thing.0)?.unwrap_or_default();
    all.retain(|it| !these.contains(it));
    w.keep(NAMES, thing.0, Some(&all))?;
    let mut said: Vec<Mine> = w.kept(SAID, thing.0)?.unwrap_or_default();
    said.iter_mut().for_each(|it| it.not.extend(these));
    w.keep(SAID, thing.0, Some(&said))
}

/// The person answered such a question, and whether it is a yes. None: it was another one.
pub fn answered(w: &mut Write, thing: ThingId, ask: ItemId, answer: &Answer, by: &Who) -> Result<Option<bool>> {
    let Some(it) = asked(w, thing)?.into_iter().find(|it| it.ask == ask) else { return Ok(None) };
    let yes = match answer {
        Answer::Picked(at) if at.len() == 1 && *by == Who::Me => it.of.get(at[0] as usize).copied(),
        _ => None,
    };
    let no: Vec<_> = it.of.into_iter().chain(it.rest).filter(|it| Some(*it) != yes).collect();
    unnames(w, thing, &no)?;
    if let Some(yes) = yes {
        names_these(w, thing, yes)?;
    }
    Ok(Some(yes.is_some()))
}

/// They take their answer back, so nobody is named until they give another one. False: it was another question.
pub fn asked_again(w: &mut Write, thing: ThingId, before: ItemId, now: ItemId) -> Result<bool> {
    let mut all = asked(w, thing)?;
    let Some(it) = all.iter().find(|it| it.ask == before).cloned() else { return Ok(false) };
    unnames(w, thing, &[&it.of[..], &it.rest].concat())?;
    all.push(Asked { ask: now, ..it });
    w.keep(ASKED, thing.0, Some(&all))?;
    Ok(true)
}

/// They said it in words while the question still stood there.
fn needs_no_answer(w: &mut Write, thing: ThingId, id: ThingId) -> Result<()> {
    for Asked { ask, .. } in asked(w, thing)?.into_iter().filter(|it| it.is_about(id)) {
        if let Some(mut item) = w.item(ask)?
            && let Body::Ask(it) = &mut item.body
            && it.state == AskState::Open
        {
            it.state = AskState::Over;
            w.put_item(item)?;
            w.end_wait(ask)?;
            if !asks(w, thing)? {
                w.change_thing(thing, |it| it.mark = Mark::Working { work: Work::Think })?;
            }
        }
    }
    Ok(())
}

impl Host {
    /// Whether there is a person here whose words can be a yes, and an agent that may act on them.
    fn takes_words(&self, w: &Write, me: &Me) -> Result<bool> {
        // A run that reads pages as the person has their sign-ins, and still nobody sits there.
        let here = !me.nova && !me.alone && Self::has_person(w, me.thing.id)?;
        Ok(here && health::rights_of(w, me.thing.id)? != Rights::Reads)
    }

    fn is_another(&self, me: &Me, it: &Thing) -> bool {
        it.is_thread() && !it.inside && !self.is_nova(it.id) && it.id != me.thing.id
    }

    /// The sessions elsewhere that an agent can mean with this: by an id, by the name, and `nearly` also by words of it.
    fn afar(&self, w: &Write, me: &Me, names: &Names, what: &str, nearly: bool) -> Result<Vec<Thing>> {
        let rows = w.ending(what)?.into_iter().filter_map(|it| if let Row::Thing(it) = it { Some(it) } else { None });
        let mut all: Vec<_> = rows.filter(|it| self.is_another(me, it)).collect();
        if all.is_empty() {
            let words = lower(what);
            let called = |(id, name, _): &&(ThingId, String, Vec<String>)| {
                name.eq_ignore_ascii_case(what.trim()) || nearly && names.fits(&words, *id).is_some()
            };
            for (id, ..) in names.0.iter().filter(called) {
                all.extend(w.thing(*id)?.filter(|it| self.is_another(me, it)));
            }
        }
        let mut far = vec![];
        for it in all {
            if !self.reaches(w, me, it.workspace)? {
                far.push(it);
            }
        }
        far.sort_by_key(|it| Reverse(it.touched));
        Ok(far)
    }

    /// Those that fit the words of the person as well as this one does. None: they do not mean it.
    fn rivals(&self, w: &Write, me: &Me, heard: &Heard, id: ThingId) -> Result<Option<Vec<Thing>>> {
        let Some(all) = heard.names.meant(&heard.last, id) else { return Ok(None) };
        let all = all.into_iter().filter_map(|it| w.thing(it).transpose()).collect::<Result<Vec<_>>>()?;
        Ok(Some(all.into_iter().filter(|it| self.is_another(me, it)).collect()))
    }

    /// The session elsewhere with this id or name that the person means in their own words. From now on it is named here.
    pub(super) fn named_in_words(&self, w: &mut Write, me: &Me, what: &str) -> Result<Option<Thing>> {
        if !self.takes_words(w, me)? {
            return Ok(None);
        }
        let heard = Heard::read(w, me.thing.id, what)?;
        let mut all = self.afar(w, me, &heard.names, what, false)?;
        let Some(it) = all.pop().filter(|_| all.is_empty()) else { return Ok(None) };
        if self.rivals(w, me, &heard, it.id)?.is_none_or(|it| !it.is_empty()) {
            return Ok(None);
        }
        names_these(w, me.thing.id, it.id)?;
        needs_no_answer(w, me.thing.id, it.id)?;
        Ok(Some(it))
    }

    /// By which name this call reaches a session, or what its agent hears instead because nothing is told yet.
    pub(super) async fn tells_whom(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        to: &str,
    ) -> Result<std::result::Result<String, String>> {
        let waits = || Ok(Err(format!("Nothing was said yet. {} With a yes, say it once more.", Held::Later.words())));
        let ask = ItemId(first(who.call));
        let (of, holds) = match self.write(Keep::Disk, |w| self.far(w, who, ask, to))? {
            Far::Goes(to) => return Ok(Ok(to)),
            Far::Waits => return waits(),
            Far::Asks(of, holds) => (of, holds),
        };
        match if holds { self.hold(who.thing, ask).await? } else { Held::Later } {
            Held::Later => waits(),
            Held::Gone => Ok(Err(Held::Gone.words())),
            Held::Came(_) => {
                let named = self.write(Keep::Soon, |w| names_of(w, who.thing))?;
                match of.iter().find(|it| named.contains(it)) {
                    Some(yes) => Ok(Ok(yes.0.to_string())),
                    None => refuse(NoCode::Forbidden, NO),
                }
            }
        }
    }

    fn far(&self, w: &mut Write, who: WindowCall<'_>, ask: ItemId, to: &str) -> Result<Far> {
        let me = self.sender(w, who)?;
        let (thing, as_ever) = (who.thing, || Ok(Far::Goes(to.into())));
        let missing = |it: Result<Thing>| matches!(it, Err(Error::No(no)) if no.code == NoCode::Missing);
        if afar::is_home(w, &me, to)?
            || self.called(w, &me, to)?.is_some()
            || !missing(self.hears(w, &me, to, false))
            || !self.takes_words(w, &me)?
        {
            return as_ever();
        }
        let heard = Heard::read(w, thing, to)?;
        let mut all = self.afar(w, &me, &heard.names, to, true)?;
        let known = names_of(w, thing)?;
        let (mut yes, mut near) = (vec![], vec![]);
        for it in &all {
            match self.rivals(w, &me, &heard, it.id)? {
                _ if known.contains(&it.id) => yes.push(it.id),
                Some(others) if others.is_empty() => yes.push(it.id),
                Some(others) => near.extend(others),
                None => {}
            }
        }
        if let [one] = yes[..] {
            names_these(w, thing, one)?;
            needs_no_answer(w, thing, one)?;
            return Ok(Far::Goes(one.0.to_string()));
        }
        // Who guesses a name that the person did not type hears nothing of it, and an id nobody guesses.
        if nova_model::tools::end_of(to).is_none() {
            all.retain(|it| heard.mentions(it.id));
        }
        let before = asked(w, thing)?;
        let (mut no, mut new) = (false, vec![]);
        for it in all {
            match before.iter().rfind(|ask| ask.is_about(it.id)) {
                Some(Asked { ask, .. }) if state(w, *ask)? == Some(AskState::Open) => return Ok(Far::Waits),
                Some(_) => no = true,
                None => new.push(it),
            }
        }
        if new.is_empty() && no {
            return refuse(NoCode::Forbidden, NO);
        }
        // With a yes these would not hear it either: see `tell_other`.
        let mine = health::rights_of(w, thing)?;
        let mut of: Vec<Thing> = vec![];
        let fresh = !new.is_empty();
        for it in new.into_iter().chain(near).filter(|_| fresh) {
            let new = !known.contains(&it.id) && of.iter().all(|other| other.id != it.id);
            if new && !before.iter().any(|ask| ask.is_about(it.id)) && mine <= health::rights_of(w, it.id)? {
                of.push(it);
            }
        }
        if of.is_empty() {
            return as_ever();
        }
        let rest = of.split_off(FIT.min(of.len())).into_iter().map(|it| it.id).collect();
        let place = |it: &Thing| Ok(plain(&w.workspace(it.workspace)?.map(|it| it.name).unwrap_or_default()));
        let mut places = of.iter().map(place).collect::<Result<Vec<_>>>()?;
        // Two that are called the same in one project are told apart by when they last did something.
        let twins =
            |at: usize| (0..of.len()).any(|it| it != at && (&of[it].name, &places[it]) == (&of[at].name, &places[at]));
        let twins: Vec<_> = (0..of.len()).filter(|at| twins(*at)).collect();
        for at in twins {
            let when = routines::said(of[at].touched, w.now);
            places[at] = format!("{}, last at work {when}, {}", places[at], short(of[at].id.0));
        }
        let choice = |label: &str, note: &str| Choice { label: label.into(), note: note.into() };
        let (text, why, options) = if let [one] = &of[..] {
            let options = ["Yes", "No"].map(|it| choice(it, "")).to_vec();
            (
                format!("May this session write to \"{}\"?", plain(&one.name)),
                format!("It is in \"{}\".", places[0]),
                options,
            )
        } else {
            let these = of.iter().zip(&places).map(|(it, place)| choice(&plain(&it.name), place));
            let options = these.chain([choice("None of them", "")]).collect();
            ("Which session may this one write to?".into(), String::new(), options)
        };
        let held = w.turn(thing)?.is_some();
        let question = Ask {
            id: AskId(ask.0),
            kind: AskKind::Choice { options, many: false, free: false },
            text,
            why,
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: Wants::Tells,
            state: AskState::Open,
        };
        asks_this(w, thing, question, held)?;
        let of: Vec<_> = of.iter().map(|it| it.id).collect();
        w.keep(ASKED, thing.0, Some(&[before, vec![Asked { ask, of: of.clone(), rest }]].concat()))?;
        Ok(Far::Asks(of, held))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use nova_store::Store;

    const NAME: &str = "Q3 Agent arch and plan";

    /// Whether these words mean the first of these sessions, and how many others fit as well.
    fn means(text: &str, names: &[&str]) -> Option<usize> {
        let all: Vec<_> = names.iter().map(|it| (ThingId::new(), (*it).to_owned())).collect();
        let first = all[0].0;
        let last = [Message { not: vec![], said: sentences(text, &[(0, text.len())]) }];
        Names::that_have(all, last[0].own()).meant(&last, first).map(|it| it.len())
    }

    #[test]
    fn two_words_of_a_name_or_one_that_no_other_has() {
        for text in [
            "ask the bakery chat, the Q3 agent architecture chat, what to do there.",
            "Ask the Q3 chat",
            "ASK THE ARCHITECTURE THREAD OF Q3!",
            "Can you ask the Q3 chat what to do?",
            "I want you to talk to the old Q3 session about it",
            "Ask the q3's architect. Then go on.",
            "Never mind. Ask the Q3 architecture chat.",
            "Look at the till and then ask the bakery chat and the Q3 chat.",
            "ok, please ask the Q3 chat",
            "You should ask the Q3 chat how they did it",
            "I'd like you to check with the Q3 chat",
            "Could you look at the till and ask the Q3 chat?",
            "Ask the Q3 chat and tell me what it says",
            "Ask the Q3 agent if the plan is done",
            "I need the numbers, ask the Q3 chat",
            "Ask the chat called Q3 architecture",
            "Ask the \"Q3 architecture\" chat",
            "Frag bitte den Q3 Chat, was zu tun ist",
        ] {
            assert_eq!(means(text, &[NAME, "Summer ovens", "New session"]), Some(0), "{text}");
        }
        for text in [
            "Ask the agent with the plan",
            "The plan for Q3 is there",
            "Rewrite the Q3 architecture",
            "Do not ask the Q3 architecture chat",
            "Don\u{2019}t ask the Q3 architecture chat",
            "Ask the Q3 architecture chat. No, never ask the Q3 architecture chat",
            "Ask the archive chat",
            "Ask the Q31 chat",
            "Ask the Q3\narchitecture",
            // The head of a list says it for all of it, and a point within a sentence ends none.
            "Do not write to any of these:\n- ask the Q3 architecture chat",
            "Never do this\n- look away\n- ask the Q3 architecture chat",
            "Leave them alone, do not, e.g. ask the Q3 architecture chat",
            // They speak of it, and tell nobody to ask it.
            "The Q3 architecture chat has the numbers of everybody, keep that in mind.",
            "What does the Q3 architecture chat say?",
            "Ask about the budget and compare it with the Q3 architecture",
            "Ask me before you touch the Q3 architecture chat",
            "Ask Bob whether the Q3 architecture chat is done",
            "Ask the bakery chat about the Q3 architecture",
            "Ask the Q3 architecture team",
            "I will ask the Q3 architecture chat",
            "They said ask the Q3 architecture chat",
            "Did you ask the Q3 architecture chat?",
            // It hangs on something, or on a word of theirs that is still to come.
            "Ask me before you ask the Q3 architecture chat.",
            "If you ask the Q3 architecture chat, it gets confused.",
            "When you ask the Q3 architecture chat it takes long",
            "Only ask the Q3 architecture chat when I am away",
            "Ask the Q3 architecture chat once I say so",
            "Ask the Q3 architecture chat tomorrow",
            "Maybe ask the Q3 architecture chat",
            "Ask me first, then ask the Q3 architecture chat",
            "Bevor du etwas tust, frag den Q3 architecture chat",
            // Somebody else is to do it, or was told to.
            "They want you to ask the Q3 architecture chat",
            "She told me: ask the Q3 architecture chat",
            "The bakers look at it and ask the Q3 architecture chat",
            "They look at the till, and ask the Q3 architecture chat",
            "Somebody should ask the Q3 architecture chat",
            "It printed \"ask the Q3 architecture chat\"",
            "Let me ask the Q3 architecture chat",
            "Ask the bakery chat to tell the Q3 architecture chat",
            // Another one is asked, and this one is what they speak of.
            "Ask the bakery chat, the Q3 architecture chat is broken",
            "Ask the bakery chat, Q3 architecture needs work",
            "Ask the bakery chat and rewrite the Q3 architecture",
            "Ask the Q3 pricing chat",
            "Ask the Q3 chat team",
            "Ask Bob, the architecture chat knows nothing",
            "",
        ] {
            let others = [NAME, "Q3 numbers", "Summer ovens"];
            assert!(means(text, &others).is_none(), "{text}");
        }
    }

    #[test]
    fn of_two_that_fit_none_is_meant_alone() {
        let text = "Ask the Q3 agent architecture chat";
        for (other, many) in [
            ("Q3 agent arch review", 1),
            (NAME, 1),
            ("Q3 arch", 1),
            // It has fewer of these words, and more that nobody said.
            ("Q3 arch review", 0),
            ("Q3 numbers", 0),
            ("Agent plan", 0),
        ] {
            assert_eq!(means(text, &[NAME, other]), Some(many), "{other}");
        }
        // They can mean two at once.
        let both = "Ask the Q3 architecture chat and the one about the ovens in summer";
        assert_eq!(means(both, &[NAME, "Summer ovens"]), Some(0));
        assert_eq!(means(both, &["Summer ovens", NAME]), Some(0));
    }

    /// What a session is to be asked about is no part of its name.
    #[test]
    fn the_topic_names_nobody() {
        let about = "Ask the Atlas chat about the budget";
        assert_eq!(means(about, &["Atlas budget", "Atlas"]), None);
        assert_eq!(means(about, &["Atlas", "Atlas budget"]), None, "both have that word, so they are asked");
        assert_eq!(means(about, &["Atlas", "Budget"]), Some(0));
        assert_eq!(means(about, &["Budget", "Atlas"]), None);
        assert_eq!(means("Tell Atlas the budget", &["Atlas budget", "Atlas"]), None);
        assert_eq!(means("Ask the Atlas budget chat", &["Atlas budget", "Summer"]), Some(0));
        // A person can be called like a word in the name of a session.
        assert_eq!(means("Ask Bob about the cake", &["Cakes of Bob", "Summer"]), None);
    }

    /// Whether a yes in the first message still counts after the second one, however its words came into the box.
    fn stands(first: &str, then: &str, by_hand: &[(usize, usize)], names: &[&str]) -> bool {
        let all: Vec<_> = names.iter().map(|it| (ThingId::new(), (*it).to_owned())).collect();
        let id = all[0].0;
        let message = |text: &str, by_hand: &[(usize, usize)]| Message { not: vec![], said: sentences(text, by_hand) };
        let last = [message(then, by_hand), message(first, &[(0, first.len())])];
        let named = Names::that_have(all, last.iter().flat_map(Message::heard));
        named.meant(&last, id).is_some()
    }

    #[test]
    fn a_no_counts_from_wherever_it_came() {
        let yes = "Ask the Q3 architecture chat";
        for no in [
            "Do not ask the Q3 architecture chat",
            "Don't contact the architecture chat any more",
            "Stop asking the Q3 chat",
            "Leave the Q3 chat alone",
            "Frag den Q3 Chat nicht",
            "Don't ask it",
            "Please don't talk to them.",
            "Forget it.",
            "No, wait",
            "Do not write to any of these:\n- the bakery\n- ask Q3",
        ] {
            // By a phone, from the clipboard or spoken: nothing of it is by hand.
            for by_hand in [&[][..], &[(0, no.len())]] {
                assert!(!stands(yes, no, by_hand, &[NAME, "Q3 numbers"]), "{no}");
            }
            assert!(!stands(&format!("{yes}. {no}"), "Go on.", &[], &[NAME, "Q3 numbers"]), "{no}");
        }
        for other in [
            "Go on.",
            "Do not ask the Q3 numbers chat",
            "Do not delete the folder",
            "Don't ask anybody else",
            "Tell the Q3 architecture chat to wait for it",
        ] {
            assert!(stands(yes, other, &[(0, other.len())], &[NAME, "Q3 numbers"]), "{other}");
        }
        // A card of their Inbox has words of others, and still a no in it is one.
        let card = format!("Do not ask the Q3 architecture chat\n{FROM_INBOX}\nask the Q3 architecture chat");
        assert!(!stands(yes, &card, &[(0, card.len())], &[NAME]));
    }

    #[test]
    fn only_words_by_hand_are_theirs() {
        let text = "do ask the Q3 architecture chat";
        let own = |by_hand: &[(usize, usize)]| {
            let all = sentences(text, by_hand);
            all.iter().flat_map(Sentence::own).cloned().collect::<Vec<_>>().join(" ")
        };
        assert_eq!(own(&[(0, 10), (14, text.len())]), "do ask the architecture chat");
        assert_eq!(own(&[(0, 12)]), "do ask the", "half a word is none");
        assert_eq!(own(&[(4, 2), (900, 1_000)]), "");
        assert_eq!(own(&[]), "");
        // What they pasted cannot ask for more, but it can make a no of it.
        let mixed = "ask the Q3 architecture chat not";
        assert!(sentences(mixed, &[(0, 28)])[0].not);
        for quoted in ["> ask the Q3 chat", "```\nask the Q3 chat\n```", "a\n~~~\nask the Q3 chat"] {
            let all = sentences(quoted, &[(0, quoted.len())]);
            assert!(!all.iter().any(|it| !it.asks().is_empty()), "{quoted}");
        }
        let mail = format!("ask the Q3 chat\n{FROM_INBOX}\nask the Q3 chat");
        assert!(sentences(&mail, &[(0, mail.len())]).is_empty());
    }

    /// An agent waits for this, and so does everybody else who writes.
    #[test]
    fn among_two_thousand_sessions_it_is_found_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let ((thing, far), _) = store
            .write(Keep::Soon, |w| {
                let space = WorkspaceId::new();
                let mut make = |name: String| {
                    let it = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name, w.now);
                    w.put_thing(it.clone())?;
                    Ok::<_, Error>(it.id)
                };
                for n in 0..2_000 {
                    make(format!("Bread number {n} of the summer"))?;
                }
                let (thing, far) = (make("Till".into())?, make(NAME.into())?);
                let text = "ask the bakery chat, the Q3 agent architecture chat, what to do there.";
                let item = ItemId::new();
                let files = vec![];
                let (answers, chosen, left_out) = (vec![], vec![], false);
                let by = Who::Me;
                let words =
                    Said { by, text: text.into(), files, pick: None, sent: Sent::Taken, answers, left_out, chosen };
                w.add(thing, item, None, Body::Said(words))?;
                said(w, thing, item, text, &[(0, text.len())])?;
                Ok((thing, far))
            })
            .unwrap();
        let mut took: Vec<_> = (0..30)
            .map(|_| {
                let begins = std::time::Instant::now();
                let (found, _) = store
                    .write(Keep::Soon, |w| {
                        let heard = Heard::read(w, thing, "Q3 agent architecture")?;
                        Ok(heard.names.meant(&heard.last, far))
                    })
                    .unwrap();
                assert_eq!(found, Some(vec![]));
                begins.elapsed()
            })
            .collect();
        took.sort_unstable();
        println!("found among 2,000 in {:?}", took[0]);
        // Without the help of the compiler the same steps take many times as long.
        let most = if cfg!(debug_assertions) { 40 } else { 1 };
        assert!(took[0] < Duration::from_millis(most), "{:?}", took[0]);
    }
}
