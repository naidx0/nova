//! What the box offers while one writes: the rest of the word, the right word for one that is misspelt, and what to say
//! next. All of it is worked out here, out of this talk, the names of the project's files and a list of words. Nothing is
//! asked of a model and nothing leaves the computer.
//!
//! How words are weighed, that the one shown stays while one types through it, and which slips count is taken from the
//! word engine of Oh My Pi (`crates/predict/src/ngram`, MIT), made much smaller. `words.bin` is made by `tools/words.py`.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use nova_model::{Body, HostId, ItemId, Ms, ThingId, Up, Who, Why, files::Files};
use serde::{Deserialize, Serialize};

use crate::habits::{Habits, Lesson, PIECE, asks_for_a_secret, cannot_be_taken_back, could_be_secret, plain};
use crate::{Desk, Show};

/// What a person can switch off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Help {
    /// The rest of a word, and the right one for one that is misspelt.
    Words,
    /// The right word for a clear slip, without a key.
    Slips,
    /// What to say next.
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    /// These bytes of the text make way for `word`.
    pub over: Range<usize>,
    pub word: String,
    /// What comes behind what is typed: the rest of the word, and what followed it before. Nothing: the word before the caret is wrong, and `word` is the right one.
    pub rest: Option<String>,
}

/// So sure it has to be. Oh My Pi shows at 0.15 and is wrong nearly once a word. Here half of what is shown is to be right.
const SURE: f32 = 0.4;
/// What changes by itself has to be right more than that.
const CLEAR: f32 = 0.95;
/// So much of the end of a talk is read, and longer texts in the box get no help.
const READS: usize = 64 * 1024;
const LONG: usize = 20_000;
/// So many messages in a row in which nobody took what was offered.
const PASSED: u8 = 10;
const DAY: Ms = 24 * 3_600_000;
/// So many sentences of other talks are read for words.
const SENTENCES: usize = 400;
const OFTEN: f32 = 1.8;
const MOSTLY: f32 = 0.6;

/// How often in a row something was passed over, and from when on it is offered again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Rests {
    passed: u8,
    from: Ms,
}

impl Rests {
    /// True when it rests from now on, until the day of the person is over.
    fn went(&mut self, taken: bool, now: Ms, ahead: Ms) -> bool {
        self.passed = if taken { 0 } else { self.passed + 1 };
        let rests = self.passed >= PASSED;
        if rests {
            *self = Self { passed: 0, from: (crate::table::day_of(now, ahead) + 1) * DAY - ahead };
        }
        rests
    }
}

/// The words of a talk and the files of its project.
#[derive(Default)]
pub struct Near {
    of: Option<(usize, usize)>,
    /// By how it is written in small letters: how much it counts, and how it is written.
    words: BTreeMap<String, (f32, String)>,
    files: Arc<Files>,
    /// All that was said, the newest text first, and where each word of it stands there.
    text: String,
    said: Vec<Word>,
    /// Where each word with a follower stands, newest text first.
    positions: BTreeMap<String, Vec<usize>>,
    /// The sentences of the person here and elsewhere, in small letters and as they were written, and how much each counts.
    own: Vec<(String, String, f32)>,
    /// Whether they wrote in the language of the list last.
    ours: Option<bool>,
}

/// There are ten thousand of them in a long talk.
struct Word {
    from: u32,
    /// What is never offered has no letters.
    long: u8,
    /// A sentence or a part of it ends here, or what follows is not offered.
    ends: bool,
}

/// Without the sentences that could hold a key or a password, and without what follows "the password is:" or one more line of
/// a key.
fn without_secrets(text: &str) -> impl Iterator<Item = &str> {
    let mut follows = false;
    text.lines().flat_map(sentences).filter(move |it| {
        let it = it.trim();
        let secret = could_be_secret(it);
        let left_out = secret || follows;
        follows = secret && (it.ends_with(':') || !it.contains(char::is_whitespace));
        !left_out
    })
}

/// The point in `cart.ts` ends none.
fn sentences(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let mut ends = rest.match_indices(['.', '?', '!']).map(|(at, _)| at + 1);
        let end = ends.find(|at| rest[*at..].starts_with(char::is_whitespace)).unwrap_or(rest.len());
        let (one, more) = rest.split_at(end);
        rest = more;
        (!one.is_empty()).then_some(one)
    })
}

