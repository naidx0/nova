//! Numbers of an answer that hang on each other. An agent says which of them a person may change (`10 to 60 by 2, *24`) and how
//! the others follow (`guests * a seat + €320`), and whoever draws them reckons that at once, without asking the agent.
//!
//! A rule is a small sum and never a program: numbers, `+ - * /`, brackets, `min`, `max`, `round`, and the names of other
//! numbers in the same answer. What is none, or could mean two things, stands there as it was written: a wrong number would
//! be believed.

use crate::parts::{Back, Number};

/// What the lines of a fence are: a name and its number, or a name and one for each column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Numbers,
    Chart,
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
pub struct Sums;

impl Sums {
    /// `n`: which part of its answer this is. `whole`: nothing more of it comes. None: it stands there as it was written.
    pub fn read(&mut self, _n: usize, _kind: Kind, _text: &str, _whole: bool) -> Option<Sheet> {
        None
    }

    /// What the person may change, as it was written: its place among all, its name and its ends.
    pub fn free(&self) -> impl Iterator<Item = (usize, &str, &Number)> {
        std::iter::empty()
    }

    pub fn is_free(&self, _id: usize) -> bool {
        false
    }

    /// All of them, as they are when the free ones are these.
    pub fn reckon(&self, _given: impl Fn(usize) -> Option<f64>) -> Vec<f64> {
        vec![]
    }

    pub fn says(&self, _id: usize, _now: &[f64]) -> String {
        String::new()
    }

    pub fn back(&self, _now: &[f64]) -> Back {
        Back::default()
    }

    pub fn hears(&self, _back: &Back) -> Option<Vec<(usize, f64)>> {
        None
    }
}
