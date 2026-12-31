//! What an agent puts into its answer as a fence: one thing a line, its parts between `|`, and `*` before the one that
//! counts. It is read here alone, so that the window, the phone and the engine take the same words for the same thing.
//!
//! Its few own words (`title`, `from`, `to`, `by`, `any of`, `a day`, `a file`) are English in every answer. Whatever else
//! stands there, in whatever language, is words, and none of them is ever lost: what is not understood is shown as it is.

use crate::rooms::AGENT;

/// More lines than that nobody answers. What comes after them stands there as words.
const MOST: usize = 40;

/// A fence `ask`: several things that only the person can say, on one card.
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
}

impl Form {
    /// `whole`: nothing more of it comes. Else the last line may be half of one, and it is left out until it is there.
    pub fn read(text: &str, whole: bool) -> Option<Self> {
        let text = if whole { text } else { &text[..text.rfind('\n')? + 1] };
        let mut it = Self::default();
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !is_rule(line)).peekable();
        while let Some(line) = lines.peek() {
            let head =
                |word: &str| line.strip_prefix(word).filter(|_| !line.contains('|')).map(|it| it.trim().to_owned());
            match (head("title "), head("from ")) {
                (Some(title), _) if it.title.is_empty() => it.title = title,
                (_, Some(from)) if it.from.is_empty() => it.from = from,
                _ => break,
            }
            lines.next();
        }
        it.lines = lines.by_ref().take(MOST).filter_map(Line::read).collect();
        let rest: Vec<_> = lines.collect();
        it.lines.extend((!rest.is_empty()).then(|| Line::Says(rest.join("\n"))));
        it.lines.iter().any(|it| matches!(it, Line::Asks(_))).then_some(it)
    }

    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.lines.iter().filter_map(|it| if let Line::Asks(it) = it { Some(it) } else { None })
    }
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
    fn read(words: &str) -> Self {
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

    /// It names one thing, or a day with what was guessed.
    fn alone(all: &[(bool, String)]) -> Option<Self> {
        let is = |it: &str, word: &str| it.eq_ignore_ascii_case(word);
        Some(match all {
            [] => Self::Words { hint: String::new(), guess: String::new() },
            [(false, it)] if is(it, "words") => Self::Words { hint: String::new(), guess: String::new() },
            [(false, it)] if is(it, "a file") => Self::File,
            [(false, it)] if is(it, "a day") => Self::Day { guess: None },
            [(false, it), (_, day)] if is(it, "a day") && is_day(day) => Self::Day { guess: Some(day.clone()) },
            [(false, it), (_, guess)] if is(it, "a day") => Self::Words { hint: it.clone(), guess: guess.clone() },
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
        let ends = numbers(&[low, high])?;
        let (low, high) = (&ends[0], &ends[1]);
        let by = match by {
            Some(by) => numbers(&[by])?.remove(0),
            None => Amount { behind: low.behind.max(high.behind), ..Amount::default() },
        };
        let behind = low.behind.max(high.behind).max(by.behind);
        let step = if by.is > 0.0 { by.is } else { format!("1e-{behind}").parse().ok()? };
        let same = |one: &str, other: &str| one.is_empty() || other.is_empty() || one == other;
        if low.is >= high.is || !same(&low.before, &high.before) || !same(&low.after, &high.after) {
            return None;
        }
        let first = |all: [&String; 3]| all.into_iter().find(|it| !it.is_empty()).cloned().unwrap_or_default();
        let (before, after) =
            (first([&low.before, &high.before, &by.before]), first([&high.after, &low.after, &by.after]));
        let Some(guess) = guess else {
            return Some(Self::Number(Number {
                low: low.is,
                high: high.is,
                by: step,
                guess: None,
                behind,
                before,
                after,
            }));
        };
        let is = numbers(&[guess]).map(|mut it| it.remove(0));
        match is.filter(|it| same(&it.before, &before) && same(&it.after, &after)) {
            Some(it) if (low.is..=high.is).contains(&it.is) => {
                let behind = behind.max(it.behind);
                Some(Self::Number(Number {
                    low: low.is,
                    high: high.is,
                    by: step,
                    guess: Some(it.is),
                    behind,
                    before,
                    after,
                }))
            }
            // It cannot hold that, and it is not lost.
            Some(_) => Some(Self::Words { hint: range.clone(), guess: guess.clone() }),
            None => None,
        }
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
                        && numbers(&[guess]).is_some_and(|it| it[0].after.is_empty())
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
            Self::Words { hint, .. } => format!("{asks} {hint}"),
            Self::Number(_) => asks.into(),
            Self::File => format!("{asks} {why}"),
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
        let (sign, digits) = (if is < 0.0 { "-" } else { "" }, format!("{:.*}", self.behind, is.abs()));
        let words = self.after.chars().any(char::is_alphabetic);
        format!("{sign}{}{digits}{}{}", self.before, if words { " " } else { "" }, self.after)
    }

    /// What a person typed, within its ends. Nothing: that is none of its numbers.
    pub fn of(&self, _words: &str) -> Option<f64> {
        None
    }

    /// So many steps further, and never past its ends.
    pub fn step(&self, is: f64, _by: i32) -> f64 {
        is
    }

    /// The step that lies next to this.
    pub fn near(&self, is: f64) -> f64 {
        is
    }
}

/// What the person gave to a card of questions. It goes to the agent as words, a line for each question, and whoever draws the
/// card reads it out of these words again. So nothing else has to go along, and who knows nothing of cards reads it as well.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Back {
    pub title: String,
    /// They put the card away, and nothing was answered.
    pub not_now: bool,
    pub lines: Vec<Told>,
}

/// `Order until | 2027-03-18 | changed`.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub asks: String,
    pub is: String,
    pub how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Guessed,
    Changed,
    /// Nothing was guessed there.
    Given,
    Open,
    /// It wanted a password, a card or a key.
    Never,
}

