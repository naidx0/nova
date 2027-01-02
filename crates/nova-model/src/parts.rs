//! What an agent puts into its answer as a fence: one thing a line, its parts between `|`, and `*` before the one that
//! counts. It is read here alone, so that the window, the phone and the engine take the same words for the same thing.
//!
//! Its few own words (`title`, `from`, `to`, `by`, `any of`, `a day`, `a file`) are English in every answer. Whatever else
//! stands there, in whatever language, is words, and none of them is ever lost: what is not understood is shown as it is.

use crate::rooms::AGENT;
use crate::sums::rounded;

/// More lines than that nobody answers. What comes after them stands there as words.
pub(crate) const MOST: usize = 40;

/// A number with more digits than that is none, and a step that small would be nothing.
const DIGITS: usize = 40;

/// The language of a fence with several things that only the person can say.
pub const ASKS: &str = "ask";

/// Such a fence. All of it stands on one card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    pub title: String,
    /// Where it says that this is from.
    pub from: String,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Asks(Question),
    /// A sentence between the questions.
    Says(String),
}

/// `Which boxes? | *Small (€18), *Family, Office | Nine of ten orders were for these`.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub asks: String,
    pub field: Field,
    pub why: String,
}

/// What stands between the two bars. The guess of the agent is in it, and nothing of it is sent before the person sends it.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    /// `hint`: what it said about them, when that was no field of another kind.
    Words {
        hint: String,
        guess: String,
    },
    /// One of these. `many`: as many as one likes.
    List {
        all: Vec<One>,
        many: bool,
    },
    /// `20 to 130, *120`.
    Number(Number),
    /// `a day, *2027-03-20`.
    Day {
        guess: Option<String>,
    },
    File,
    /// It wants a password, a card or a key. Nova has no field for that, whoever asks.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct One {
    pub name: String,
    /// What stood in brackets behind it.
    pub note: String,
    pub guess: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    pub low: f64,
    pub high: f64,
    pub by: f64,
    pub guess: Option<f64>,
    /// So many digits behind the point.
    pub behind: usize,
    /// Its unit: a sign before it, or words behind it.
    pub before: String,
    pub after: String,
    pub writes: Writes,
}

/// How its agent writes numbers: `1,240.5`, `1.240,5` or `1240.5`, and `12 %` or `12%`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Writes {
    /// What stands between thousands, when anything does.
    pub parts: Option<char>,
    pub point: char,
    /// There is room before the unit.
    pub apart: bool,
}

impl Default for Writes {
    fn default() -> Self {
        Self { parts: None, point: '.', apart: false }
    }
}

impl Writes {
    /// So many digits behind the point.
    pub fn number(&self, is: f64, behind: usize) -> String {
        let plain = format!("{:.behind$}", is.abs());
        let (whole, rest) = plain.split_once('.').unwrap_or((&plain, ""));
        let mut out = String::new();
        // What is nothing once it is rounded has no sign.
        out.extend((is < 0.0 && plain.contains(|it| ('1'..='9').contains(&it))).then_some('-'));
        for (n, digit) in whole.chars().enumerate() {
            out.extend(self.parts.filter(|_| n > 0 && (whole.len() - n) % 3 == 0));
            out.push(digit);
        }
        if !rest.is_empty() {
            out.push(self.point);
            out += rest;
        }
        out
    }
}

impl Form {
    /// `whole`: nothing more of it comes.
    pub fn read(text: &str, whole: bool) -> Option<Self> {
        let (title, from, lines) = opens(text, whole)?;
        let (first, rest) = lines.split_at(lines.len().min(MOST));
        let mut lines: Vec<_> = first.iter().filter_map(|it| Line::read(it)).collect();
        lines.extend((!rest.is_empty()).then(|| Line::Says(rest.join("\n"))));
        lines.iter().any(|it| matches!(it, Line::Asks(_))).then_some(Self { title, from, lines })
    }

    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.lines.iter().filter_map(|it| if let Line::Asks(it) = it { Some(it) } else { None })
    }
}

/// Its title, where it is from, and its lines. Until all of it is there the last line may be half of one, and it is left out.
pub(crate) fn opens(text: &str, whole: bool) -> Option<(String, String, Vec<&str>)> {
    let text = if whole { text } else { &text[..text.rfind('\n')? + 1] };
    let (mut title, mut from) = (String::new(), String::new());
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !is_rule(line)).peekable();
    while let Some(line) = lines.peek() {
        let head = |word: &str| line.strip_prefix(word).filter(|_| !line.contains('|')).map(|it| it.trim().to_owned());
        match (head("title "), head("from ")) {
            (Some(it), _) if title.is_empty() => title = it,
            (_, Some(it)) if from.is_empty() => from = it,
            _ => break,
        }
        lines.next();
    }
    Some((title, from, lines.collect()))
}

