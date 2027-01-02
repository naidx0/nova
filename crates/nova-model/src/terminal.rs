//! What window and host say about a terminal. The host has the shell, the screen and its history; a window has a copy of
//! what it looks at.
//!
//! Every row has a number that it keeps, counted from the first one there ever was, so a row on the screen has the same
//! number once it is history. Numbers hold within one `era`; a new width or a cleared history starts another.

use crate::RunId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalUp {
    /// Show me this one: the whole screen, then what changes. Starts a shell when it never had one. Said again after
    /// each break. `front`: the person is in it here, so everybody gets this size. `pen`: what it typed waits here, so
    /// say first how much of it arrived.
    Open {
        size: Size,
        front: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pen: Option<Uuid>,
    },
    Close,
    Size {
        size: Size,
        front: bool,
    },
    /// What the keyboard made. `at` is how many bytes this `pen` had typed into this run before; the host takes each
    /// byte once and leaves out what it has. Bytes for a shell that has ended go nowhere, not into the next one.
    Type {
        pen: Uuid,
        run: RunId,
        at: u64,
        #[serde(with = "bytes")]
        bytes: Vec<u8>,
    },
    /// Frame `n` has arrived. A window that does not say so gets no more than a few.
    Seen {
        n: u64,
    },
    /// A new shell in place of this one, which has ended. Does nothing when somebody else was quicker.
    Again {
        after: RunId,
    },
    /// `count` rows of history from here on.
    Past {
        from: Spot,
        count: u32,
    },
    /// Every place with these words, the newest first.
    Find {
        text: String,
        count: u32,
    },
    /// The words between two places, a row and a column each, as `Copy`. For more than a window has.
    Words {
        era: u64,
        from: (u64, u16),
        to: (u64, u16),
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    Row {
        era: u64,
        n: u64,
    },
    /// So many columns into a line, wherever it is now that the width is another.
    Line {
        line: u64,
        col: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalDown {
    Frame(Box<Frame>),
    /// The host has every byte of yours up to here.
    Typed {
        run: RunId,
        at: u64,
    },
    /// `asked` repeats the question. `rows` may be fewer than asked for, or none.
    Past {
        asked: Spot,
        era: u64,
        rows: Vec<Line>,
    },
    /// With the words that were looked for. A place is a row and the columns from and to.
    Found {
        text: String,
        era: u64,
        places: Vec<(u64, u16, u16)>,
        more: bool,
    },
    /// For the clipboard: the program wants it there, or the person asked for `Words`.
    Copy {
        text: String,
    },
}

/// How a command of Nova goes: `Get::Runs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// It waits for the prompt, or runs.
    Goes,
    /// Something waits there for an answer of the person.
    Asks,
    /// Nothing runs any more. That is not to say that it worked.
    Over,
    /// The person has typed there, so it was not typed. It needs a terminal of its own.
    Theirs,
}

/// The screen as it is now, as far as it is not what the window has already.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub n: u64,
    pub run: RunId,
    pub era: u64,
    /// All that the window had is void, but not what was history in the same era. What it scrolled to in another one,
    /// `Spot::Line` finds again.
    pub anew: bool,
    pub size: Size,
    /// The oldest row there still is, and the first one on the screen.
    pub first: u64,
    pub top: u64,
    /// The rows from here on that are not in `rows` are as they were. Those between the last `top` and this one passed
    /// by unseen: whoever wants them asks.
    pub from: u64,
    pub rows: Vec<Line>,
    pub cursor: Option<Cursor>,
    pub modes: Modes,
    pub title: String,
    /// Where the shell says it is.
    pub folder: Option<String>,
    /// The program that has the keyboard there, when that is not the shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<String>,
    /// Words, a background and a cursor of the program's own.
    pub inks: [Ink; 3],
    /// How often it rang.
    pub bells: u64,
    /// Why there is no shell any more, for the person. Then `Again` starts one.
    pub ended: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub n: u64,
    /// The line that this row is a part of, and which part. A line that is too long for one row has several.
    pub line: u64,
    pub part: u32,
    pub row: Cells,
}

/// One row. Blank cells at its end are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cells {
    #[serde(rename = "t")]
    pub text: Box<str>,
    /// How it looks, from the left. What is left over is plain, one letter to a column.
    #[serde(rename = "p", default, skip_serializing_if = "<[_]>::is_empty")]
    pub pieces: Box<[Piece]>,
    /// Addresses that `Piece::link` counts from 1.
    #[serde(rename = "l", default, skip_serializing_if = "<[_]>::is_empty")]
    pub links: Box<[Box<str>]>,
    /// The line goes on in the next row.
    #[serde(rename = "w", default, skip_serializing_if = "std::ops::Not::not")]
    pub wraps: bool,
}

/// One letter of a row, with everything that stands in its cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Letter<'a> {
    pub text: &'a str,
    /// Where it starts, and how many columns it takes.
    pub col: u16,
    pub cols: u16,
    pub look: Piece,
}

