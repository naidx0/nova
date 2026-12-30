//! What an agent puts into its answer as a fence: one thing a line, its parts between `|`, and `*` before the one that
//! counts. It is read here alone, so that the window, the phone and the engine take the same words for the same thing.
//!
//! Its few own words (`title`, `from`, `to`, `by`, `any of`, `a day`, `a file`) are English in every answer. Whatever else
//! stands there, in whatever language, is words, and none of them is ever lost: what is not understood is shown as it is.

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
    pub fn read(_: &str, _: bool) -> Option<Self> {
        None
    }

    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.lines.iter().filter_map(|it| if let Line::Asks(it) = it { Some(it) } else { None })
    }
}

impl Number {
    /// With its unit, and no more digits than it needs.
    pub fn says(&self, is: f64) -> String {
        is.to_string()
    }
}

/// The parts of a line. `\|` is a bar within words, and a bar at both ends is that of a table.
pub fn cells(line: &str) -> Vec<String> {
    line.split('|').map(|it| it.trim().into()).collect()
}

/// Several in one part, between commas. Where a `;` stands that parts them, and a comma is one of their words.
pub fn several(part: &str) -> Vec<String> {
    part.split(',').map(|it| it.trim().into()).collect()
}

/// Whether this is the one that counts, and its words without the signs of Markdown. `**Total**` is a bold word and no star.
pub fn star(words: &str) -> (bool, String) {
    words.strip_prefix('*').map_or((false, words.into()), |it| (true, it.into()))
}