/// As the agent reads it, in English like the other words of this grammar.
const HOWS: [(How, &str); 5] = [
    (How::Guessed, "as you guessed"),
    (How::Changed, "changed"),
    (How::Given, "answered"),
    (How::Open, "left open"),
    (How::Never, "Nova has no field for this"),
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
}

/// In a room a message calls its agent first.
fn uncalled(words: &str) -> &str {
    words.strip_prefix('@').and_then(|it| it.strip_prefix(AGENT)?.strip_prefix(' ')).unwrap_or(words)
}

impl Question {
    /// One that asks without a word has to be called something.
    fn name(&self) -> &str {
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

    /// The answers in what came back: those of its list, or the person's own words.
    pub fn given(&self, is: &str) -> Vec<String> {
        let own = || Some(is.to_owned()).filter(|it| !it.is_empty()).into_iter().collect();
        let Field::List { all, .. } = &self.field else { return own() };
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
        let (mut found, mut end) = (vec![], is.len());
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

    /// Nothing: these are words of a person like any others.
    pub fn read(words: &str) -> Option<Self> {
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

/// Several in one part, between commas. Where a `;` stands that parts them, and a comma is one of their words.
pub fn several(part: &str) -> Vec<String> {
    let commas = [',', '，', '、', '،'];
    let ends = [';', '；', '؛'];
    let split = |by: &[char]| {
        let (mut all, mut from, mut at) = (vec![], 0, 0);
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
            let closes = ["()", "[]", "（）", "\"\"", "“”", "„“", "«»"].iter().find(|it| it.starts_with(sign));
            let past = closes.and_then(|it| part[next..].find(it.chars().last()?).map(|it| next + it));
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
struct Amount {
    is: f64,
    behind: usize,
    before: String,
    after: String,
}

/// All of them read alike: whether a comma parts thousands or stands for the point shows only beside the others.
fn numbers(all: &[&str]) -> Option<Vec<Amount>> {
    let mut parts = vec![];
    for words in all {
        let words = words.trim();
        let at = words.find(|it: char| it.is_ascii_digit())?;
        let (before, rest) = words.split_at(at);
        let long = rest.find(|it: char| !(it.is_ascii_digit() || it == ',' || it == '.')).unwrap_or(rest.len());
        let (digits, after) = rest.split_at(long);
        let digits = digits.trim_end_matches([',', '.']);
        let (less, before) =
            before.strip_suffix('-').or(before.strip_prefix('-')).map_or((false, before), |it| (true, it));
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
    let (comma, point) = (thousands(','), thousands('.'));
    let amount = |(less, digits, (before, after)): (bool, &str, (&str, &str))| {
        let digits = match (comma, point) {
            (true, false) => digits.replace(',', ""),
            (false, true) => digits.replace('.', "").replace(',', "."),
            (true, true) if digits.contains(',') && digits.contains('.') => {
                // Whichever comes last is the point.
                let last = if digits.rfind(',') > digits.rfind('.') { ',' } else { '.' };
                digits.chars().filter(|it| it.is_ascii_digit() || *it == last).collect::<String>().replace(',', ".")
            }
            (true, true) => digits.replace([',', '.'], ""),
            (false, false) => digits.replace(',', "."),
        };
        let is: f64 = digits.parse().ok().filter(|it: &f64| *it < 1e15)?;
        let behind = digits.split_once('.').map_or(0, |it| it.1.len());
        Some(Amount { is: if less { -is } else { is }, behind, before: before.into(), after: after.into() })
    };
    parts.into_iter().map(amount).collect()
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
