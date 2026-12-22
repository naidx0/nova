//! What the window shows that the shared model does not carry yet: single calls, pace, tokens and when a turn began.
//! When `nova-model` has them, [`News`] becomes its `Event` and this file goes.

use nova_model::{Event, Id};

/// The kinds of work, each with a colour of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Think,
    Read,
    Edit,
    Run,
}

/// One tool call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub kind: Kind,
    /// What it is doing while it runs: "Reading".
    pub doing: String,
    /// A file, a command, a page.
    pub target: String,
    pub result: String,
    /// Since the turn began.
    pub at_ms: u64,
    /// `None` while it runs.
    pub took_ms: Option<u64>,
}

/// What a turn has used so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub read: u64,
    pub written: u64,
    /// In dollars; `None` when a plan pays for it.
    pub cost: Option<f64>,
}

/// How full the model's memory is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    /// 0 to 1.
    pub used: f32,
    /// In tokens, when the model says so.
    pub limit: Option<u64>,
    /// What fills it, in tokens.
    pub parts: Vec<(String, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Event(Event),
    /// The calls of the `Work` block at `at`.
    Calls {
        session: Id,
        at: usize,
        list: Vec<Call>,
    },
    /// How fast words or output come back right now, 0 to 1, and for what.
    Pace {
        session: Id,
        kind: Kind,
        rate: f32,
    },
    Usage {
        session: Id,
        usage: Usage,
    },
    Memory {
        session: Id,
        memory: Memory,
    },
    /// A turn began, at this time of day.
    Turn {
        session: Id,
        began_ms: i64,
    },
}

impl From<Event> for News {
    fn from(event: Event) -> Self {
        Self::Event(event)
    }
}