impl Near {
    /// Reads again what is new. An answer that is still being written waits until it is whole.
    pub fn read(&mut self, desk: &Desk, thing: ThingId) {
        let mut left = READS;
        let chat = desk.chat(thing);
        // What it is about to do is what one speaks of.
        let plan = chat.into_iter().flat_map(crate::chat::Chat::newest).find_map(|item| match &item.body {
            Body::Plan(plan) => Some(plan),
            _ => None,
        });
        let plan = plan.into_iter().flat_map(|plan| &plan.phases).flat_map(|it| &it.steps);
        let talk = chat
            .into_iter()
            .flat_map(crate::chat::Chat::newest)
            .filter_map(|item| match &item.body {
                Body::Words { text, done: true } => Some((false, text.as_str())),
                Body::Said(said) => Some((said.by == Who::Me, nova_model::own_words(&said.text))),
                _ => None,
            })
            .take_while(|(_, text)| {
                let more = left > 0;
                left = left.saturating_sub(text.len());
                more
            });
        let mine = chat.into_iter().flat_map(crate::chat::Chat::newest).filter_map(|item| match &item.body {
            Body::Said(said) if said.by == Who::Me => Some(nova_model::own_words(&said.text)),
            _ => None,
        });
        let habits = desk.habits.get().filter(|_| desk.learns());
        let project = desk.thing(thing).map(|it| it.workspace);
        let texts: Vec<(bool, &str)> = plan.map(|step| (false, step.text.as_str())).chain(talk).collect();
        self.files = desk.files(thing);
        let of =
            (texts.len() + habits.map_or(0, |it| it.news) * 10_000, texts.iter().map(|(_, text)| text.len()).sum());
        if self.of.replace(of) == Some(of) {
            return;
        }
        self.words.clear();
        self.text.clear();
        self.said.clear();
        for (mine, text) in texts {
            let text = &text[..text.floor_char_boundary(READS)];
            for part in without_secrets(text) {
                self.learn(part, mine);
                self.follow(part);
            }
        }
        let own = habits.map(|it| it.sentences(project, desk.now())).unwrap_or_default();
        let mut mine = mine;
        self.ours = mine.find_map(speaks_ours).or_else(|| habits?.newest().into_iter().find_map(speaks_ours));
        for (text, _) in own.iter().take(SENTENCES) {
            self.learn(text, true);
            self.follow(text);
        }
        self.positions.clear();
        for (at, it) in self.said.iter().enumerate().filter(|(_, it)| !it.ends) {
            let word = &self.text[it.from as usize..][..usize::from(it.long)];
            self.positions.entry(word.to_lowercase()).or_default().push(at);
        }
        self.own = own.into_iter().map(|(text, much)| (text.to_lowercase(), text.to_owned(), much)).collect();
        self.own.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    }

    /// A familiar message can start with one letter. For a recent one we need two.
    fn whole(&self, before: &str) -> Option<Hint> {
        if before.is_empty() || before.starts_with(char::is_whitespace) {
            return None;
        }
        let small = before.to_lowercase();
        let from = self.own.partition_point(|it| it.0 < small);
        let mut all = self.own[from..].iter().take_while(|it| it.0.starts_with(&small));
        let first = all.next()?;
        let (mut best, mut last, mut sum) = (first, first, first.2);
        for it in all {
            if it.2 > best.2 {
                best = it;
            }
            sum += it.2;
            last = it;
        }
        let typed = before.chars().count();
        let least = if typed == 1 { OFTEN } else { 0.7 };
        if best.2 < least || cannot_be_taken_back(&best.1) || could_be_secret(&best.1) {
            return None;
        }
        // In sorted order, what the first and last share is common to them all.
        let text = if best.2 >= sum * MOSTLY {
            // A long request seen once is unlikely to repeat on just a few letters.
            if best.2 < OFTEN && !before.contains(char::is_whitespace) && best.1.split_whitespace().nth(4).is_some() {
                best.1.split_whitespace().next()?
            } else {
                best.1.as_str()
            }
        } else {
            let same = first.0.bytes().zip(last.0.bytes()).take_while(|(a, b)| a == b).count();
            let shared = &best.1[..best.1.floor_char_boundary(same)];
            shared.rsplit_once(char::is_whitespace)?.0
        };
        let rest: String = text.chars().skip(typed).collect();
        (rest.chars().count() >= 2).then(|| Hint {
            over: before.len()..before.len(),
            word: rest.clone(),
            rest: Some(rest),
        })
    }

    /// In the first words of a message nothing says which language it is. Then it is that of the last one.
    fn in_ours(&self, before: &str) -> bool {
        speaks_ours(before).or(self.ours).unwrap_or(true)
    }

    fn learn(&mut self, text: &str, mine: bool) {
        for word in text.split_whitespace().map(bare).filter(|word| (4..=80).contains(&word.len())) {
            let odd = word.contains(|c: char| !c.is_alphabetic() && c != '\'');
            // No addresses, and nothing that could be a key.
            if word.contains("://") || odd && word.len() > 24 && !word.contains(['/', '.']) {
                continue;
            }
            let small = word.to_lowercase();
            // A capital that only begins a sentence is none.
            let known = LIST.find(&small).is_some();
            let as_it_is =
                if known && !word.chars().skip(1).any(char::is_uppercase) { small.clone() } else { word.into() };
            // One's own words may be slips. What was written twice is meant.
            let it = self.words.entry(small).or_insert((0.0, as_it_is));
            it.0 = (it.0 + if mine && !known { 0.5 } else { 1.0 }).min(5.0);
        }
    }