impl Cells {
    pub fn letters(&self) -> impl Iterator<Item = Letter<'_>> {
        let (mut rest, mut col) = (&*self.text, 0u16);
        let mut pieces = self.pieces.iter().copied();
        let mut now = Piece::default();
        std::iter::from_fn(move || {
            while now.bytes == 0 {
                // Past the last piece everything is plain.
                now = pieces.next().unwrap_or(Piece { bytes: u16::MAX, ..Piece::default() });
            }
            let first = rest.chars().next()?.len_utf8();
            let size = if now.style.has(Style::ONE) { rest.floor_char_boundary(now.bytes.into()) } else { first };
            let cols = match now.style {
                s if s.has(Style::ONE) => now.cols,
                s if s.has(Style::WIDE) => 2,
                _ => 1,
            };
            let (text, after) = rest.split_at(size.max(first));
            let letter = Letter { text, col, cols, look: now };
            if now.bytes != u16::MAX {
                now.bytes = now.bytes.saturating_sub(text.len() as u16);
            }
            rest = after;
            col = col.saturating_add(cols);
            Some(letter)
        })
    }

    /// How many columns it takes.
    pub fn cols(&self) -> u16 {
        if self.pieces.is_empty() {
            return self.text.chars().count() as u16;
        }
        let styled: usize = self.pieces.iter().map(|p| usize::from(p.bytes)).sum();
        let plain = self.text.get(styled..).unwrap_or_default().chars().count() as u16;
        self.pieces.iter().map(|p| p.cols).sum::<u16>().saturating_add(plain)
    }
}

/// Some letters of a row that look the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "(u16, u16, u16, Ink, Ink, Ink, u16)", into = "(u16, u16, u16, Ink, Ink, Ink, u16)")]
pub struct Piece {
    /// Bytes of the text.
    pub bytes: u16,
    pub cols: u16,
    pub style: Style,
    pub fore: Ink,
    pub back: Ink,
    /// Of the line under it. `PLAIN` is that of the words.
    pub under: Ink,
    pub link: u16,
}

impl From<(u16, u16, u16, Ink, Ink, Ink, u16)> for Piece {
    fn from((bytes, cols, style, fore, back, under, link): (u16, u16, u16, Ink, Ink, Ink, u16)) -> Self {
        Self { bytes, cols, style: Style(style), fore, back, under, link }
    }
}

impl From<Piece> for (u16, u16, u16, Ink, Ink, Ink, u16) {
    fn from(p: Piece) -> Self {
        (p.bytes, p.cols, p.style.0, p.fore, p.back, p.under, p.link)
    }
}

/// How the letters of a piece look, as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style(pub u16);

impl Style {
    pub const BOLD: Self = Self(1);
    pub const DIM: Self = Self(1 << 1);
    pub const ITALIC: Self = Self(1 << 2);
    pub const INVERSE: Self = Self(1 << 3);
    pub const HIDDEN: Self = Self(1 << 4);
    pub const STRIKE: Self = Self(1 << 5);
    /// Every letter takes two columns.
    pub const WIDE: Self = Self(1 << 6);
    /// All of it is one letter, made of several characters.
    pub const ONE: Self = Self(1 << 7);
    pub const UNDER: Self = Self(1 << 8);
    pub const DOUBLE: Self = Self(2 << 8);
    pub const CURL: Self = Self(3 << 8);
    pub const DOTS: Self = Self(4 << 8);
    pub const DASHES: Self = Self(5 << 8);
    const LINES: u16 = 7 << 8;

    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Only the line under it, if there is one.
    pub fn line(self) -> Option<Self> {
        (self.0 & Self::LINES != 0).then_some(Self(self.0 & Self::LINES))
    }
}

/// A colour: the usual one, one of the 256, or its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub enum Ink {
    #[default]
    Plain,
    Palette(u8),
    Rgb(u8, u8, u8),
}

impl From<u32> for Ink {
    fn from(n: u32) -> Self {
        let [kind, r, g, b] = n.to_be_bytes();
        match kind {
            0 => Self::Plain,
            1 => Self::Palette(b),
            _ => Self::Rgb(r, g, b),
        }
    }
}

impl From<Ink> for u32 {
    fn from(ink: Ink) -> Self {
        Self::from_be_bytes(match ink {
            Ink::Plain => [0; 4],
            Ink::Palette(n) => [1, 0, 0, n],
            Ink::Rgb(r, g, b) => [2, r, g, b],
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub row: u16,
    pub col: u16,
    pub shape: Shape,
    /// Nobody here reads it, but a window of an older version on another computer has no screen without it.
    pub blinks: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Block,
    Under,
    Beam,
}

/// What the program asked for, so that a window knows what a key or the mouse should make.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modes {
    /// Arrows as `ESC O A`.
    pub arrows: bool,
    /// Enter also moves to the next line.
    pub newline: bool,
    pub paste: bool,
    /// It wants to hear when the person comes and goes.
    pub focus: bool,
    /// The second screen, which has no history.
    pub alt: bool,
    /// There, the wheel is arrows.
    pub wheel: bool,
    pub mouse: Mouse,
    /// The mouse is told in the newer form, without a limit to its columns.
    pub sgr: bool,
    /// The bits of the kitty keyboard protocol.
    pub keys: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    #[default]
    Off,
    Press,
    Drag,
    Move,
}

/// Bytes as a string with one character for each, the first 256 of Unicode: short for what people type.
mod bytes {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&bytes.iter().map(|b| char::from(*b)).collect::<String>())
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(from)?;
        text.chars().map(|c| u8::try_from(c).map_err(|_| D::Error::custom("not a byte"))).collect()
    }
}