/// Under the heads of a table, or between two halves of it.
fn is_rule(line: &str) -> bool {
    line.contains("--") && line.chars().all(|it| "|-: ".contains(it))
}

impl Line {
    fn read(line: &str) -> Option<Self> {
        let all = cells(["- ", "• "].iter().find_map(|it| line.strip_prefix(it)).unwrap_or(line));
        let (first, rest) = all.split_first()?;
        let asks = star(first).1;
        // A sentence has an end, and nobody waits for an answer to it.
        if rest.is_empty() && asks.ends_with(['.', ':', '!', '。', '：', '！']) {
            return Some(Self::Says(asks));
        }
        let field = rest.first().map(String::as_str).unwrap_or_default();
        let why = rest.iter().skip(1).filter(|it| !it.is_empty()).map(|it| star(it).1).collect::<Vec<_>>().join(" | ");
        if asks.is_empty() && field.is_empty() && why.is_empty() {
            return None;
        }
        let field = Field::read(field).unless_secret(&asks, &why);
        Some(Self::Asks(Question { asks, field, why }))
    }
}

impl Field {
    pub(crate) fn read(words: &str) -> Self {
        let any = strip_word(words, "any of ");
        let all: Vec<_> = several(any.unwrap_or(words)).iter().map(|it| star(it)).collect();
        if any.is_none()
            && let Some(it) = Self::alone(&all).or_else(|| Self::number(&all)).or_else(|| Self::other(&all))
        {
            return it;
        }
        let many = any.is_some() || all.iter().filter(|it| it.0).count() > 1;
        Self::List { all: all.into_iter().map(|(guess, words)| One::read(&words, guess)).collect(), many }
    }

    /// It names one thing, or a day or words with what was guessed.
    fn alone(all: &[(bool, String)]) -> Option<Self> {
        let is = |it: &str, word: &str| it.eq_ignore_ascii_case(word);
        Some(match all {
            [] => Self::Words { hint: String::new(), guess: String::new() },
            [(false, it)] if is(it, "words") => Self::Words { hint: String::new(), guess: String::new() },
            [(false, it), (true, guess)] if is(it, "words") => {
                Self::Words { hint: String::new(), guess: guess.clone() }
            }
            [(false, it)] if is(it, "a file") => Self::File,
            [(false, it)] if is(it, "a day") => Self::Day { guess: None },
            [(false, it), (_, day)] if is(it, "a day") && is_day(day) => Self::Day { guess: Some(day.clone()) },
            [(false, it), (_, guess)] if is(it, "a day") || is(it, "a file") => {
                Self::Words { hint: it.clone(), guess: guess.clone() }
            }
            _ => return None,
        })
    }

    fn number(all: &[(bool, String)]) -> Option<Self> {
        let (range, guess) = match all {
            [(false, range)] => (range, None),
            [(false, range), (_, guess)] => (range, Some(guess)),
            _ => return None,
        };
        let (low, rest) = range.split_once(" to ")?;
        let (high, by) = rest.split_once(" by ").map_or((rest, None), |(high, by)| (high, Some(by)));
        let all: Vec<_> = [Some(low), Some(high), by, guess.map(String::as_str)].into_iter().flatten().collect();
        let (mut all, writes) = numbers(&all)?;
        let is = guess.and_then(|_| all.pop());
        let by = by.and_then(|_| all.pop());
        let [low, high] = <[Amount; 2]>::try_from(all).ok()?;
        let by = by.unwrap_or(Amount { behind: low.behind.max(high.behind), ..Amount::default() });
        let behind = low.behind.max(high.behind).max(by.behind);
        let step = if by.is > 0.0 { by.is } else { format!("1e-{behind}").parse().ok()? };
        let same = |one: &str, other: &str| one.is_empty() || other.is_empty() || one == other;
        if low.is >= high.is || !same(&low.before, &high.before) || !same(&low.after, &high.after) {
            return None;
        }
        let first = |all: [&String; 3]| all.into_iter().find(|it| !it.is_empty()).cloned().unwrap_or_default();
        let (before, after) =
            (first([&low.before, &high.before, &by.before]), first([&high.after, &low.after, &by.after]));
        let mut number = Number { low: low.is, high: high.is, by: step, guess: None, behind, before, after, writes };
        let Some((guess, is)) = guess.zip(is) else { return Some(Self::Number(number)) };
        if !same(&is.before, &number.before) || !same(&is.after, &number.after) {
            return None;
        }
        if !(low.is..=high.is).contains(&is.is) {
            // It cannot hold that, and it is not lost.
            return Some(Self::Words { hint: range.clone(), guess: guess.clone() });
        }
        (number.guess, number.behind) = (Some(is.is), behind.max(is.behind));
        Some(Self::Number(number))
    }