    fn follow(&mut self, text: &str) {
        for line in text.lines() {
            for token in line.split_whitespace() {
                let word = bare(token);
                // No code, no addresses, and nothing that could be a key.
                let plain = word.len() <= 24 && is_word(word) && !word.is_empty() && !token.contains(['`', '*']);
                let ends = !plain || !token.ends_with(char::is_alphanumeric);
                let (from, word) = (self.text.len() as u32, if plain { word } else { "" });
                self.text.push_str(word);
                self.said.push(Word { from, long: word.len() as u8, ends });
            }
            if let Some(last) = self.said.last_mut() {
                last.ends = true;
            }
        }
    }

    /// How it went on when the last words were said before, in this talk: three of them, or two and the first letters of
    /// the next. Never beyond the end of the sentence.
    fn goes_on(&self, before: &str) -> Option<Hint> {
        let line = &before[before.rfind('\n').map_or(0, |n| n + 1)..];
        let words = line.split_whitespace().rev().take(4).take_while(|it| is_word(it));
        let mut last: Vec<_> = words.map(str::to_lowercase).collect();
        last.reverse();
        let ended = line.ends_with(char::is_whitespace);
        let begun = if ended { None } else { last.last().cloned() };
        let part = begun.as_ref().and_then(|begun| self.after(&last[..last.len() - 1], begun, 2));
        let rest: String = match part {
            Some(words) => words.chars().skip(begun?.chars().count()).collect(),
            None if ended => self.after(&last, "", 3)?,
            None => format!(" {}", self.after(&last, "", 3)?),
        };
        let from = before.len();
        (rest.chars().count() > if rest.starts_with(' ') { 3 } else { 1 }).then(|| Hint {
            over: from..from,
            word: rest.clone(),
            rest: Some(rest),
        })
    }

    /// What was said after these words and begins so, when it was the same at least every second time.
    fn after(&self, last: &[String], begins: &str, least: usize) -> Option<String> {
        let last = &last[last.len().saturating_sub(3)..];
        if last.len() < least {
            return None;
        }
        let long = last.len();
        let word = |it: &Word| &self.text[it.from as usize..][..usize::from(it.long)];
        let small = |it: &Word| word(it).chars().flat_map(char::to_lowercase);
        let places = self.positions.get(last.last()?)?;
        let mut found = places.iter().filter_map(|at| (at + 1).checked_sub(long)).filter(|at| {
            let (these, next) = (&self.said[*at..at + long], &self.said[at + long]);
            let mut letters = small(next);
            these.iter().zip(last).all(|(it, word)| !it.ends && small(it).eq(word.chars()))
                && next.long > 0
                && begins.chars().all(|c| letters.next() == Some(c))
        });
        let first = found.next()?;
        let next = &self.said[first + long];
        let (same, other): (Vec<_>, Vec<_>) = found.partition(|at| small(&self.said[at + long]).eq(small(next)));
        if other.len() > same.len() + 1 {
            return None;
        }
        let mut words = vec![];
        for it in self.said[first + long..].iter().take(4).take_while(|it| it.long > 0) {
            words.push(word(it));
            if it.ends {
                break;
            }
        }
        let words = words.join(" ");
        (!cannot_be_taken_back(&words) && !could_be_secret(&words)).then_some(words)
    }

