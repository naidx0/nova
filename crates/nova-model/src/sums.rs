//! Numbers of an answer that hang on each other. An agent says which of them a person may change (`10 to 60 by 2, *24`) and how
//! the others follow (`guests * a seat + €320`), and whoever draws them reckons that at once, without asking the agent.
//!
//! A rule is a small sum and never a program: numbers, `+ - * /`, brackets, `min`, `max`, `round`, and the names of other
//! numbers in the same answer. What is none, or could mean two things, stands there as it was written: a wrong number would
//! be believed.

use std::collections::HashMap;

use crate::parts::{Amount, Back, Field, How, MOST, Number, Told, Writes};
use crate::parts::{cells, fences, joined, labelled, numbers, opens, star, uncalled};

/// Nobody reads a sum that goes deeper into brackets, nor a longer one.
const DEEP: usize = 20;
const LONG: usize = 200;
/// Nor looks through more rows of a chart, or more columns beside each other.
const ROWS: usize = 60;
const COLUMNS: usize = 8;
/// Nor does a small line show more than so many numbers.
const MOST_BEFORE: usize = 400;
/// Nor calls one by its name that stands so far above, or so far behind in the same sentence.
const FAR: usize = 1_000;
/// Nor has one part more numbers in its sentences, or an answer more of them and more parts. What is beyond that is words.
const MANY: usize = 200;
const MOST_OF_ALL: usize = 2_000;
const PARTS: usize = 100;
/// So many words on each side say which number in a sentence is meant.
const BESIDE: usize = 4;
/// So many free numbers are tried out at both ends together.
const CORNERS: usize = 6;
/// Larger than that is no number of a person's.
const LARGE: f64 = 1e15;

/// What the lines of a fence are: a name and its number, or a name and one for each column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Numbers,
    Chart,
    /// What one takes of it can be told in numbers: of that only what stands in braces is here.
    Choice,
}

impl Kind {
    /// The fence in this language is one of these.
    pub fn of(lang: &str) -> Option<Self> {
        match () {
            () if lang.eq_ignore_ascii_case("numbers") => Some(Self::Numbers),
            () if lang.eq_ignore_ascii_case("chart") => Some(Self::Chart),
            () if ["choice", "choices"].iter().any(|it| lang.eq_ignore_ascii_case(it)) => Some(Self::Choice),
            () => None,
        }
    }
}

/// Quick, and never no when it could be: something in this answer can be changed by the person.
pub fn may_change(text: &str) -> bool {
    // Two ends, and behind them the number to begin with.
    let is_free =
        |it: &str| it.split_once(" to ").is_some_and(|it| it.1.contains([',', ';', '，', '、', '،', '；', '؛']));
    text.contains(" to ") && fences(text).any(|(lang, it)| Kind::of(lang).is_some() && it.lines().any(is_free))
}

/// One part of an answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub title: String,
    /// Where it says that this is from.
    pub from: String,
    /// What the columns of a chart are called, the names of its rows first. Empty: it does not say.
    pub heads: Vec<Head>,
    pub lines: Vec<Line>,
    /// Where each row of a chart lies when they go along a number or along the days. Empty: they lie beside each other.
    pub along: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// The one that counts.
    pub star: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Row(Row),
    /// A sentence with numbers in it.
    Says(Vec<Piece>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub star: bool,
    pub name: String,
    pub cells: Vec<Cell>,
    /// What else there is to say of it.
    pub note: String,
    /// How it was before.
    pub was: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Words(String),
    /// Its place among all numbers of the answer.
    Number(usize),
    /// There is none, or none yet.
    Gap,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Words(String),
    Number(usize),
}