    /// One thing alone, or in another language what is a day or a number here, with what was guessed.
    fn other(all: &[(bool, String)]) -> Option<Self> {
        let counts = |it: &str| it.split(|c: char| !c.is_ascii_digit()).filter(|it| !it.is_empty()).count();
        let (hint, guess) = match all {
            [(false, hint)] => (hint.clone(), String::new()),
            [(true, guess)] => (String::new(), guess.clone()),
            [(false, hint), (true, guess)]
                if is_day(guess) && counts(hint) == 0 && hint.split_whitespace().count() < 4
                    || counts(hint) > 1
                        && numbers(&[guess]).is_some_and(|it| it.0[0].after.is_empty())
                        && counts(guess) == 1 =>
            {
                (hint.clone(), guess.clone())
            }
            _ => return None,
        };
        Some(Self::Words { hint, guess })
    }

    /// The same, unless one would write a secret into it.
    fn unless_secret(self, asks: &str, why: &str) -> Self {
        let wants = match &self {
            Self::Words { hint, .. } => format!("{asks} {hint} | {why}"),
            // Only one with so many digits has room for a PIN.
            Self::Number(it) if it.high < 1e3 => asks.into(),
            Self::Number(_) | Self::File => format!("{asks} {why}"),
            _ => return self,
        };
        if is_secret(&wants) { Self::Never } else { self }
    }

    /// What the agent guessed, as it would be sent.
    pub fn guess(&self) -> Vec<String> {
        match self {
            Self::Words { guess, .. } => Some(guess.clone()).filter(|it| !it.is_empty()).into_iter().collect(),
            Self::List { all, .. } => all.iter().filter(|it| it.guess).map(|it| it.name.clone()).collect(),
            Self::Number(it) => it.guess.map(|n| it.says(n)).into_iter().collect(),
            Self::Day { guess } => guess.clone().into_iter().collect(),
            Self::File | Self::Never => vec![],
        }
    }
}

impl One {
    /// `Small (€18)`.
    fn read(words: &str, guess: bool) -> Self {
        let note = [('(', ')'), ('（', '）')].into_iter().find_map(|(opens, closes)| {
            let (name, note) = words.strip_suffix(closes)?.split_once(opens)?;
            (!name.trim().is_empty()).then(|| (name.trim(), note.trim()))
        });
        let (name, note) = note.unwrap_or((words, ""));
        Self { name: name.into(), note: note.into(), guess }
    }
}

impl Number {
    /// With its unit, and no more digits than it needs.
    pub fn says(&self, is: f64) -> String {
        let digits = self.writes.number(is, self.behind);
        let (sign, digits) = digits.strip_prefix('-').map_or(("", &*digits), |it| ("-", it));
        let apart = !self.after.is_empty() && self.writes.apart || self.after.contains(char::is_alphabetic);
        format!("{sign}{}{digits}{}{}", self.before, if apart { " " } else { "" }, self.after)
    }

    /// What a person typed, within its ends and with no more digits than it shows. Nothing: that is none of its numbers.
    pub fn of(&self, words: &str) -> Option<f64> {
        Some(rounded(self.typed(words)?, self.behind as i32).clamp(self.low, self.high))
    }

    /// The same as it stands there, also beyond its ends.
    pub fn typed(&self, words: &str) -> Option<f64> {
        let it = numbers(&[words])?.0.remove(0);
        let same = |one: &str, other: &str| one.is_empty() || one == other;
        if !same(&it.before, &self.before) || !same(&it.after, &self.after) {
            return None;
        }
        let Some((little, sign)) = little(&joined(words).0) else { return Some(it.is) };
        let little = if it.is < 0.0 { -little } else { little };
        // It knows its own point, and how many digits it shows.
        let is_point = match self.writes.parts {
            // No thousands have four digits before them.
            _ if little.abs() >= 1e3 => true,
            Some(parts) if parts == sign => false,
            _ => self.behind > 2 || self.behind > 0 && self.writes.point == sign,
        };
        let fits = |it: f64| (self.low..=self.high).contains(&it);
        // Where more than a thousand is too much it is a little more than one, and never the other way round.
        Some(if is_point || !fits(it.is) && fits(little) { little } else { it.is })
    }