    /// What begins like this, with how much it counts.
    fn beginning<'a>(&'a self, small: &'a str) -> impl Iterator<Item = (Cow<'a, str>, f32, &'a str)> {
        let words = self.words.range(small.to_string()..).map(|(key, (much, word))| (Cow::from(key), *much, &**word));
        let files = self.files.beginning(small).map(|word| (Cow::from(word.to_lowercase()), 1.0, word));
        words.take_while(move |it| it.0.starts_with(small)).chain(files).filter(|it| it.1 >= 1.0)
    }

    fn knows(&self, small: &str) -> bool {
        self.words.get(small).is_some_and(|it| it.0 >= 1.0)
            || self.files.beginning(small).any(|it| it.to_lowercase() == small)
    }

    /// What Tab does with this text, the caret at this byte.
    pub fn hint(&self, text: &str, at: usize) -> Option<Hint> {
        let before = text.get(..at).filter(|it| it.len() < LONG)?;
        if text[at..].chars().next().is_some_and(|c| c != '\n') || before.matches("```").count() % 2 == 1 {
            return None;
        }
        let line = &before[before.rfind('\n').map_or(0, |n| n + 1)..];
        if line.matches('`').count() % 2 == 1 {
            return self.rest(before, true);
        }
        self.whole(before)
            .or_else(|| {
                let (_, start) = before.rsplit_once(['.', '?', '!'])?;
                let mut hint = self.whole(start.strip_prefix(' ')?)?;
                hint.over = at..at;
                Some(hint)
            })
            .or_else(|| self.goes_on(before))
            .or_else(|| self.rest(before, false))
            .or_else(|| self.right(before).map(|it| it.0))
    }

    /// The right word for the one that a space has just ended, when it can hardly have meant anything else.
    pub fn mends(&self, text: &str, at: usize) -> Option<Hint> {
        let before = text.get(..at).filter(|it| it.len() < LONG)?.strip_suffix(char::is_whitespace)?;
        let line = &before[before.rfind('\n').map_or(0, |n| n + 1)..];
        // Where something stands in marks it is a name or code, and in front of the box's own words is a command.
        if before.matches('`').count() % 2 == 1 || line.starts_with(['/', '>', '$']) {
            return None;
        }
        let end = before.trim_end_matches([',', '.', ';', ':', '!', '?', ')']);
        // A space more, as if nothing stood behind it.
        let (hint, sure) = self.right(&text[..end.len() + 1])?;
        // "He lets it go" is right, too.
        (sure >= CLEAR && hint.word != "let's").then_some(hint)
    }

    /// The rest of the word that ends here.
    fn rest(&self, before: &str, code: bool) -> Option<Hint> {
        let last = before.rsplit(char::is_whitespace).next()?;
        let typed = last.trim_start_matches(['"', '\'', '(', '[', '{', '`', '*', '@']);
        let (small, from) = (typed.to_lowercase(), before.len() - typed.len());
        let typed_long = typed.chars().count();
        if typed_long == 0 || typed.starts_with('/') || typed_long == 1 && (code || from == 0) {
            return None;
        }
        let plain = !code && is_word(typed);
        // Of each word that begins so how likely it is, and how it is written.
        let mut all: Vec<(Cow<str>, f32, &str)> = vec![];
        if plain && self.in_ours(&before[..from]) {
            let range = LIST.beginning(&small);
            let likely = LIST.likely(&before[..from], range.clone());
            let mass: f32 = likely.iter().sum();
            if mass > 0.0 {
                // One letter can match thousands. Only keep those that can win on their own.
                let keep = |it: &(&u32, f32)| typed_long > 1 || it.1 >= SURE * mass;
                let likely = LIST.starts[range].iter().zip(likely).filter(keep);
                all.extend(likely.map(|(start, it)| (LIST.word(*start).into(), it / mass, LIST.word(*start))));
            }
        }
        if typed_long > 1 {
            let far = all.len();
            for (key, much, word) in self.beginning(&small) {
                // The list has thousands that begin so and the talk a few. One that only the talk has is what it is about.
                match all[..far].binary_search_by(|it| lower(&it.0).cmp(key.bytes())) {
                    Ok(n) => all[n].1 += much * 0.35,
                    Err(_) => all.push((key, much, word)),
                }
            }
        }
        let sum: f32 = all.iter().map(|it| it.1).sum();
        let best = all.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let word = best.2;
        // For one letter nobody goes to another key. A word that is whole is the likeliest when nothing is offered.
        if best.1 / sum < SURE
            || word.chars().count() < typed_long + 2
            || cannot_be_taken_back(word)
            || could_be_secret(word)
        {
            return None;
        }
        let rest: String = word.chars().skip(typed_long).collect();
        let ours = LIST.find(&word.to_lowercase()).is_some() && *word == word.to_lowercase();
        let loud = typed_long > 1 && typed.chars().all(|c| !c.is_lowercase());
        let (rest, word) = match (ours, loud) {
            (true, true) => (rest.to_uppercase(), format!("{typed}{}", rest.to_uppercase())),
            (true, false) => (rest.clone(), format!("{typed}{rest}")),
            // A name is written as it is written.
            _ => (rest, word.into()),
        };
        Some(Hint { over: from..before.len(), word, rest: Some(rest) })
    }

    /// The right word for the last one, when that is a slip, and how sure that is: as soon as it has ended, and before that
    /// only when no letter can be missing any more.
    fn right(&self, before: &str) -> Option<(Hint, f32)> {
        let end = before.strip_suffix([' ', '.', ',', ';', ':', '!', '?', ')', '"']).unwrap_or(before);
        let from = end
            .rfind(|c: char| !c.is_alphabetic() && c != '\'')
            .map_or(0, |n| n + end[n..].chars().next().map_or(1, char::len_utf8));
        let typed = &end[from..];
        let small = typed.to_lowercase();
        let long = typed.chars().count();
        // In the middle of a path or a name it is none of our words.
        let alone = end[..from].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '"'));
        if !alone || !(3..=24).contains(&long) || !small.is_ascii() || !is_word(typed) || self.is_real(&small) {
            return None;
        }
        let begins =
            before[..from].trim_end().chars().next_back().is_none_or(|c| matches!(c, '.' | '!' | '?' | ':' | '\n'));
        let capital = typed.starts_with(char::is_uppercase);
        if typed.chars().skip(1).any(char::is_uppercase) || capital && !begins || !self.in_ours(&before[..from]) {
            return None;
        }
        let ended = end.len() < before.len();
        // Of every word that is so near how likely it is, and whether it is one to offer.
        let mut all: Vec<(String, f32, bool)> = vec![];
        slips(&small, |word, slip| {
            let (list, near) = (LIST.find(word), self.words.get(word).map_or(0.0, |it| it.0));
            // Short words are near to many others: with another letter in it `serde` would be `serve`.
            let common = list.is_some_and(|n| LIST.often[n] >= if long < 5 { 125 } else { 60 });
            let (weight, fits) = match slip {
                Slip::Mark => (20.0, true),
                Slip::Swapped => (10.0, true),
                Slip::Twice => (5.0, long > 3 && common),
                Slip::Missing => (1.0, long > 3 && common && ended),
                Slip::Other => (1.0, long > 5 && common),
            };
            if list.is_none() && near < 2.0 {
                return;
            }
            let likely = list.map_or(0.0, |n| LIST.likely(&before[..from], n..n + 1)[0]);
            let (much, fits): (f32, _) = (weight * near.mul_add(1e-4, likely), fits || near >= 2.0);
            match all.iter_mut().find(|it| it.0 == word) {
                Some(it) => (it.1, it.2) = (it.1.max(much), it.2 || fits),
                None => all.push((word.into(), much, fits)),
            }
        });
        let whole: f32 = all.iter().map(|it| it.1).sum();
        all.retain(|it| it.2);
        let sum: f32 = all.iter().map(|it| it.1).sum();
        let (word, likely, _) = all.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        if likely / sum < 0.6 || cannot_be_taken_back(&word) || could_be_secret(&word) {
            return None;
        }
        let word = if capital { word[..1].to_uppercase() + &word[1..] } else { word };
        Some((Hint { over: from..end.len(), word, rest: None }, likely / whole))
    }

    fn is_real(&self, small: &str) -> bool {
        let of = small.strip_suffix("'s").or_else(|| small.strip_suffix('\''));
        let is = |it: &str| LIST.find(it).is_some() || LIST.rare(it);
        is(small) || self.knows(small) || of.is_some_and(|of| self.is_real(of)) || is_british(small, is)
    }
}