/// All numbers of an answer, in the order in which they were written.
#[derive(Clone, Debug, Default)]
pub struct Sums {
    parts: Vec<Part>,
    all: Vec<Known>,
    /// Those that follow from others, each behind all that it hangs on.
    order: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Part {
    kind: Kind,
    text: String,
    whole: bool,
    sheet: Option<Sheet>,
    written: Written,
    /// So many numbers were there before it, and so many that follow from others.
    from: (usize, usize),
}

/// How an answer writes its numbers: which sign is the point, once that is sure, whether thousands are parted, and by what
/// if that is neither a comma nor a dot.
#[derive(Clone, Copy, Debug, Default)]
struct Written {
    point: Option<char>,
    parted: bool,
    gap: Option<char>,
}

#[derive(Clone, Debug)]
struct Known {
    name: String,
    /// So a rule calls it. None: nothing can.
    called: Option<Vec<char>>,
    star: bool,
    is: Is,
    unit: Unit,
    /// It is free, or hangs on one that is.
    moves: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Is {
    /// None, and what stands there.
    Words(String),
    /// It stays as it is, and so it was written.
    Given(f64, String),
    /// The person may change it.
    Free(Number),
    Follows(Rule, Shows),
}

/// How a result is written.
#[derive(Clone, Debug, Default, PartialEq)]
struct Shows {
    /// So many digits behind the point.
    behind: usize,
    /// Its agent said how many, with a `round`.
    said: Option<usize>,
    writes: Writes,
    /// `2.50` is 2.5, but of money both digits stand there.
    trims: bool,
}

/// What a number is counted in: a sign before it, or a sign or a word behind it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Unit {
    before: String,
    after: String,
    /// There is room before what stands behind it.
    apart: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Rule {
    Is(f64),
    /// Another number, times this: 4% is 0.04 in a sum.
    Of(usize, f64),
    Less(Box<Rule>),
    Two(char, Box<Rule>, Box<Rule>),
    Call(Call, Vec<Rule>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    Min,
    Max,
    /// To so many digits behind the point.
    Round(i32),
}

const CALLS: [(&str, Call); 3] = [("min", Call::Min), ("max", Call::Max), ("round", Call::Round(0))];
/// `1.2k`, and a million as some languages shorten it.
const LARGER: [(&str, f64); 14] = [
    ("k", 1e3),
    ("K", 1e3),
    ("M", 1e6),
    ("Mio", 1e6),
    ("Mio.", 1e6),
    ("mn", 1e6),
    ("million", 1e6),
    ("millions", 1e6),
    ("B", 1e9),
    ("bn", 1e9),
    ("Mrd", 1e9),
    ("Mrd.", 1e9),
    ("billion", 1e9),
    ("billions", 1e9),
];
/// Money that is written as a word. Three capitals are money too: `CHF`.
const MONEY: [&str; 12] = ["kr", "kr.", "zł", "Kč", "Ft", "lei", "лв", "руб.", "円", "元", "원", "Fr."];
/// Of these nobody writes hundredths.
const WHOLE: [&str; 5] = ["¥", "₩", "円", "원", "Ft"];
/// So one writes that there is nothing.
const NOTHING: [&str; 6] = ["", "-", "\u{2013}", "\u{2014}", "?", "n/a"];

fn is_money(sign: char) -> bool {
    matches!(sign, '$' | '¢'..='¥' | '฿' | '\u{20a0}'..='\u{20cf}')
}

impl Unit {
    /// Of several words behind a number the first one may be its unit.
    fn new(before: &str, after: &str, apart: bool) -> Self {
        let mut it = Self { before: before.into(), after: String::new(), apart };
        if !it.is_money() {
            it.after = after.split_whitespace().next().unwrap_or_default().into();
        }
        it
    }

    /// What stands alone behind the bar after a rule: `%`, `€`, `km`.
    fn alone(words: &str, point: char) -> Self {
        let first = words.starts_with(is_money) && point == '.';
        let (before, after) = if first { (words, "") } else { ("", words) };
        Self { apart: point == ',', ..Self::new(before, after, false) }
    }

    fn is_none(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }

    /// A part of a hundred.
    fn is_share(&self) -> bool {
        self.before.is_empty() && self.after == "%"
    }

    fn is_money(&self) -> bool {
        [&self.before, &self.after].into_iter().any(|it| {
            it.contains(is_money)
                || MONEY.contains(&&**it)
                || it.len() == 3 && it.bytes().all(|it| it.is_ascii_uppercase())
        })
    }

    /// `€5` and `5 €` count the same, and so do `1 day` and `2 days`.
    fn is_like(&self, other: &Self) -> bool {
        let [one, two] = [self, other].map(|it| format!("{}{}", it.before, it.after).to_lowercase());
        let words = !self.is_money() && !other.is_money() && one.len().min(two.len()) > 2;
        one == two || words && one.chars().take(3).eq(two.chars().take(3))
    }
}

impl Shows {
    fn says(&self, is: f64, unit: &Unit) -> String {
        if !is.is_finite() || is.abs() >= LARGE {
            return "?".into();
        }
        let mut behind = self.behind;
        let is = rounded(is, behind as i32);
        while self.trims && behind > 0 && rounded(is, behind as i32 - 1) == is {
            behind -= 1;
        }
        let writes = Writes { apart: unit.apart, ..self.writes };
        let (before, after) = (unit.before.clone(), unit.after.clone());
        Number { low: is, high: is, by: 1.0, guess: None, behind, before, after, writes }.says(is)
    }
}

impl Rule {
    /// What it hangs on.
    fn names(&self, all: &mut Vec<usize>) {
        match self {
            Self::Is(_) => (),
            Self::Of(id, _) => all.push(*id),
            Self::Less(it) => it.names(all),
            Self::Two(_, one, two) => [one, two].into_iter().for_each(|it| it.names(all)),
            Self::Call(_, them) => them.iter().for_each(|it| it.names(all)),
        }
    }

    fn is(&self, now: &[f64]) -> f64 {
        match self {
            Self::Is(it) => *it,
            Self::Of(id, times) => now[*id] * times,
            Self::Less(it) => -it.is(now),
            Self::Two(sign, one, two) => {
                let (one, two) = (one.is(now), two.is(now));
                match sign {
                    '+' => one + two,
                    '-' => one - two,
                    '*' => one * two,
                    _ => one / two,
                }
            }
            Self::Call(call, all) => {
                let mut all = all.iter().map(|it| it.is(now));
                let first = all.next().unwrap_or(f64::NAN);
                // What is no number makes the whole of it none.
                let of = |with: fn(f64, f64) -> f64| {
                    move |one: f64, two: f64| {
                        if one.is_nan() || two.is_nan() { f64::NAN } else { with(one, two) }
                    }
                };
                match call {
                    Call::Min => all.fold(first, of(f64::min)),
                    Call::Max => all.fold(first, of(f64::max)),
                    Call::Round(behind) => rounded(first, *behind),
                }
            }
        }
    }
}

/// As one learns it: a half goes up, also one that the machine holds a hair too small.
pub(crate) fn rounded(is: f64, behind: i32) -> f64 {
    let by = 10_f64.powi(behind);
    (is * by * (1.0 + 1e-12)).round() / by
}

fn is_whole(is: f64) -> bool {
    !is.is_finite() || (is - is.round()).abs() <= is.abs() * 1e-9
}

/// A number as it stands written: `€1,240`, `19.3k`, `12 %`, and `(50)` is less than nothing. `point`: which sign that is in
/// the rest of the answer.
fn amount(words: &str, point: char) -> Option<(f64, Unit)> {
    if words.len() > LONG {
        return None;
    }
    let words = words.replace(['\u{2212}', '\u{2013}'], "-");
    let less = words.strip_prefix('(').and_then(|it| it.strip_suffix(')'));
    let words = less.unwrap_or(&words).trim_start_matches(['~', '≈', '+', '±', '<', '>', ' ']);
    let (mut all, writes) = numbers(&[words, if point == ',' { "0,1" } else { "0.1" }])?;
    let Amount { is, before, after, .. } = all.swap_remove(0);
    let first = after.split_whitespace().next().unwrap_or_default();
    let larger = LARGER.iter().find(|it| it.0 == first).map(|it| it.1);
    let unit = Unit::new(&before, if larger.is_some() { &after[first.len()..] } else { &after }, writes.apart);
    let is = is * larger.unwrap_or(1.0) * if less.is_some() { -1.0 } else { 1.0 };
    // `Q1` is a name.
    (is.abs() < LARGE && (unit.before.is_empty() || unit.is_money())).then_some((is, unit))
}

/// What stands behind its number, when that begins with the sign of a sum, as in `€900 - post`.
fn goes_on(words: &str) -> Option<&str> {
    let behind = words.rsplit(|it: char| it.is_ascii_digit()).next().unwrap_or_default();
    let behind = behind.trim_start_matches(|it: char| it.is_whitespace() || it == '%' || is_money(it));
    behind.starts_with(['+', '-', '*', '/', '(', '×', '÷', '·', '\u{2212}', '\u{2013}']).then_some(behind)
}

/// It is a number for all that: `€5/month`, `€320 (with tax)`.
fn is_told(words: &str) -> bool {
    goes_on(words).is_none_or(|behind| {
        let close = !words[..words.len() - behind.len()].ends_with(char::is_whitespace);
        let over = behind.strip_prefix('/').is_some_and(|it| it.starts_with(char::is_alphabetic));
        behind.starts_with('(') || close && over
    })
}

/// `10 to 60 by 2, *24`. Without a number to begin with it is none, and one that begins beyond its ends reaches that far.
fn free(words: &str, point: char) -> Option<Number> {
    if words.len() > LONG {
        return None;
    }
    match Field::read(words) {
        Field::Number(it) => it.guess.is_some().then_some(it),
        Field::Words { hint, guess } if !hint.is_empty() => {
            let Field::Number(mut it) = Field::read(&hint) else { return None };
            let (is, unit) = amount(&guess, point)?;
            let like = unit.is_none() || unit.is_like(&Unit::new(&it.before, &it.after, false));
            (it.low, it.high, it.guess) = (it.low.min(is), it.high.max(is), Some(is));
            // It shows what is reckoned with.
            it.behind = (it.behind..6).find(|behind| rounded(is, *behind as i32) == is).unwrap_or(6);
            like.then_some(it)
        }
        _ => None,
    }
}

impl Written {
    /// With what these words show of it.
    fn and(self, words: &str) -> Self {
        let (words, gap) = joined(words);
        let mut it = Self { gap: self.gap.or(gap), parted: self.parted || gap.is_some(), ..self };
        for run in words.split(|it: char| !(it.is_ascii_digit() || it == '.' || it == ',')) {
            let run = run.trim_matches(['.', ',']);
            let Some(last) = run.rfind(['.', ',']) else { continue };
            let (before, sign, behind) = (&run[..last], run.as_bytes()[last] as char, run.len() - last - 1);
            // Of `1,240` and `1.240` nobody knows it, but the first one is more likely a thousand.
            let other = before.contains(['.', ',']) && !before.contains(sign);
            if behind != 3 || other {
                it.point = it.point.or(Some(sign));
            }
            it.parted |= before.contains(['.', ',']) || behind == 3 && sign == ',';
        }
        it
    }

    /// Who parts thousands by a blank writes a comma for the point.
    fn point(self) -> char {
        self.point.unwrap_or(if self.gap.is_some_and(char::is_whitespace) { ',' } else { '.' })
    }

    fn parts(self) -> char {
        self.gap.unwrap_or(if self.point() == ',' { '.' } else { ',' })
    }
}

/// With one blank between two words and in small letters, a sign for each sign, so that two ways to write a name are one.
fn small(words: &str) -> Vec<char> {
    let mut all: Vec<char> = vec![];
    for sign in words.trim().chars() {
        let mut lower = sign.to_lowercase();
        match (lower.next(), lower.next()) {
            _ if sign.is_whitespace() || sign == '_' => {
                if all.last() != Some(&' ') {
                    all.push(' ');
                }
            }
            (Some(it), None) => all.push(it),
            _ => all.push(sign),
        }
    }
    all
}

/// This name begins here, and its last word ends with it.
fn begins(text: &[char], name: &[char]) -> bool {
    let letter = |it: Option<&char>| it.is_some_and(|it| it.is_alphanumeric());
    !name.is_empty() && text.starts_with(name) && !(letter(name.last()) && letter(text.get(name.len())))
}

/// It stands somewhere in there, and not as a part of a word.
fn has(text: &[char], name: &[char]) -> bool {
    (0..text.len()).any(|at| begins(&text[at..], name) && !(at > 0 && text[at - 1].is_alphanumeric()))
}

/// A sentence in its pieces: words, and what stands in braces.
pub fn pieces(line: &str) -> Vec<(bool, &str)> {
    let (mut all, mut rest) = (vec![], line);
    while let Some((from, long)) = rest.find('{').and_then(|from| Some((from, rest[from..].find('}')?))) {
        all.extend([(false, &rest[..from]), (true, &rest[from + 1..from + long])]);
        rest = &rest[from + long + 1..];
    }
    all.push((false, rest));
    all
}

/// It has a bar, and not only within braces.
fn is_row(line: &str) -> bool {
    pieces(line).iter().any(|it| !it.0 && it.1.contains('|'))
}

/// A sentence with numbers in it: `With {Guests} guests it is {Together}.`
pub fn is_sentence(line: &str) -> bool {
    !is_row(line) && pieces(line).iter().any(|it| it.0)
}

/// The words beside a number, with a sign where it stands: `We are … people for`. Empty when there are none.
fn around(before: &str, after: &str) -> String {
    let before: Vec<_> = before.split_whitespace().collect();
    let before = &before[before.len().saturating_sub(BESIDE)..];
    let after: Vec<_> = after.split_whitespace().take(BESIDE).collect();
    if before.is_empty() && after.is_empty() {
        return String::new();
    }
    [before, &["\u{2026}"], &after].concat().join(" ")
}

/// A sign or a very short word, and nothing else: `%`, `€`, `kr`, `km`.
fn is_unit(words: &str) -> bool {
    (1..4).contains(&words.chars().count()) && !words.contains(|it: char| it.is_whitespace() || it.is_ascii_digit())
}

/// It has signs of a sum in it.
fn is_sum(words: &str) -> bool {
    words.contains(['*', '+', '/', '(', '×', '÷']) || words.contains(" - ") || words.contains(" \u{2212} ")
}

/// One thing in a rule.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Is(f64, Unit),
    Of(usize),
    Call(Call),
    Sign(char),
}

/// What a name in a rule stands for.
#[derive(Clone, Copy, Debug)]
enum Named {
    Of(usize),
    /// The number of the row of a chart that it stands in.
    Row,
}

/// The names that are known, and how long those are that begin with a letter, the longest first.
#[derive(Default)]
struct Names(HashMap<Vec<char>, Named>, HashMap<char, Vec<usize>>);

impl Names {
    /// Of two that are called the same the first one stays.
    fn add(&mut self, name: &[char], is: Named) {
        let Some(first) = name.first() else { return };
        self.0.entry(name.to_vec()).or_insert(is);
        let long = self.1.entry(*first).or_default();
        if let Err(at) = long.binary_search_by(|it| name.len().cmp(it)) {
            long.insert(at, name.len());
        }
    }