    /// So many steps further, and never past its ends. From between two steps it goes to the next one.
    pub fn step(&self, is: f64, by: i32) -> f64 {
        let at = (is - self.low) / self.by;
        let on = (at - at.round()).abs() < 1e-6;
        let from = match by > 0 {
            _ if on => at.round(),
            true => at.floor(),
            false => at.ceil(),
        };
        (self.low + (from + f64::from(by)) * self.by).clamp(self.low, self.high)
    }

    /// The step that lies next to this.
    pub fn near(&self, is: f64) -> f64 {
        if is >= self.high {
            return self.high;
        }
        (self.low + ((is - self.low) / self.by).round() * self.by).clamp(self.low, self.high)
    }
}

/// What the person gave to a card of questions. It goes to the agent as words, a line for each question, and whoever draws the
/// card reads it out of these words again. So nothing else has to go along, and who knows nothing of cards reads it as well.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct Back {
    pub title: String,
    /// They put the card away, and nothing was answered.
    pub not_now: bool,
    pub lines: Vec<Told>,
}

/// `Order until | 2027-03-18 | changed`.
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Told {
    pub asks: String,
    pub is: String,
    pub how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum How {
    Guessed,
    Changed,
    /// Nothing was guessed there.
    Given,
    Open,
    /// It wanted a password, a card or a key.
    Never,
    /// Nobody gave it: it was reckoned from the others.
    Follows,
}

/// As the agent reads it, in English like the other words of this grammar.
const HOWS: [(How, &str); 6] = [
    (How::Guessed, "as you guessed"),
    (How::Changed, "changed"),
    (How::Given, "answered"),
    (How::Open, "left open"),
    (How::Never, "Nova has no field for this"),
    (How::Follows, "follows"),
];
const NOT_NOW: &str = "Not now. Go on with what you guessed, where you can.";
/// So a line begins that still belongs to the answer above it.
const GOES_ON: &str = "  ";

impl Form {
    /// `given`: the answers to each question in their order, and nothing where one is left open.
    pub fn back(&self, given: &[Vec<String>]) -> Back {
        let told = |(at, it): (usize, &Question)| it.told(given.get(at).map_or(&[], Vec::as_slice));
        Back { title: self.title.clone(), not_now: false, lines: self.questions().enumerate().map(told).collect() }
    }

    pub fn not_now(&self) -> Back {
        Back { title: self.title.clone(), not_now: true, lines: vec![] }
    }

    /// Whether that is the answer to this one.
    pub fn hears(&self, back: &Back) -> bool {
        let names = || self.questions().map(Question::name);
        uncalled(&self.title) == back.title
            && (back.not_now || names().map(uncalled).eq(back.lines.iter().map(|it| uncalled(&it.asks))))
    }

    /// Whether this one asks the same as an older one: it has its title, or its questions.
    pub fn is_anew(&self, older: &Form) -> bool {
        let names = |it: &Form| it.questions().map(|it| uncalled(it.name()).to_owned()).collect::<Vec<_>>();
        !self.title.is_empty() && uncalled(&self.title) == uncalled(&older.title) || names(self) == names(older)
    }
}

/// In a room a message calls its agent first.
pub(crate) fn uncalled(words: &str) -> &str {
    words.strip_prefix('@').and_then(|it| it.strip_prefix(AGENT)?.strip_prefix(' ')).unwrap_or(words)
}

impl Question {
    /// One that asks without a word has to be called something.
    pub fn name(&self) -> &str {
        if self.asks.is_empty() { "?" } else { &self.asks }
    }

    fn told(&self, given: &[String]) -> Told {
        let given: Vec<_> = given.iter().map(|it| it.trim()).filter(|it| !it.is_empty()).collect();
        let guess = self.field.guess();
        let how = match () {
            () if self.field == Field::Never => How::Never,
            () if given.is_empty() => How::Open,
            () if guess.is_empty() => How::Given,
            () if given == guess => How::Guessed,
            () => How::Changed,
        };
        let is = if how == How::Never { String::new() } else { given.join(self.between()).replace("\r\n", "\n") };
        Told { asks: self.name().into(), is, how }
    }

    /// What stands between two answers. Where one of them can have a comma it is none.
    fn between(&self) -> &'static str {
        match &self.field {
            Field::List { all, .. } if all.iter().any(|it| several(&it.name).len() > 1 || it.name.contains(';')) => {
                "; "
            }
            _ => ", ",
        }
    }

    /// As an agent asked it with a tool of its own. A secret has no field here either.
    pub fn of(asks: &str, all: Vec<One>, many: bool, why: &str) -> Self {
        let words = Field::Words { hint: String::new(), guess: String::new() };
        let field = if all.is_empty() { words.unless_secret(asks, why) } else { Field::List { all, many } };
        Self { asks: asks.into(), field, why: why.into() }
    }

    /// Beside what its list offers one can say something else, but not where any of it speaks of a secret.
    pub fn takes_words(&self) -> bool {
        let Field::List { all, .. } = &self.field else { return false };
        let choices = all.iter().flat_map(|it| [&*it.name, &*it.note]);
        ![&*self.asks, &*self.why].into_iter().chain(choices).any(is_secret)
    }

    /// The answers in what came back: those of its list, or the person's own words.
    pub fn given(&self, is: &str) -> Vec<String> {
        let own = || Some(is.to_owned()).filter(|it| !it.is_empty()).into_iter().collect();
        let Field::List { all, many } = &self.field else { return own() };
        let by = self.between();
        // The name that ends at each place, and where it began. One can have all of another one in it.
        let mut names: Vec<Option<(usize, &str)>> = vec![None; is.len() + 1];
        let mut starts = vec![0];
        let mut at = 0;
        while let Some(start) = starts.get(at).copied() {
            at += 1;
            for name in all.iter().map(|it| &*it.name).filter(|it| !it.is_empty() && is[start..].starts_with(*it)) {
                let end = start + name.len();
                let (rest, first) = (&is[end..], names[end].is_none());
                if first && (rest.is_empty() || rest.starts_with(by)) {
                    names[end] = Some((start, name));
                    starts.extend(rest.strip_prefix(by).map(|_| end + by.len()));
                }
            }
        }
        // Where one ticks several, what a person typed stands behind the ticks.
        let words = starts.into_iter().max().filter(|it| *many && *it > 0 && names[is.len()].is_none());
        let mut found: Vec<_> = words.map(|it| is[it..].to_owned()).into_iter().collect();
        let mut end = words.map_or(is.len(), |it| it - by.len());
        while let Some((start, name)) = names[end] {
            found.push(name.to_owned());
            let Some(before) = start.checked_sub(by.len()) else { break };
            end = before;
        }
        found.reverse();
        if found.is_empty() { own() } else { found }
    }
}