impl Hint {
    /// What Tab puts in the place of `over`. A word that is finished has a space behind it, so that one writes on.
    pub fn puts(&self, text: &str) -> String {
        let more = if text.get(self.over.end..).is_some_and(str::is_empty) { " " } else { "" };
        format!("{}{more}", self.word)
    }
}

/// The list writes as people do in America: "optimised" is right when "optimized" is.
fn is_british(small: &str, is: impl Fn(&str) -> bool) -> bool {
    const WAYS: &str = "ise ize isi izi isa iza our or lled led lling ling ller ler llor lor";
    const OTHERS: &str = "centred centring practise practised practises practising sceptic sceptical fulfil fulfils \
        fulfilment skilful wilful instalment instalments enrolment prioritise prioritised";
    let mut ways = WAYS.split(' ');
    let theirs = std::iter::from_fn(|| ways.next().zip(ways.next()));
    let mut theirs = theirs
        .filter_map(|(ours, theirs)| small.rsplit_once(ours).map(|(before, behind)| [before, theirs, behind].concat()));
    OTHERS.split(' ').any(|it| it == small) || theirs.any(|it| is(&it))
}

fn is_word(it: &str) -> bool {
    it.chars().all(|c| c.is_alphabetic() || c == '\'')
}

/// Without what stands around it.
fn bare(word: &str) -> &str {
    let around = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | '/' | '.' | '-');
    word.trim_matches(around).trim_end_matches(['.', '/', '-'])
}