    /// The one that begins here, and how long it is.
    fn at(&self, text: &[char]) -> Option<(usize, Named)> {
        let long = self.1.get(text.first()?)?;
        long.iter().find_map(|long| {
            let name = text.get(..*long)?;
            self.0.get(name).filter(|_| begins(text, name)).map(|it| (*long, *it))
        })
    }
}

/// The things in a rule, one behind the other. None: there is something in it that is no number, no known name and no sign.
fn tokens(words: &str, names: &Names, point: char, row: Option<f64>) -> Option<Vec<Token>> {
    let text = small(words.trim_start_matches('='));
    let mut all = vec![];
    // For each bracket that is open: whether a comma between two digits belongs to a number there.
    let mut told = vec![true];
    let mut at = 0;
    if text.len() > LONG {
        return None;
    }
    while let Some(sign) = text.get(at).copied() {
        let rest = &text[at..];
        let name = names.at(rest);
        let call = call(rest).filter(|call| name.is_none_or(|it| it.0 < call.0));
        if let Some((long, call)) = call {
            all.extend([Token::Call(call), Token::Sign('(')]);
            told.push(are_told(&rest[long..]));
            at += long;
        } else if let Some((long, is)) = name {
            all.push(match is {
                Named::Of(id) => Token::Of(id),
                Named::Row => Token::Is(row?, Unit::default()),
            });
            at += long;
        } else if sign.is_ascii_digit() || sign == '.' || is_money(sign) {
            let long = long(rest, *told.last()?)?;
            let words: String = (sign == '.').then_some('0').into_iter().chain(rest[..long].iter().copied()).collect();
            let (is, unit) = amount(&words, point)?;
            all.push(Token::Is(is, unit));
            at += long;
        } else {
            all.extend(match sign {
                ' ' => None,
                '(' | '{' => {
                    told.push(*told.last()?);
                    Some(Token::Sign('('))
                }
                ')' | '}' => {
                    told.pop();
                    Some(Token::Sign(')'))
                }
                '*' | '×' | '·' => Some(Token::Sign('*')),
                '/' | '÷' => Some(Token::Sign('/')),
                '-' | '\u{2212}' | '\u{2013}' => Some(Token::Sign('-')),
                ',' | ';' => Some(Token::Sign(',')),
                '+' => Some(Token::Sign('+')),
                _ => return None,
            });
            at += 1;
        }
    }
    Some(all)
}

/// `min (`: which one it is, and how long that is with its bracket.
fn call(text: &[char]) -> Option<(usize, Call)> {
    CALLS.iter().find_map(|(name, call)| {
        let named = text.iter().copied().take(name.len()).eq(name.chars());
        let bracket = name.len() + usize::from(text.get(name.len()) == Some(&' '));
        (named && text.get(bracket) == Some(&'(')).then_some((bracket + 1, *call))
    })
}

/// In what stands behind the bracket of a call: whether the commas between its parts are told from one in a number, by the
/// blank behind them or because a `;` stands there. `min(1,200)` could be one number or two.
fn are_told(text: &[char]) -> bool {
    let mut deep = 0;
    for (n, sign) in text.iter().enumerate() {
        match sign {
            '(' => deep += 1,
            ')' if deep == 0 => break,
            ')' => deep -= 1,
            ';' if deep == 0 => return true,
            ',' if deep == 0 && text.get(n + 1) == Some(&' ') => return true,
            _ => (),
        }
    }
    false
}

/// How long the number is that begins here, with its sign of money or `%`. None: it is none, or nobody knows where it ends.
fn long(text: &[char], told: bool) -> Option<usize> {
    let digit = |at: usize| text.get(at).is_some_and(char::is_ascii_digit);
    let thousand = |at: usize| (1..4).all(|n| digit(at + n)) && !digit(at + 4);
    let mut at = text.iter().take_while(|it| is_money(**it)).count();
    at += usize::from(at > 0 && text.get(at) == Some(&' '));
    let from = at;
    loop {
        match text.get(at)? {
            it if it.is_ascii_digit() => (),
            '.' if digit(at + 1) => (),
            ',' if digit(at + 1) => told.then_some(())?,
            ' ' | '\'' if at > from && thousand(at) => (),
            _ => break,
        }
        at += 1;
        if at == text.len() {
            break;
        }
    }
    let unit = at + usize::from(text.get(at) == Some(&' '));
    if text.get(unit).is_some_and(|it| *it == '%' || is_money(*it)) {
        at = unit + 1;
    }
    // `2a` is no number, and what it means is not said.
    (at > from && !text.get(at).is_some_and(|it| it.is_alphanumeric())).then_some(at)
}

/// A sum as far as it is read, and what it counts.
#[derive(Clone, Debug)]
struct Made {
    rule: Rule,
    unit: Unit,
    /// It is this number and nothing else.
    just: Option<f64>,
    /// It is something times a part of a hundred, times 100, or over 100. Who writes `rate / 100` takes 4% for a 4, and who
    /// writes `a / b * 100` means that as one.
    share: bool,
    times: bool,
    over: bool,
    /// It was rounded last, to so many digits.
    said: Option<i32>,
}

impl Made {
    fn new(rule: Rule, unit: Unit) -> Self {
        Self { rule, unit, just: None, share: false, times: false, over: false, said: None }
    }

    fn just(is: f64, unit: Unit) -> Self {
        let is = is * if unit.is_share() { 0.01 } else { 1.0 };
        Self { just: unit.is_none().then_some(is), ..Self::new(Rule::Is(is), unit) }
    }