impl Back {
    pub fn says(&self) -> String {
        let safe = |it: &str| it.replace('|', r"\|").replace('\n', &format!("\n{GOES_ON}"));
        let mut all: Vec<_> = Some(self.title.clone()).filter(|it| !it.is_empty()).into_iter().collect();
        all.extend(self.not_now.then(|| NOT_NOW.to_owned()));
        all.extend(self.lines.iter().map(|it| {
            let is = if it.is.is_empty() { String::new() } else { safe(&it.is) + " " };
            let how = HOWS.iter().find(|how| how.0 == it.how).map_or("", |it| it.1);
            format!("{} | {is}| {how}", safe(&it.asks))
        }));
        all.join("\n")
    }

    /// What was taken of a choice goes with the numbers that were changed, before all of them.
    pub fn takes(&mut self, of: &str, name: &str) {
        let asks = if of.is_empty() { "I take" } else { of };
        let at = self.taken().count();
        self.lines.insert(at, Told { asks: asks.into(), is: name.into(), how: How::Given });
    }

    /// What was asked, and what was taken.
    pub fn taken(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines.iter().take_while(|it| it.how == How::Given).map(|it| (&*it.asks, &*it.is))
    }

    /// Nothing: these are words of a person like any others.
    pub fn read(words: &str) -> Option<Self> {
        // Every message is asked, a whole page that somebody pasted too, and its end tells enough of nearly all of them.
        if !HOWS.iter().map(|it| it.1).chain([NOT_NOW]).any(|it| words.trim_end().ends_with(it)) {
            return None;
        }
        let mut lines: Vec<String> = vec![];
        for line in uncalled(words.trim()).lines() {
            match (line.strip_prefix(GOES_ON), lines.last_mut()) {
                (Some(more), Some(last)) => last.extend(["\n", more]),
                _ => lines.push(line.into()),
            }
        }
        let mut it = Self::default();
        if lines.first().is_some_and(|it| it != NOT_NOW && cells(it).len() == 1) {
            it.title = lines.remove(0);
        }
        if lines == [NOT_NOW] {
            it.not_now = true;
            return Some(it);
        }
        it.lines = lines.iter().map(|it| Told::read(it)).collect::<Option<Vec<_>>>()?;
        (!it.lines.is_empty()).then_some(it)
    }
}

impl Told {
    fn read(line: &str) -> Option<Self> {
        let [asks, is, how] = <[String; 3]>::try_from(cells(line)).ok()?;
        let how = HOWS.iter().find(|it| it.1 == how)?.0;
        let open = matches!(how, How::Open | How::Never);
        (!asks.is_empty() && is.is_empty() == open).then_some(Self { asks, is, how })
    }
}