/// The list knows one language. Who writes another one gets the words of the talk and no others. Nothing: too few to say.
fn speaks_ours(before: &str) -> Option<bool> {
    let words = before.rsplit(|c: char| !c.is_alphabetic() && c != '\'').filter(|it| it.len() > 2).take(12);
    let (all, ours) = words.fold((0, 0), |(all, ours), word| {
        let small = word.to_lowercase();
        (all + 1, ours + u32::from(LIST.find(&small).is_some() || LIST.rare(&small)))
    });
    (all >= 3).then_some(ours * 10 >= all * 6)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slip {
    /// An apostrophe was left out.
    Mark,
    /// Two letters stand the wrong way round.
    Swapped,
    /// One letter instead of two of it, or two instead of one.
    Twice,
    Missing,
    Other,
}

/// Every word that is one slip away. The first letter is right, or it changed places with the second. The last one is, too:
/// `test` for `tests` is another form and no slip.
fn slips(word: &str, mut say: impl FnMut(&str, Slip)) {
    let old = word.as_bytes();
    let mut new = String::with_capacity(word.len() + 1);
    let mut give = |parts: [&[u8]; 3], slip| {
        new.clear();
        parts.into_iter().flatten().for_each(|b| new.push(char::from(*b)));
        say(&new, slip);
    };
    for i in 1..old.len() {
        let twice = old[i] == old[i - 1];
        if twice || i + 1 < old.len() {
            give([&old[..i], &old[i + 1..], &[]], if twice { Slip::Twice } else { Slip::Other });
        }
        give([&old[..i - 1], &[old[i], old[i - 1]], &old[i + 1..]], Slip::Swapped);
        for c in b'a'..=b'z' {
            let twice = c == old[i - 1];
            give([&old[..i], &[c], &old[i..]], if twice { Slip::Twice } else { Slip::Missing });
            if i + 1 < old.len() && c != old[i] {
                give([&old[..i], &[c], &old[i + 1..]], Slip::Other);
            }
        }
        give([&old[..i], b"'", &old[i..]], Slip::Mark);
    }
}

fn lower(word: &str) -> impl Iterator<Item = u8> {
    word.bytes().map(|b| b.to_ascii_lowercase())
}

/// What `tools/words.py` made. It is read where it lies in the program: copies of it in the heap were 0.8 MB.
struct List {
    /// One in each line, in the order of their small letters.
    words: &'static str,
    /// Where each of them begins there.
    starts: Box<[u32]>,
    often: &'static [u8],
    /// Where the followers of each word begin; those of the beginning of a sentence come last.
    begins: &'static [u8],
    followers: &'static [u8],
    together: &'static [u8],
    rare: &'static [u8],
    all: f32,
}

static LIST: LazyLock<List> = LazyLock::new(|| {
    let mut left: &'static [u8] = include_bytes!("words.bin");
    let mut take = |n: usize| {
        let (it, more) = left.split_at(n);
        left = more;
        it
    };
    let number = |b: &[u8]| b.iter().rev().fold(0, |sum, b| sum << 8 | usize::from(*b));
    let [many, pairs, rare, long] = [0; 4].map(|_| number(take(4)));
    let words = str::from_utf8(take(long)).unwrap_or_default();
    let ends = words.match_indices('\n').map(|(n, _)| n as u32 + 1);
    let starts = std::iter::once(0).chain(ends).take(many).collect();
    let (often, begins) = (take(many + 1), take(4 * (many + 2)));
    let (followers, together, rare) = (take(2 * pairs), take(pairs), take(4 * rare));
    let all = often[..many].iter().map(|n| much(*n)).sum();
    List { words, starts, often, begins, followers, together, rare, all }
});

/// Eight steps for each doubling.
fn much(step: u8) -> f32 {
    static ALL: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|n| (n as f32 / 8.0).exp2()));
    ALL[usize::from(step)]
}

impl List {
    /// The one that begins here.
    fn word(&self, start: u32) -> &'static str {
        self.words[start as usize..].lines().next().unwrap_or_default()
    }

    fn find(&self, small: &str) -> Option<usize> {
        self.starts.binary_search_by(|it| lower(self.word(*it)).cmp(small.bytes())).ok()
    }

    fn beginning(&self, small: &str) -> Range<usize> {
        let from = self.starts.partition_point(|it| lower(self.word(*it)).lt(small.bytes()));
        let many = self.starts[from..].partition_point(|it| lower(self.word(*it)).take(small.len()).eq(small.bytes()));
        from..from + many
    }

    /// How likely each of these is behind what was written.
    fn likely(&self, before: &str, range: Range<usize>) -> Vec<f32> {
        let mut out: Vec<f32> = self.often[range.clone()].iter().map(|n| much(*n) / self.all).collect();
        let before = before.trim_end_matches([' ', '"', '(']);
        let last = before.rsplit(|c: char| !c.is_alphabetic() && c != '\'').next().unwrap_or("");
        let of = if before.is_empty() || before.ends_with(['.', '!', '?', '\n']) {
            Some(self.starts.len())
        } else {
            self.find(&last.to_lowercase())
        };
        let Some(of) = of else { return out };
        let count = much(self.often[of]);
        let [from, to] = [of, of + 1].map(|n| u32::from_le_bytes(self.begins.as_chunks().0[n]) as usize);
        let follower = |n: usize| usize::from(u16::from_le_bytes(self.followers.as_chunks().0[n]));
        // What the list says about this word, and for all it does not say how common each is anywhere.
        let said: f32 = self.together[from..to].iter().map(|n| much(*n)).sum();
        let rest = (1.0 - said / count).clamp(0.1, 1.0);
        out.iter_mut().for_each(|it| *it *= rest);
        for (n, together) in (from..to).zip(&self.together[from..to]) {
            if let Some(it) = follower(n).checked_sub(range.start).and_then(|n| out.get_mut(n)) {
                *it += much(*together) / count;
            }
        }
        out
    }

    /// It is a word, and too rare to be offered.
    fn rare(&self, small: &str) -> bool {
        let hash = small.bytes().fold(0x811c_9dc5_u32, |hash, b| (hash ^ u32::from(b)).wrapping_mul(0x0100_0193));
        self.rare.as_chunks().0.binary_search_by_key(&hash, |it| u32::from_le_bytes(*it)).is_ok()
    }
}