    fn is_share(&self) -> bool {
        self.share || self.unit.is_share()
    }

    fn less(self) -> Self {
        Self { rule: Rule::Less(Box::new(self.rule)), just: self.just.map(|it| -it), ..self }
    }

    /// What both of them count, side by side. None: that is not one thing, or nobody knows what is meant.
    fn together(&self, other: &Self, sum: bool) -> Option<Unit> {
        let none = Unit::default();
        let (one, two) = (&self.unit, &other.unit);
        if other.just == Some(0.0) || one.is_none() && two.is_none() {
            return Some(one.clone());
        }
        if self.just == Some(0.0) {
            return Some(two.clone());
        }
        match (one.is_share(), two.is_share()) {
            (true, true) => return Some(one.clone()),
            // `1 + 19%` is 1.19, but what is `45 + 19%`?
            (true, false) if other.just == Some(1.0) => return Some(if sum { none } else { one.clone() }),
            (false, true) if self.just == Some(1.0) => return Some(if sum { none } else { two.clone() }),
            (false, false) => (),
            _ => return None,
        }
        match () {
            () if one.is_none() => Some(two.clone()),
            () if two.is_none() || one.is_like(two) => Some(one.clone()),
            () if one.is_money() || two.is_money() => None,
            () => Some(none),
        }
    }

    fn with(self, sign: char, other: Self) -> Option<Self> {
        let none = Unit::default();
        let (one, two) = (&self.unit, &other.unit);
        let hundred = |it: &Self| it.just == Some(100.0);
        // Whoever divides 4% by a hundred has done it already.
        if sign == '/' && hundred(&other) && self.is_share() {
            return Some(Self { share: false, ..self });
        }
        let unit = match sign {
            '+' | '-' => self.together(&other, true)?,
            _ if one.is_money() && two.is_money() => (sign == '/' && one.is_like(two)).then_some(none)?,
            _ if one.is_money() => one.clone(),
            '*' if two.is_money() || one.is_share() => two.clone(),
            '*' if two.is_share() => one.clone(),
            '/' if one.is_share() && !two.is_share() && !two.is_money() => one.clone(),
            _ => none,
        };
        let (share, times, over) = match sign {
            '*' => (
                self.is_share() || other.is_share(),
                self.times || other.times || hundred(&self) || hundred(&other),
                self.over || other.over,
            ),
            '/' => (self.is_share(), self.times, self.over || hundred(&other)),
            _ => (false, false, false),
        };
        let mut rule = Rule::Two(sign, Box::new(self.rule), Box::new(other.rule));
        // `price / 100 * rate`: the same, the other way round.
        let twice = sign == '*' && share && over;
        if twice {
            rule = Rule::Two('*', Box::new(rule), Box::new(Rule::Is(100.0)));
        }
        Some(Self { share: share && !twice, times, over: over && !twice, ..Self::new(rule, unit) })
    }

    fn call(call: Call, mut all: Vec<Self>) -> Option<Self> {
        if matches!(call, Call::Round(_)) {
            let behind =
                if all.len() > 1 { all.pop()?.just.filter(|it| it.fract() == 0.0 && it.abs() < 7.0)? } else { 0.0 };
            let [it] = <[Self; 1]>::try_from(all).ok()?;
            let behind = behind as i32 + if it.unit.is_share() { 2 } else { 0 };
            let rule = Rule::Call(Call::Round(behind), vec![it.rule]);
            return Some(Self { rule, just: None, said: Some(behind), ..it });
        }
        let mut unit = all.first().filter(|_| all.len() > 1)?.clone();
        for it in &all[1..] {
            unit = Self { unit: unit.together(it, false)?, just: None, ..unit };
        }
        Some(Self::new(Rule::Call(call, all.into_iter().map(|it| it.rule).collect()), unit.unit))
    }
}

/// Reads the things of a rule from the first one to the last.
struct Reads<'a> {
    rest: &'a [Token],
    all: &'a [Known],
    deep: usize,
}

impl Reads<'_> {
    fn sign(&mut self, any: &[char]) -> Option<char> {
        let (Token::Sign(sign), rest) = self.rest.split_first()? else { return None };
        any.contains(sign).then(|| {
            self.rest = rest;
            *sign
        })
    }

    fn sum(&mut self) -> Option<Made> {
        self.deep += 1;
        if self.deep > DEEP {
            return None;
        }
        let mut it = self.product()?;
        while let Some(sign) = self.sign(&['+', '-']) {
            it = it.with(sign, self.product()?)?;
        }
        self.deep -= 1;
        Some(it)
    }

    fn product(&mut self) -> Option<Made> {
        let mut it = self.one()?;
        while let Some(sign) = self.sign(&['*', '/']) {
            it = it.with(sign, self.one()?)?;
        }
        Some(it)
    }

    fn one(&mut self) -> Option<Made> {
        let (first, rest) = self.rest.split_first()?;
        self.rest = rest;
        match first {
            Token::Is(is, unit) => Some(Made::just(*is, unit.clone())),
            Token::Of(id) => {
                let it = self.all.get(*id).filter(|it| !matches!(it.is, Is::Words(_)))?;
                let times = if it.unit.is_share() { 0.01 } else { 1.0 };
                Some(Made::new(Rule::Of(*id, times), it.unit.clone()))
            }
            Token::Sign('-') => self.one().map(Made::less),
            Token::Sign('(') => {
                let it = self.sum()?;
                self.sign(&[')'])?;
                Some(it)
            }
            Token::Call(call) => {
                self.sign(&['('])?;
                let mut all = vec![self.sum()?];
                while self.sign(&[',']).is_some() {
                    all.push(self.sum()?);
                }
                self.sign(&[')'])?;
                Made::call(*call, all)
            }
            Token::Sign(_) => None,
        }
    }
}

/// What is read of a part: all of it, or its whole lines.
fn there(text: &str, whole: bool) -> &str {
    if whole { text } else { &text[..text.rfind('\n').map_or(0, |it| it + 1)] }
}

impl Sums {
    /// All of a whole answer.
    pub fn of(text: &str) -> Self {
        let mut it = Self::default();
        let parts = fences(text).filter_map(|(lang, text)| Some((Kind::of(lang)?, text)));
        parts.enumerate().for_each(|(n, (kind, text))| _ = it.read(n, kind, text, true));
        it
    }

    /// `n`: which part of its answer this is. `whole`: nothing more of it comes. None: it stands there as it was written.
    pub fn read(&mut self, n: usize, kind: Kind, text: &str, whole: bool) -> Option<Sheet> {
        if let Some(it) = self.parts.get(n) {
            // While more comes its last line is not looked at, so a letter more in it changes nothing.
            if it.kind == kind && it.whole == whole && there(&it.text, whole) == there(text, whole) {
                return it.sheet.clone();
            }
            // What was read behind it hangs on it.
            self.keeps(n);
        }
        let from = (self.all.len(), self.order.len());
        let written = self.parts.last().map_or(Written::default(), |it| it.written);
        let none = Part { kind, text: String::new(), whole, sheet: None, written, from };
        self.parts.resize(n, none.clone());
        let (sheet, written) = self.sheet(kind, text, whole, written).unzip();
        if sheet.is_none() {
            self.all.truncate(from.0);
            self.order.truncate(from.1);
        }
        self.parts.push(Part {
            text: text.into(),
            sheet: sheet.clone(),
            written: written.unwrap_or(none.written),
            ..none
        });
        sheet
    }