/// The cards with questions in it.
pub fn forms(text: &str) -> impl Iterator<Item = Form> {
    fences(text).filter(|it| it.0 == ASKS).filter_map(|it| Form::read(it.1, true))
}

/// The sign that a line begins or ends a fence with, how many of it, and what stands behind them.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim();
    let sign = line.chars().next().filter(|it| matches!(it, '`' | '~'))?;
    let lang = line.trim_start_matches(sign);
    let many = line.len() - lang.len();
    // Three of them around a word in a sentence begin nothing.
    (many > 2 && !(sign == '`' && lang.contains(sign))).then_some((sign, many, lang.trim()))
}

/// The language of each fence, and what is in it. The last one may still come.
pub fn fences(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut lines = text.split_inclusive('\n').scan(0, |at, line| {
        *at += line.len();
        Some((*at, line))
    });
    std::iter::from_fn(move || {
        let (from, (sign, many, lang)) = lines.find_map(|(end, line)| Some((end, fence(line)?)))?;
        let ends = |line: &str| fence(line).is_some_and(|it| it.0 == sign && it.1 >= many && it.2.is_empty());
        let to = lines.find(|(_, line)| ends(line)).map_or(text.len(), |(end, line)| end - line.len());
        Some((lang, &text[from..to]))
    })
}

/// The parts of a line. `\|` is a bar within words, and a bar at both ends is that of a table.
pub fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line =
        line.strip_prefix('|').map_or(line, |it| it.strip_suffix('|').filter(|it| !it.ends_with('\\')).unwrap_or(it));
    let (mut all, mut signs) = (vec![String::new()], line.chars().peekable());
    while let Some(sign) = signs.next() {
        match sign {
            '\\' if signs.next_if_eq(&'|').is_some() => all.last_mut().expect("one").push('|'),
            '|' => all.push(String::new()),
            it => all.last_mut().expect("one").push(it),
        }
    }
    all.iter().map(|it| it.trim().to_owned()).collect()
}

/// `Each month: €400` in its two parts. Without the first one it says only what it is.
pub fn labelled(part: &str) -> (&str, &str) {
    part.split_once(": ").filter(|it| !it.0.contains('{')).map_or(("", part), |(name, is)| (name.trim(), is.trim()))
}

/// Several in one part, between commas. Where a `;` stands that parts them, and a comma is one of their words.
pub fn several(part: &str) -> Vec<String> {
    let commas = [',', '，', '、', '،'];
    let ends = [';', '；', '؛'];
    let split = |by: &[char]| {
        let (mut all, mut from, mut at, mut open) = (vec![], 0, 0, String::new());
        while let Some(sign) = part[at..].chars().next() {
            let next = at + sign.len_utf8();
            let digit = |it: Option<char>| it.is_some_and(|it| it.is_ascii_digit());
            if by.contains(&sign)
                && !(sign == ',' && digit(part[..at].chars().last()) && digit(part[next..].chars().next()))
            {
                all.push(&part[from..at]);
                from = next;
            }
            // What stands in brackets or quotes belongs together.
            let closes = match sign {
                '(' => Some(')'),
                '[' => Some(']'),
                '（' => Some('）'),
                '"' => Some('"'),
                '“' => Some('”'),
                '„' => Some('“'),
                '«' => Some('»'),
                _ => None,
            };
            // What nothing closes here nothing closes further on.
            let past = closes.filter(|it| !open.contains(*it)).and_then(|it| {
                let past = part[next..].find(it).map(|it| next + it);
                open.extend(past.is_none().then_some(it));
                past
            });
            at = past.unwrap_or(next);
            at += past.and_then(|it| part[it..].chars().next()).map_or(0, char::len_utf8);
        }
        all.push(&part[from..]);
        all.into_iter().map(|it| it.trim().to_owned()).collect::<Vec<_>>()
    };
    let by_ends = split(&ends);
    let all = if by_ends.len() > 1 { by_ends } else { split(&commas) };
    all.into_iter().filter(|it| !it.is_empty()).collect()
}

