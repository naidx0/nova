//! What proves work on code, in one line at its end: the tests, what was measured before and after, and the lines. The tests stand
//! here first, and what they ask for comes next.

use nova_model::{Ms, proof::Measured};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proof {
    pub tests: Option<Tests>,
    /// The largest change first. Whether more or less is better, Nova does not know.
    pub numbers: Vec<Measured>,
    pub added: u32,
    pub removed: u32,
    pub files: usize,
    pub open: Option<Shows>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Something failed, and nothing put it right.
    Failed,
    /// The tests ran after the last change, and all is well.
    Passed,
    /// A file of code changed after they ran, so they prove nothing of it.
    Changed,
    /// They were cut off, or run on behind the turn.
    Unended,
    /// They ran, and what stands after them hides how they ended.
    Unsaid,
    /// Code changed, and none ran.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tests {
    pub is: Stand,
    pub says: String,
}

impl Tests {
    /// Some ran, and a press shows more of that.
    pub fn opens(&self) -> bool {
        self.is != Stand::Never
    }
}

/// The one of the three that is open. One is at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    Tests(Ran),
    Numbers,
    /// The largest change first, and how many more files there are.
    Lines(Vec<Changed>, usize),
}

/// A run of the tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ran {
    pub command: String,
    pub took: Option<Ms>,
    /// By their names, where the output says them.
    pub failed: Vec<String>,
    /// These failed before, and pass now.
    pub mended: Vec<String>,
    /// Of all others in one line.
    pub rest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// Its first change, each line with its sign. Empty where nobody says it.
    pub first: Vec<String>,
}