/// What an answer offers to do, as the person would say it: "Want me to run the tests?" is "Yes, run the tests".
fn offered(answer: &str) -> Option<String> {
    const ASKS: &str = "do you want me to |would you like me to |want me to |shall i |should i |if you want, i can |\
        if you'd like, i can |if you like, i can |let me know if you want me to |let me know if you'd like me to |\
        say the word and i'll |i can also ";
    // The last thing it says, and no code, list or table.
    let last = answer.trim_end().rsplit("\n\n").next()?.trim();
    if last.contains("```") || last.starts_with(['#', '|', '>']) {
        return None;
    }
    let mut from = 0;
    let mut said = None;
    let ends = last.char_indices().filter(|(at, c)| {
        matches!(c, '.' | '?' | '!' | '\n') && !last[at + 1..].starts_with(|c: char| !c.is_whitespace())
    });
    for end in ends.map(|(at, _)| at).chain([last.len()]) {
        let sentence = last[from..end].trim().trim_start_matches(['-', '*', ' ']).replace('\u{2019}', "'");
        from = (end + 1).min(last.len());
        if sentence.is_empty() {
            continue;
        }
        let small = sentence.to_lowercase();
        // The kit of sentences is English, and small letters are as long as big ones there.
        said = ASKS.split('|').find(|asks| small.starts_with(asks) && small.len() == sentence.len()).map(|asks| {
            sentence[asks.len()..].trim_start_matches("also ").trim_end_matches([',', ':', '?', '!']).to_string()
        });
    }
    let does = said?;
    let small = does.to_lowercase();
    // A choice between two is no yes, and what is long or has marks in it is read, not taken.
    let choice = [" or ", " if so", ", but "].iter().any(|it| small.contains(it));
    if choice || does.contains(['*', '[', '(', '\n']) || !(4..=90).contains(&does.chars().count()) {
        return None;
    }
    // "I" and "you" change places, and only these.
    let turned = does.split(' ').map(|word| match word {
        "you" => "I",
        "your" => "my",
        "yours" => "mine",
        "you're" => "I'm",
        "you've" => "I've",
        _ => word,
    });
    Some(format!("Yes, {}", turned.collect::<Vec<_>>().join(" ")))
}

impl Desk {
    /// What could be said next in a talk that rests, and after which answer: yes to what that offers, or what its program
    /// thinks. That comes a moment later and never instead of ours, or it would change while one reads it.
    pub fn next(&self, thing: ThingId) -> Option<(ItemId, String)> {
        self.next_with(thing).map(|(id, words, _)| (id, words))
    }

    /// The last says whether the agent's program guessed it.
    fn next_with(&self, thing: ThingId) -> Option<(ItemId, String, bool)> {
        if !self.helps(Help::Next) || self.is_nova(thing) {
            return None;
        }
        let rests = self.thing(thing).is_some_and(|it| !it.busy());
        let paper = self.paper(thing);
        if !rests || !paper.text.is_empty() || !paper.files.is_empty() {
            return None;
        }
        // Between the answer and now nobody said anything, and it was not stopped.
        let (mut newest, mut thinks) = (self.chat(thing)?.newest(), None);
        let (id, answer) = newest.find_map(|item| match &item.body {
            Body::Words { text, done: true } => Some(Some((item.id, text))),
            Body::Ended(end) if end.why == Why::Done => {
                thinks.get_or_insert(&end.offers);
                None
            }
            Body::Said(_) | Body::Ended(_) | Body::Ask(_) | Body::Words { .. } => Some(None),
            _ => None,
        })??;
        if let Some(yes) = offered(answer) {
            return Some((id, yes, false));
        }
        Some((id, thinks?.clone().filter(|_| !self.guesses_rest())?, true))
    }

    /// The guess that stands in the empty box as the first letter comes.
    pub(crate) fn guess_seen(&self, thing: ThingId) -> Option<String> {
        self.next_with(thing).filter(|it| it.2).map(|it| it.1)
    }

    /// A message goes. So many guesses passed over in a row, and the next ones rest until the day is over.
    pub(crate) fn guess_was(&mut self, guess: Option<String>, says: &str) {
        if self.taste.guess_rests.from != 0 && !self.guesses_rest() {
            self.taste.guess_rests = Rests::default();
            self.stale = true;
            self.tells_guesses();
        }
        let Some(guess) = guess else { return };
        // Who took it may have written on.
        let taken = plain(says).starts_with(&plain(&guess));
        self.stale = true;
        if self.taste.guess_rests.went(taken, self.now, self.ahead) {
            self.tells_guesses();
        }
    }

    /// A word stands behind the caret of this box, or was taken there.
    pub fn word_was(&mut self, thing: ThingId, taken: bool) {
        if let Some(slip) = self.slips.get_mut(&thing.0) {
            slip.word = Some(taken || slip.word == Some(true));
        }
    }

    /// Whether one stood there since the box was empty.
    pub fn word_seen(&self, thing: ThingId) -> bool {
        self.slips.get(&thing.0).is_some_and(|it| it.word.is_some())
    }