    fn sheet(&mut self, kind: Kind, text: &str, whole: bool, written: Written) -> Option<(Sheet, Written)> {
        if self.parts.len() >= PARTS || self.all.len() >= MOST_OF_ALL {
            return None;
        }
        let (title, from, lines) = opens(text, whole)?;
        if lines.is_empty() || lines.len() > MOST {
            return None;
        }
        let lines: Vec<_> = lines.iter().map(|it| it.strip_prefix("- ").unwrap_or(it)).collect();
        let mut makes = Makes::new(self, written, &lines);
        let mut sheet = Sheet { title, from, ..Sheet::default() };
        match kind {
            Kind::Numbers => {
                for line in &lines {
                    let line = if is_row(line) { Line::Row(makes.number(line)?) } else { Line::Says(makes.says(line)) };
                    sheet.lines.push(line);
                }
            }
            Kind::Chart => makes.chart(&lines, &mut sheet)?,
            Kind::Choice => {
                let told = lines.iter().flat_map(|it| cells(it).into_iter().skip(1)).filter(|it| is_sentence(it));
                sheet.lines = told.map(|it| Line::Says(makes.says(labelled(&it).1))).collect();
                if sheet.lines.is_empty() {
                    return None;
                }
                sheet.title.clear();
            }
        }
        makes.follow();
        makes.show();
        let Makes { asks, written, .. } = makes;
        for line in &mut sheet.lines {
            match line {
                Line::Row(row) => {
                    // What was taken for its unit stands beside its words again.
                    let left = |it: &Asks| !it.unit.is_empty() && row.cells.contains(&Cell::Number(it.id));
                    if let Some(it) = asks.iter().find(|it| left(it)) {
                        row.note = format!("{} {}", it.unit, row.note).trim().into();
                    }
                    row.cells.iter_mut().for_each(|it| self.settles(it, whole));
                }
                Line::Says(all) => {
                    *all = std::mem::take(all).into_iter().flat_map(|it| self.tells(it, whole)).collect();
                }
            }
        }
        if kind == Kind::Chart {
            sheet.along = self.along(&sheet).unwrap_or_default();
        }
        (kind != Kind::Chart || self.stands(&sheet)).then_some((sheet, written))
    }

    /// What was no number after all stands there as its words. While more of it comes a sum waits for its names, when there is
    /// something in the answer that one can change.
    fn settles(&self, cell: &mut Cell, whole: bool) {
        if let Cell::Number(id) = cell
            && let Is::Words(words) = &self.all[*id].is
        {
            let waits = !whole && is_sum(words) && self.free().next().is_some();
            *cell = if waits { Cell::Gap } else { Cell::Words(words.clone()) };
        }
    }

    /// The same in a sentence, where a name alone is the number itself: one can change it there too. A unit that was written
    /// behind that name stands beside it.
    fn tells(&self, piece: Piece, whole: bool) -> Vec<Piece> {
        let Piece::Number(id) = piece else { return vec![piece] };
        let it = &self.all[id];
        match &it.is {
            Is::Words(words) => vec![Piece::Words(if whole { format!("{{{words}}}") } else { "\u{2026}".into() })],
            Is::Follows(Rule::Of(same, _), _) if it.name.is_empty() => {
                let (unit, of) = (&it.unit, &self.all[*same]);
                if (&unit.before, &unit.after) == (&of.unit.before, &of.unit.after) {
                    return vec![Piece::Number(*same)];
                }
                if !matches!(of.is, Is::Free(_)) {
                    return vec![piece];
                }
                let gap = if unit.after.starts_with(char::is_alphabetic) { " " } else { "" };
                let beside = [
                    Piece::Words(unit.before.clone()),
                    Piece::Number(*same),
                    Piece::Words(format!("{gap}{}", unit.after)),
                ];
                beside.into_iter().filter(|it| !matches!(it, Piece::Words(it) if it.is_empty())).collect()
            }
            _ => vec![piece],
        }
    }

    fn along(&self, chart: &Sheet) -> Option<Vec<f64>> {
        let rows = chart.lines.iter().filter_map(|it| if let Line::Row(it) = it { Some(it) } else { None });
        // What one pulls is a bar.
        let is_free = |it: &Cell| matches!(it, Cell::Number(id) if self.is_free(*id));
        let (mut all, mut kind) = (vec![], None);
        for row in rows {
            if row.cells.iter().any(is_free) {
                return None;
            }
            let (at, of) = place(&row.name, self.parts.last().map_or(Written::default(), |it| it.written).point())?;
            if all.last().is_some_and(|last| at <= *last) || of.as_ref().zip(kind.as_ref()).is_some_and(|(a, b)| a != b)
            {
                return None;
            }
            all.push(at);
            kind = kind.or(of);
        }
        (all.len() > 2).then_some(all)
    }

    /// All of it can be drawn on one axis: there are numbers, nothing else, and they count the same thing.
    fn stands(&self, chart: &Sheet) -> bool {
        let rows = chart.lines.iter().filter_map(|it| if let Line::Row(it) = it { Some(it) } else { None });
        let mut unit = Unit::default();
        let mut any = false;
        for cell in rows.flat_map(|it| &it.cells) {
            let id = match cell {
                Cell::Words(_) => return false,
                Cell::Gap => continue,
                Cell::Number(id) => *id,
            };
            let is = &self.all[id].unit;
            if !unit.is_none() && !is.is_none() && !is.is_like(&unit) {
                return false;
            }
            if unit.is_none() {
                unit = is.clone();
            }
            any = true;
        }
        any
    }

    /// What names stand for. Of two that are called the same it is the one in this part, which begins `from` here, and else the
    /// last one before it.
    fn names(&self, from: usize, names: &mut Names) {
        for id in (from..self.all.len()).chain((0..from).rev().take(FAR)) {
            if let Some(name) = &self.all[id].called {
                names.add(name, Named::Of(id));
            }
        }
    }

    /// What the person may change, as it was written: its place among all, its name and its ends.
    pub fn free(&self) -> impl Iterator<Item = (usize, &str, &Number)> {
        self.all.iter().enumerate().filter_map(|(id, it)| match &it.is {
            Is::Free(number) => Some((id, &*it.name, number)),
            _ => None,
        })
    }

    pub fn is_free(&self, id: usize) -> bool {
        self.number(id).is_some()
    }

    /// One that the person may change.
    pub fn number(&self, id: usize) -> Option<&Number> {
        self.all.get(id).and_then(|it| if let Is::Free(number) = &it.is { Some(number) } else { None })
    }

    /// What it is called where it was first written.
    pub fn name(&self, id: usize) -> &str {
        self.all.get(id).map_or("", |it| &it.name)
    }

    /// It can be changed, or follows from one that can.
    pub fn moves(&self, id: usize) -> bool {
        self.all.get(id).is_some_and(|it| it.moves)
    }

    /// The answer has only so many parts now.
    pub fn keeps(&mut self, parts: usize) {
        if let Some(from) = self.parts.get(parts).map(|it| it.from) {
            self.all.truncate(from.0);
            self.order.truncate(from.1);
            self.parts.truncate(parts);
        }
    }

    /// The smallest and the largest that can come out for any of these, as far as the ends of what is free tell it.
    pub fn ends(&self, ids: &[usize]) -> Option<(f64, f64)> {
        let free: Vec<_> = self.free().map(|(id, _, it)| (id, it.low, it.high)).collect();
        // All pairs of ends, or where that is too much all of the lowest and all of the highest.
        let states: Vec<usize> =
            if free.len() <= CORNERS { (0..1 << free.len()).collect() } else { vec![0, usize::MAX] };
        let ends = states.iter().flat_map(|state| {
            let high = |id: usize| {
                let (n, it) = free.iter().enumerate().find(|it| it.1.0 == id)?;
                Some(if state >> n.min(CORNERS) & 1 == 1 { it.2 } else { it.1 })
            };
            let now = self.reckon(high);
            ids.iter().map(|id| now[*id]).filter(|it| it.is_finite()).collect::<Vec<_>>()
        });
        ends.fold(None, |all, it| {
            all.map_or(Some((it, it)), |(low, high): (f64, f64)| Some((low.min(it), high.max(it))))
        })
    }

    /// All of them, as they are when the free ones are these. Without a number it is the one that its agent began with.
    pub fn reckon(&self, given: impl Fn(usize) -> Option<f64>) -> Vec<f64> {
        self.reckons(&self.order, given)
    }

    fn reckons(&self, order: &[usize], given: impl Fn(usize) -> Option<f64>) -> Vec<f64> {
        let of = |(id, it): (usize, &Known)| match &it.is {
            Is::Given(is, _) => *is,
            Is::Free(it) => given(id).or(it.guess).unwrap_or(it.low).clamp(it.low, it.high),
            Is::Words(_) | Is::Follows(..) => f64::NAN,
        };
        let mut now: Vec<_> = self.all.iter().enumerate().map(of).collect();
        for id in order {
            if let Is::Follows(rule, _) = &self.all[*id].is {
                now[*id] = rule.is(&now);
            }
        }
        now
    }