/// Whether this is the one that counts, and its words without the signs of Markdown. `**Total**` is a bold word and no star.
pub fn star(words: &str) -> (bool, String) {
    let words = words.trim();
    let starred = words.strip_prefix('*').filter(|it| !it.is_empty() && (!it.starts_with('*') || it.starts_with("**")));
    let Some(rest) = starred else { return (false, plain(words).trim().into()) };
    let mut rest = rest.trim_start().to_owned();
    // Whoever writes `*Total*` closes it. `5*` is a hotel.
    let closes = rest.char_indices().find(|(at, it)| {
        let (before, after) = (rest[..*at].chars().last(), &rest[at + it.len_utf8()..]);
        *it == '*'
            && !after.starts_with('*')
            && before.is_some_and(|it| it != '*' && !it.is_whitespace() && !it.is_ascii_digit())
    });
    if let Some((at, _)) = closes {
        rest.remove(at);
    }
    (true, plain(&rest).trim().into())
}

/// Without the signs around bold words and code.
fn plain(words: &str) -> String {
    let (mut said, mut at) = (String::new(), 0);
    while let Some(sign) = words[at..].chars().next() {
        let pair = ["**", "__", "`"].into_iter().find_map(|it| {
            let inside = words[at..].strip_prefix(it)?;
            let long = inside.find(it).filter(|long| *long > 0)?;
            Some((&inside[..long], 2 * it.len() + long))
        });
        match pair {
            Some((inside, long)) => (said, at) = (said + inside, at + long),
            None => {
                said.push(sign);
                at += sign.len_utf8();
            }
        }
    }
    said
}

fn strip_word<'a>(words: &'a str, word: &str) -> Option<&'a str> {
    words.get(..word.len()).filter(|it| it.eq_ignore_ascii_case(word)).map(|_| &words[word.len()..])
}

/// `2027-03-20`, one that there is.
pub fn is_day(words: &str) -> bool {
    let all: Vec<_> = words.split('-').collect();
    let [year, month, day] = all[..] else { return false };
    let digits = |it: &str, long: usize| it.len() == long && it.bytes().all(|it| it.is_ascii_digit());
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let number = |it: &str| it.parse::<u32>().unwrap_or_default();
    let year = number(year);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let long = match number(month) {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=long).contains(&number(day))
}

/// A number as one writes it, `€1,240.50` or `12 %`.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Amount {
    pub is: f64,
    behind: usize,
    pub before: String,
    pub after: String,
}

/// All of them read alike, and how they are written: whether a comma parts thousands or stands for the point shows only beside
/// the others.
pub(crate) fn numbers(all: &[&str]) -> Option<(Vec<Amount>, Writes)> {
    let (mut parts, mut apart) = (vec![], false);
    let joined: Vec<_> = all.iter().map(|it| joined(it)).collect();
    let gap = joined.iter().find_map(|it| it.1);
    for (words, _) in &joined {
        let words = words.trim();
        let at = words.find(|it: char| it.is_ascii_digit())?;
        let (before, rest) = words.split_at(at);
        let long = rest.find(|it: char| !(it.is_ascii_digit() || it == ',' || it == '.')).unwrap_or(rest.len());
        let (digits, after) = rest.split_at(long);
        let digits = digits.trim_end_matches([',', '.']);
        if digits.len() > DIGITS && digits.bytes().filter(u8::is_ascii_digit).count() > DIGITS {
            return None;
        }
        // All three stand for less than nothing. One that is left is no unit, and would read as that.
        let minus = ['-', '\u{2212}', '\u{2013}'];
        let before = before.trim();
        let (less, before) =
            before.strip_suffix(minus).or(before.strip_prefix(minus)).map_or((false, before), |it| (true, it));
        if before.contains(minus) {
            return None;
        }
        let unit = (before.trim(), after.trim());
        // A sign or a short name before it, and a few words without another number behind it.
        if unit.0.chars().count() > 3
            || unit.0.contains(char::is_lowercase)
            || unit.1.contains(|it: char| it.is_ascii_digit())
        {
            return None;
        }
        if unit.1.chars().count() > 20 {
            return None;
        }
        apart |= !unit.1.is_empty() && after.starts_with(char::is_whitespace);
        parts.push((less, digits, unit));
    }
    // Three digits behind each of them and something before it: thousands.
    let thousands = |sign: char| {
        parts.iter().all(|(_, digits, _)| {
            let mut all = digits.split(sign);
            let first = all.next().unwrap_or_default();
            let mut more = all.map(|it| it.split(['.', ',']).next().unwrap_or_default()).peekable();
            more.peek().is_none() || !first.starts_with('0') && more.all(|it| it.len() == 3)
        })
    };
    let (comma, dot) = (thousands(','), thousands('.'));
    let (mut parted, mut commas) = (false, false);
    let mut amount = |(less, digits, (before, after)): (bool, &str, (&str, &str))| {
        // Whichever comes last is the point, and one sign alone that could part thousands does that.
        let last = if digits.rfind(',') > digits.rfind('.') { ',' } else { '.' };
        let both = digits.contains(',') && digits.contains('.');
        let point = match (comma, dot) {
            (true, false) => Some('.'),
            (false, true) => Some(','),
            (true, true) => both.then_some(last),
            (false, false) if both => return None,
            (false, false) => Some(last),
        };
        let parts = |it: char| !it.is_ascii_digit() && Some(it) != point;
        parted |= digits.contains(parts);
        commas |= point.map_or(digits.contains('.'), |it| it == ',' && digits.contains(it));
        let digits: String = digits.chars().filter(|it| !parts(*it)).collect::<String>().replace(',', ".");
        let is: f64 = digits.parse().ok().filter(|it: &f64| *it < 1e15)?;
        let behind = digits.split_once('.').map_or(0, |it| it.1.len());
        Some(Amount { is: if less { -is } else { is }, behind, before: before.into(), after: after.into() })
    };
    let all = parts.into_iter().map(&mut amount).collect::<Option<Vec<_>>>()?;
    parted |= all.iter().any(|it| it.is.abs() >= 1e4);
    let (sign, point) = if commas { ('.', ',') } else { (',', '.') };
    Some((all, Writes { parts: gap.or(parted.then_some(sign)), point, apart }))
}