    /// Whether the box offers words now.
    pub fn offers_words(&self) -> bool {
        self.helps(Help::Words) && self.now >= self.taste.word_rests.from
    }

    /// A message goes, and in it words were offered. As with the guesses.
    pub(crate) fn words_were(&mut self, taken: bool) {
        self.stale = true;
        if self.taste.word_rests.went(taken, self.now, self.ahead) {
            self.helps_anew();
        }
    }

    /// Whether a program is asked to guess. It does that on the person's plan, so nobody asks for what is not shown.
    pub(crate) fn wants_guesses(&self) -> bool {
        self.helps(Help::Next) && !self.guesses_rest()
    }

    fn tells_guesses(&mut self) {
        let wants = self.wants_guesses();
        (0..self.hosts.len()).for_each(|h| self.tell(h, Up::Offers(wants)));
    }

    fn guesses_rest(&self) -> bool {
        self.now < self.taste.guess_rests.from
    }

    /// The person sends what stands in the box now.
    pub(crate) fn learns_from(&mut self, thing: ThingId) {
        let Some(slip) = self.slips.get(&thing.0).filter(|_| self.learns() && !self.is_guest(thing)) else {
            return;
        };
        if slip.text.is_empty() || slip.text != slip.hand || self.is_asked_for_a_secret(thing) {
            return;
        }
        let text = slip.text.trim().to_owned();
        let on = self.host_of(thing.0).and_then(|h| self.hosts[h].id);
        let project = self.thing(thing).map(|it| it.workspace);
        self.teaches(Lesson::Said { text, project, on, at: self.now() });
    }

    /// The last thing it says, or a question of it that is open. No list knows a password of plain words.
    fn is_asked_for_a_secret(&self, thing: ThingId) -> bool {
        let last = self.chat(thing).into_iter().flat_map(crate::chat::Chat::newest);
        let mut last = last.take_while(|it| !matches!(&it.body, Body::Said(said) if said.by == Who::Me));
        self.questions(thing).iter().any(|it| asks_for_a_secret(it.text))
            || last.any(|it| matches!(&it.body, Body::Words { text, .. } if asks_for_a_secret(text)))
    }

    /// What was said to this computer goes with it.
    pub(crate) fn forgets_habits_of(&mut self, host: HostId) {
        if !self.habits_mut().is_empty() {
            self.teaches(Lesson::Left(host));
        }
    }

    /// Everything that was learned from the person goes, also from the disk.
    pub fn forget_habits(&mut self) {
        self.teaches(Lesson::Forgets);
        self.show(Show::Control);
    }

    pub fn has_habits(&self) -> bool {
        self.habits.get().is_some_and(|it| !it.is_empty())
    }

    fn teaches(&mut self, it: Lesson) {
        self.habits_mut().takes(&it);
        let bytes = serde_json::to_vec(self.habits_mut()).unwrap_or_default();
        let now = matches!(it, Lesson::Forgets | Lesson::Left(_));
        self.lessons.push(it);
        self.outs.push(crate::Out::Keep { name: PIECE.into(), bytes: Some(bytes), now });
    }

    /// A thread reads them, and until it has nothing of them is offered.
    pub(crate) fn reads_habits(&mut self, bytes: Option<Vec<u8>>) {
        let Some(bytes) = bytes else {
            _ = self.habits.set(Habits::default());
            return;
        };
        let to = self.habits.clone();
        std::thread::spawn(move || _ = to.set(serde_json::from_slice(&bytes).unwrap_or_default()));
    }

    pub(crate) fn habits_mut(&mut self) -> &mut Habits {
        self.habits.wait();
        let all = Arc::make_mut(&mut self.habits);
        all.get_or_init(Habits::default);
        all.get_mut().expect("it was just made")
    }

    /// Whether the box helps in this way.
    pub fn helps(&self, help: Help) -> bool {
        !self.taste.no_help.contains(&help)
    }

    /// Whether the sign in the dock or the task bar says how many wait.
    pub fn counts_at_icon(&self) -> bool {
        !self.taste.no_number
    }

    pub fn number_or_not(&mut self) {
        self.taste.no_number = !self.taste.no_number;
    }

    pub fn help_or_not(&mut self, help: Help) {
        if !self.taste.no_help.remove(&help) {
            self.taste.no_help.insert(help);
        }
        if help == Help::Next {
            self.tells_guesses();
        }
        self.helps_anew();
    }

    /// Whether words also come from what the person wrote before.
    pub fn learns(&self) -> bool {
        !self.taste.no_learning
    }

    pub fn learn_or_not(&mut self) {
        self.taste.no_learning = !self.taste.no_learning;
        self.helps_anew();
    }

    fn helps_anew(&mut self) {
        self.stale = true;
        self.show(Show::Control);
        let boxes: HashSet<_> = self.tabs().iter().filter_map(|tab| tab.main.thing()).collect();
        boxes.into_iter().for_each(|thing| self.show(Show::Box(thing)));
    }
}