    /// With its unit, as the agent writes numbers.
    pub fn says(&self, id: usize, now: &[f64]) -> String {
        let it = &self.all[id];
        match &it.is {
            Is::Words(words) | Is::Given(_, words) => words.clone(),
            Is::Free(number) => number.says(now[id]),
            Is::Follows(_, shows) => shows.says(now[id], &it.unit),
        }
    }

    /// Behind which number each part ends.
    fn part_ends(&self) -> impl Iterator<Item = usize> {
        self.parts.iter().skip(1).map(|it| it.from.0).chain([self.all.len()])
    }

    /// What the part is called that these numbers stand in: of the first so many the first one with a title and with something
    /// that moves.
    fn title(&self, parts: usize) -> &str {
        let moves = |(part, end): &(&Part, usize)| self.all[part.from.0..*end].iter().any(|it| it.moves);
        let all = self.parts.iter().zip(self.part_ends()).take(parts);
        let mut all = all.filter(moves).filter_map(|it| it.0.sheet.as_ref());
        all.find(|it| !it.title.is_empty()).map_or("", |it| &it.title)
    }

    /// What the agent hears when the person sends them: what they changed, what they left, and what follows. Of that only
    /// what counts, or all that has a name when nothing does.
    pub fn back(&self, now: &[f64]) -> Back {
        let named = |it: &str| if it.is_empty() { "?".to_owned() } else { it.to_owned() };
        // Of a part that still comes nobody can change anything yet, so nothing of it is said.
        let parts = self.parts.iter().position(|it| !it.whole).unwrap_or(self.parts.len());
        let end = self.parts.get(parts).map_or(self.all.len(), |it| it.from.0);
        let mut lines: Vec<_> = self
            .free()
            .take_while(|it| it.0 < end)
            .map(|(id, name, it)| {
                let is = it.says(now[id]);
                let how = if it.guess.is_some_and(|it2| it.says(it2) == is) { How::Guessed } else { How::Changed };
                Told { asks: named(name), is, how }
            })
            .collect();
        let follows = |it: &&(usize, &Known)| it.1.moves && it.1.called.is_some() && matches!(it.1.is, Is::Follows(..));
        let all: Vec<_> = self.all[..end].iter().enumerate().filter(|it| follows(&it)).collect();
        let counts = all.iter().any(|it| it.1.star);
        lines.extend(all.into_iter().filter(|it| it.1.star || !counts).map(|(id, it)| Told {
            asks: it.name.clone(),
            is: self.says(id, now),
            how: How::Follows,
        }));
        Back { title: self.title(parts).into(), not_now: false, lines }
    }

    /// The numbers in what was sent, when that was sent from here: from all of it, or from its first parts while the others
    /// were still to come.
    pub fn hears(&self, back: &Back) -> Option<Vec<(usize, f64)>> {
        let told: Vec<_> = back.lines.iter().filter(|it| !matches!(it.how, How::Follows | How::Given)).collect();
        let free: Vec<_> = self.free().collect();
        let mut ends = self.part_ends().enumerate();
        let sent = |(n, end): (usize, usize)| {
            free.partition_point(|it| it.0 < end) == told.len() && uncalled(self.title(n + 1)) == back.title
        };
        if back.not_now || told.is_empty() || !ends.any(sent) {
            return None;
        }
        let of = |((id, name, it), told): (&(usize, &str, &Number), &Told)| {
            let same = uncalled(name) == uncalled(&told.asks) || name.is_empty();
            same.then(|| it.of(&told.is)).flatten().map(|is| (*id, is))
        };
        free.iter().zip(told).map(of).collect()
    }
}

/// Something that may be a rule. What its names stand for is known only once the whole part was looked through.
struct Asks {
    id: usize,
    words: String,
    /// What stood alone behind it. Empty, once it is that.
    unit: String,
    how: Stands,
}

#[derive(Clone, Copy, PartialEq)]
enum Stands {
    /// In a line of numbers, where most of what is no number is words.
    Row,
    Braces,
    /// In the row of a chart that has this number.
    Chart(Option<f64>),
}

/// Puts the numbers of one part behind those of the others.
struct Makes<'a> {
    sums: &'a mut Sums,
    /// Where this part begins.
    from: (usize, usize),
    written: Written,
    asks: Vec<Asks>,
    /// What else the number of a row is called in a chart.
    rows: Vec<Vec<char>>,
    /// The numbers of a chart that stand below each other.
    columns: Vec<Vec<usize>>,
}

impl<'a> Makes<'a> {
    fn new(sums: &'a mut Sums, written: Written, lines: &[&str]) -> Self {
        let from = (sums.all.len(), sums.order.len());
        let words = lines.iter().flat_map(|line| {
            pieces(line).into_iter().flat_map(|(braces, it)| cells(it).into_iter().skip(usize::from(!braces)))
        });
        let shows = |it: &String| amount(it, '.').is_some() || free(it, '.').is_some();
        let written = words.take(ROWS * COLUMNS).filter(shows).fold(written, |all, it| all.and(&it));
        Self { sums, from, written, asks: vec![], rows: vec![], columns: vec![] }
    }

    /// Its place among all. It is kept also when this is no number, so that the others keep theirs while the rest comes.
    /// `name`: how it is called, whether a rule may call it so, and whether it counts. `is`: what stands there, and what of
    /// that may be a rule.
    fn takes(
        &mut self,
        (name, called, star): (&str, bool, bool),
        (shown, words): (&str, &str),
        unit: &str,
        how: Stands,
    ) -> usize {
        let id = self.sums.all.len();
        let digits = |it: &Vec<char>| it.iter().all(char::is_ascii_digit);
        let called = called.then(|| small(name)).filter(|it| !digits(it));
        let (is, unit) = if let Some(it) = free(words, self.written.point()) {
            // Said once more it is the same one.
            let same = |old: &Known| called.is_some() && old.called == called && old.is == Is::Free(it.clone());
            if let Some(id) = self.sums.all.iter().position(same) {
                return id;
            }
            let unit = Unit::new(&it.before, &it.after, it.writes.apart);
            (Is::Free(it), unit)
        } else if let Some((is, unit)) = amount(words, self.written.point()).filter(|_| goes_on(words).is_none()) {
            (Is::Given(is, words.into()), unit)
        } else {
            self.asks.push(Asks { id, words: words.into(), unit: unit.into(), how });
            (Is::Words(shown.into()), Unit::default())
        };
        let moves = matches!(is, Is::Free(_));
        self.sums.all.push(Known { name: name.into(), called, star, is, unit, moves });
        id
    }

    fn is_number(&self, words: &str) -> bool {
        let point = self.written.point();
        goes_on(words).is_none() && amount(words, point).is_some() || free(words, point).is_some()
    }

    /// `Together | guests * a seat | for all of them | 31, 35, 48`.
    fn number(&mut self, line: &str) -> Option<Row> {
        let mut all = cells(line).into_iter();
        let (star_name, name) = star(&all.next()?);
        let (star_is, is) = star(&all.next()?);
        let (mut notes, mut was) = (vec![], vec![]);
        for more in all.filter(|it| !it.is_empty()) {
            let numbers = more.split(',').map(|it| it.trim().parse().ok().filter(|it: &f64| it.abs() < LARGE));
            match numbers.collect::<Option<Vec<_>>>() {
                Some(all) if all.len() > MOST_BEFORE => return None,
                Some(all) if all.len() > 2 && was.is_empty() => was = all,
                _ => notes.push(more),
            }
        }
        let unit = !self.is_number(&is) && notes.first().is_some_and(|it| is_unit(it));
        let unit = if unit { notes.remove(0) } else { String::new() };
        if name.is_empty() || is.is_empty() || notes.len() > 1 {
            return None;
        }
        let star = star_name || star_is;
        let id = self.takes((&name, true, star), (&is, &is), &unit, Stands::Row);
        let note = notes.pop().unwrap_or_default();
        Some(Row { star, name, cells: vec![Cell::Number(id)], note, was })
    }