/// `1.125` and `1,125` are more than a thousand or a little more than one: what the little one is, and its sign. None: nobody
/// has to ask that.
fn little(words: &str) -> Option<(f64, char)> {
    let sign = |it: char| matches!(it, '.' | ',');
    let from = words.find(|it: char| it.is_ascii_digit())?;
    let digits = words[from..].split(|it: char| !it.is_ascii_digit() && !sign(it)).next()?.trim_end_matches(sign);
    let (whole, rest) = digits.split_once(sign)?;
    let asks = rest.len() == 3 && !rest.contains(sign);
    Some((format!("{whole}.{rest}").parse().ok().filter(|_| asks)?, digits.chars().find(|it| sign(*it))?))
}

/// `1 240` and `1'240` without what parts the thousands there, and what that is.
pub(crate) fn joined(words: &str) -> (String, Option<char>) {
    let gap = |it: char| matches!(it, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' | '\'' | '\u{2019}');
    if !words.contains(gap) {
        return (words.into(), None);
    }
    let all: Vec<char> = words.chars().collect();
    // More than three beside it are no thousand, however many there are.
    let digits = |it: &mut dyn Iterator<Item = &char>| it.take(4).take_while(|it| it.is_ascii_digit()).count();
    let mut sign = None;
    let mut parts = |at: usize| {
        if !gap(all[at]) {
            return false;
        }
        let before = digits(&mut all[..at].iter().rev());
        // `030 123` is somebody's number, and no number.
        let first = all[at - before] == '0' && (sign.is_none() || all[..at - before].last().copied() != sign);
        let is = (1..4).contains(&before) && !first && digits(&mut all[at + 1..].iter()) == 3;
        sign = sign.or(is.then_some(all[at]));
        is
    };
    let kept = (0..all.len()).filter(|at| !parts(*at)).map(|at| all[at]).collect();
    (kept, sign)
}

/// In the languages that people write most. A card that one prints and a key message are none of these.
const SECRETS: &[&str] = &[
    "password",
    "passphrase",
    "passcode",
    "passwort",
    "kennwort",
    "contraseña",
    "mot de passe",
    "wachtwoord",
    "lösenord",
    "adgangskode",
    "salasana",
    "parola d'ordine",
    "пароль",
    "şifre",
    "密码",
    "密碼",
    "パスワード",
    "비밀번호",
    "كلمة المرور",
    "credit card",
    "debit card",
    "card number",
    "kreditkarte",
    "kartennummer",
    "tarjeta de crédito",
    "número de tarjeta",
    "carte bancaire",
    "carte de crédit",
    "cartão de crédito",
    "carta di credito",
    "信用卡",
    "クレジットカード",
    "api key",
    "api-key",
    "apikey",
    "api token",
    "api-schlüssel",
    "secret key",
    "private key",
    "access key",
    "access token",
    "auth token",
    "ssh key",
    "privater schlüssel",
    "clave privada",
    "clé privée",
    "recovery phrase",
    "seed phrase",
];
/// Only as a word of their own.
const SHORT: [&str; 5] = ["PIN", "CVC", "CVV", "senha", "hasło"];

fn is_secret(words: &str) -> bool {
    let small = words.to_lowercase();
    SECRETS.iter().any(|it| small.contains(it))
        || words
            .split(|it: char| !it.is_alphanumeric())
            .any(|word| SHORT.contains(&word) || SHORT[3..].contains(&&*word.to_lowercase()))
}