    /// `For {guests} guests it is {Together | guests * a seat}.`
    fn says(&mut self, line: &str) -> Vec<Piece> {
        let line = star(line).1;
        let mut all: Vec<Piece> = vec![];
        let them = pieces(&line);
        let seen: String = them.iter().filter(|it| !it.0).flat_map(|it| [it.1, " "]).collect();
        let seen = small(&seen.chars().take(FAR).collect::<String>());
        for (n, (braces, words)) in them.iter().copied().enumerate() {
            let braced = braces && self.sums.all.len() < self.from.0 + MANY;
            let parts = if braced { cells(words) } else { vec![] };
            let (name, is, unit) = match &parts[..] {
                [is] => ("", is, ""),
                [is, unit] if is_unit(unit) && !self.is_number(unit) && !self.is_number(is) => ("", is, &**unit),
                [name, is] => (&**name, is, ""),
                [name, is, unit] => (&**name, is, &**unit),
                _ => {
                    let words = if braces { format!("{{{words}}}") } else { words.to_owned() };
                    match all.last_mut() {
                        Some(Piece::Words(it)) => *it += &words,
                        _ => all.extend((!words.is_empty()).then_some(Piece::Words(words))),
                    }
                    continue;
                }
            };
            let (star, name) = star(name);
            let (next, called) = (self.sums.all.len(), small(&name));
            let id = self.takes((&name, !name.is_empty(), star), (words, is), unit, Stands::Braces);
            // Its name is for the rules. Where that stands nowhere in sight it is called by what one sees around it.
            let same = |it: &Known| it.called.as_ref() == Some(&called) && small(&it.name) == called;
            if id == next && !called.is_empty() && !has(&seen, &called) && !self.sums.all[..next].iter().any(same) {
                let side = |n: Option<usize>| n.and_then(|n| them.get(n)).map_or("", |it| it.1);
                self.sums.all[id].name = around(side(n.checked_sub(1)), side(Some(n + 1)));
            }
            all.push(Piece::Number(id));
        }
        all
    }

    /// A name and a number for each column. The first line may say what they are called.
    fn chart(&mut self, lines: &[&str], sheet: &mut Sheet) -> Option<()> {
        let rows: Vec<_> = lines.iter().filter(|it| is_row(it)).map(|it| cells(it)).collect();
        let head =
            rows.first().filter(|_| rows.len() > 1 && is_row(lines[0])).filter(|it| self.are_heads(it, &rows[1..]));
        let wide = rows.iter().skip(usize::from(head.is_some())).map(Vec::len).max()?;
        if let Some(head) = head {
            sheet.heads = head.iter().map(|it| star(it)).map(|(star, name)| Head { star, name }).collect();
            // `| New | Old |` over three columns: nothing is said of the names.
            if head.len() + 1 == wide {
                sheet.heads.insert(0, Head { star: false, name: String::new() });
            }
        }
        let wide = if head.is_some() { sheet.heads.len() } else { wide };
        let fits = |row: &Vec<String>| if head.is_some() { row.len() <= wide } else { row.len() == wide };
        if !(2..=COLUMNS + 1).contains(&wide) || !rows.iter().all(fits) {
            return None;
        }
        self.columns = vec![vec![]; wide - 1];
        let first = sheet.heads.first().map(|it| small(&it.name));
        self.rows = first.into_iter().chain([vec!['x']]).filter(|it| !it.is_empty()).collect();
        let mut many = 0;
        for line in &lines[usize::from(head.is_some())..] {
            if !is_row(line) {
                let says = self.says(line);
                sheet.lines.push(Line::Says(says));
                continue;
            }
            let all = cells(line);
            let (starred, name) = star(&all[0]);
            if name.is_empty() {
                return None;
            }
            for (name, number) in self.stretch(&name, &all[1..])? {
                let row = self.row((&name, starred, number), &all[1..], &sheet.heads);
                sheet.lines.push(Line::Row(row));
                many += 1;
            }
        }
        (many <= ROWS).then_some(())
    }

    fn row(&mut self, (name, starred, number): (&str, bool, Option<f64>), all: &[String], heads: &[Head]) -> Row {
        let wide = self.columns.len();
        let (mut row, mut counts) = (vec![], starred);
        for n in 0..wide {
            let (star, words) = star(all.get(n).map_or("", |it| it));
            if NOTHING.contains(&&*words) {
                row.push(Cell::Gap);
                continue;
            }
            counts |= star && wide == 1;
            let head = heads.get(n + 1).filter(|it| wide > 1 && !it.name.is_empty());
            let label = head.map_or(name.to_owned(), |it| format!("{name}, {}", it.name));
            let id = self.takes((&label, wide == 1, counts), (&words, &words), "", Stands::Chart(number));
            self.columns[n].push(id);
            row.push(Cell::Number(id));
        }
        Row { star: counts, name: name.into(), cells: row, note: String::new(), was: vec![] }
    }

    /// None of these is a number or a sum, or all of them are years.
    fn are_heads(&self, head: &[String], rows: &[Vec<String>]) -> bool {
        let is_year =
            |it: &str| it.len() == 4 && (it.starts_with("19") || it.starts_with("20")) && it.parse::<u16>().is_ok();
        let mut names = Names::default();
        [small(&head[0]), vec!['x']].iter().for_each(|it| names.add(it, Named::Row));
        rows.iter().for_each(|it| names.add(&small(&star(&it[0]).1), Named::Of(0)));
        self.sums.names(self.from.0, &mut names);
        let all: Vec<_> = head[1..].iter().map(|it| star(it).1).collect();
        let is_rule = |it: &str| tokens(it, &names, self.written.point(), Some(0.0)).is_some_and(|it| it.len() > 1);
        let is_sum = |it: &str| goes_on(it).is_some_and(|it| !it.starts_with('(')) && amount(it, '.').is_some();
        !all.is_empty() && all.iter().all(|it| !self.is_number(it) && !is_rule(it) && !is_sum(it))
            || all.len() > 1 && all.iter().all(|it| is_year(it))
    }

    /// `0 to 6` is a row for each of its steps when it is reckoned with that number, and else a name. With each the number
    /// that its rules mean.
    fn stretch(&self, name: &str, all: &[String]) -> Option<Vec<(String, Option<f64>)>> {
        let asks = |it: &String| !self.is_number(it) && self.rows.iter().any(|row| has(&small(it), row));
        let one = || Some(vec![(name.to_owned(), number_in(name, self.written.point()))]);
        if !all.iter().any(asks) {
            return one();
        }
        let Field::Number(it) = Field::read(name) else { return one() };
        let steps = ((it.high - it.low) / it.by + 1e-9).floor();
        if steps >= ROWS as f64 {
            return None;
        }
        let unit = Unit {
            after: if it.after == "%" { "%".into() } else { String::new() },
            before: it.before.clone(),
            apart: false,
        };
        let shows = Shows { behind: it.behind, said: None, writes: it.writes, trims: true };
        let at = |n: i32| rounded(it.low + f64::from(n) * it.by, 9);
        Some((0..=steps as i32).map(at).map(|at| (shows.says(at, &unit), Some(at))).collect())
    }

    /// Reads the rules, each once all is known that it hangs on. What cannot be read stays words, and so do two that hang on
    /// each other.
    fn follow(&mut self) {
        if self.asks.is_empty() {
            return;
        }
        let mut names = Names::default();
        self.rows.iter().for_each(|it| names.add(it, Named::Row));
        self.sums.names(self.from.0, &mut names);
        let point = self.written.point();
        let read = |it: &Asks| {
            let row = if let Stands::Chart(row) = it.how { row } else { None };
            tokens(&it.words, &names, point, row)
        };
        let all = self.asks.iter().enumerate().map(|(n, it)| (n, it.id, read(it)));
        let (waits, none): (Vec<_>, Vec<_>) = all.partition(|it| it.2.is_some());
        let mut waits: Vec<_> = waits.into_iter().filter_map(|(n, id, it)| Some((n, id, it?))).collect();
        self.written.parted |= self.asks.iter().any(|it| Written::default().and(&it.words).parted);
        none.into_iter().for_each(|it| self.stays(it.0, it.1));
        loop {
            let open: Vec<_> = waits.iter().map(|it| it.1).collect();
            let hangs =
                |all: &[Token]| all.iter().any(|it| matches!(it, Token::Of(id) if open.binary_search(id).is_ok()));
            let (now, later): (Vec<_>, Vec<_>) = waits.into_iter().partition(|it| !hangs(&it.2));
            if now.is_empty() {
                break;
            }
            for (n, id, tokens) in now {
                if self.reads(n, id, &tokens).is_none() {
                    self.stays(n, id);
                }
            }
            waits = later;
        }
    }

    /// It is no rule, but it can be a number all the same.
    fn stays(&mut self, n: usize, id: usize) {
        let words = &self.asks[n].words;
        if let Some((is, unit)) = amount(words, self.written.point()).filter(|_| is_told(words)) {
            let it = &mut self.sums.all[id];
            (it.is, it.unit) = (Is::Given(is, words.clone()), unit);
        }
    }

    fn reads(&mut self, n: usize, id: usize, tokens: &[Token]) -> Option<()> {
        let known = &self.sums.all;
        let names = || tokens.iter().filter_map(|it| if let Token::Of(id) = it { Some(&known[*id]) } else { None });
        let moves = names().any(|it| it.moves);
        // An answer in which nothing can be changed has no rules: `Best day | Saturday` and `Open | Monday - Friday` are
        // words there. And so they are beside one that can be.
        let bare = tokens.iter().all(|it| matches!(it, Token::Of(_) | Token::Sign('-')));
        let sum = names().next().is_some() && known.iter().any(|it| matches!(it.is, Is::Free(_)));
        if self.asks[n].how == Stands::Row && (!sum || bare && !moves) {
            return None;
        }
        let mut reads = Reads { rest: tokens, all: known, deep: 0 };
        let mut made = reads.sum().filter(|_| reads.rest.is_empty())?;
        let mut said = made.said;
        let unit = Unit::alone(&self.asks[n].unit, self.written.point());
        if let ([Token::Of(same)], true) = (tokens, unit.is_none()) {
            // Only named, it is that number.
            made.rule = Rule::Of(*same, 1.0);
        }
        let mut times = made.unit.is_share() && !matches!(made.rule, Rule::Of(_, 1.0));
        if !unit.is_none() && (made.unit.is_none() || made.unit.is_like(&unit)) {
            // A part of one is so much of a hundred, unless its agent has reckoned that already.
            times |= unit.is_share() && !made.times;
            made.unit = unit;
            self.asks[n].unit.clear();
        }
        if times {
            made.rule = Rule::Two('*', Box::new(made.rule), Box::new(Rule::Is(100.0)));
            said = said.map(|it| (it - 2).max(0));
        }
        let shows = Shows { said: said.map(|it| it.max(0) as usize), ..Shows::default() };
        let it = &mut self.sums.all[id];
        (it.is, it.unit, it.moves) = (Is::Follows(made.rule, shows), made.unit, moves);
        self.sums.order.push(id);
        Some(())
    }

    /// How many digits a result has: as many as one reads of a number that large, and the same at each step. In a chart all
    /// that stand below each other are written alike.
    fn show(&mut self) {
        let mut ids = self.sums.order[self.from.1..].to_vec();
        ids.sort_unstable();
        if ids.is_empty() {
            return;
        }
        // Only what these hang on is reckoned here.
        let (mut hangs, mut next) = (vec![false; self.sums.all.len()], ids.clone());
        while let Some(id) = next.pop() {
            if !std::mem::replace(&mut hangs[id], true)
                && let Is::Follows(rule, _) = &self.sums.all[id].is
            {
                rule.names(&mut next);
            }
        }
        let order: Vec<_> = self.sums.order.iter().copied().filter(|id| hangs[*id]).collect();
        // Of each state only these are kept: with many that one can change there are three times as many states.
        let reckons = |given: &dyn Fn(usize) -> Option<f64>| {
            let now = self.sums.reckons(&order, given);
            ids.iter().map(|id| now[*id]).collect::<Vec<_>>()
        };
        let mut states = vec![reckons(&|_| None)];
        for (id, _, it) in self.sums.free().filter(|it| hangs[it.0]) {
            let next = it.step(it.guess.unwrap_or(it.low), 1);
            let to = |to: f64| reckons(&|one| (one == id).then_some(to));
            states.extend([it.low, it.high, next].map(to));
        }
        for id in ids.iter().copied() {
            let alone = [id];
            let column = self.columns.iter().find(|it| it.contains(&id)).map_or(&alone[..], |it| it);
            let same: Vec<_> = column.iter().filter_map(|it| ids.binary_search(it).ok()).collect();
            let largest =
                |now: &Vec<f64>| same.iter().map(|at| now[*at].abs()).filter(|it| it.is_finite()).fold(0.0, f64::max);
            let whole = states.iter().all(|now| same.iter().all(|at| is_whole(now[*at])));
            let most = states.iter().map(largest).fold(0.0, f64::max);
            let unit = &self.sums.all[id].unit;
            let money = unit.is_money();
            let hundredths = !WHOLE.contains(&&*unit.before) && !WHOLE.contains(&&*unit.after);
            let behind = match largest(&states[0]) {
                _ if whole => 0,
                large if money => 2 * usize::from(large < 1e3 && hundredths),
                large if large >= 100.0 => 0,
                large if large >= 2.0 => 1,
                _ => 2,
            };
            let point = self.written.point();
            let parts = (money || self.written.parted || most >= 1e4).then_some(self.written.parts());
            if let Is::Follows(_, shows) = &mut self.sums.all[id].is {
                shows.behind = if whole { 0 } else { shows.said.unwrap_or(behind) };
                shows.writes = Writes { parts, point, apart: false };
                shows.trims = !money;
            }
        }
    }
}

/// Where a row lies that is called by a day, a month or a number, and what is counted there. None of that for now.
fn place(name: &str, point: char) -> Option<(f64, Option<String>)> {
    if ["now", "today"].iter().any(|it| name.eq_ignore_ascii_case(it)) {
        return Some((0.0, None));
    }
    let parts: Vec<_> = name.split('-').collect();
    if let [year, month, rest @ ..] = &parts[..]
        && year.len() == 4
        && rest.len() < 2
        && parts.iter().all(|it| !it.is_empty() && it.len() != 1 && it.bytes().all(|it| it.is_ascii_digit()))
    {
        let day = |it: &str| it.parse::<f64>().ok();
        return Some((days(day(year)?, day(month)?, rest.first().map_or(Some(1.0), |it| day(it))?), Some("-".into())));
    }
    let rest = name.trim_start_matches(|it: char| it.is_ascii_digit() || it == '.' || it == ',');
    let is = &name[..name.len() - rest.len()];
    let unit = rest.trim();
    if is.is_empty() || is.ends_with(['.', ',']) || unit.contains(|it: char| it.is_ascii_digit()) {
        return None;
    }
    Some((amount(is, point)?.0, Some(unit.strip_suffix('s').unwrap_or(unit).into())))
}

/// So many days since some day. Each month has its own length, and every fourth year one more.
fn days(year: f64, month: f64, day: f64) -> f64 {
    // The year begins with March, so that the odd day is its last one.
    let (year, month) = if month < 3.0 { (year - 1.0, month + 9.0) } else { (year, month - 3.0) };
    (year * 365.25).floor() + ((month * 153.0 + 2.0) / 5.0).floor() + day
}

/// `1 year` is 1 and `Week 3` is 3. Of `2026-03` nobody knows it.
fn number_in(name: &str, point: char) -> Option<f64> {
    let runs = name.split(|it: char| !(it.is_ascii_digit() || it == '.' || it == ','));
    let mut runs = runs.map(|it| it.trim_matches(['.', ','])).filter(|it| !it.is_empty());
    let first = runs.next().filter(|_| runs.next().is_none())?;
    let is = amount(first, point)?.0;
    Some(if name.starts_with(['-', '\u{2212}']) { -is } else { is })
}
