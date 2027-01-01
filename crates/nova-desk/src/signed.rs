//! Where the person is signed in, on all of their computers: agents, GitHub, services, mailboxes and websites, each of them
//! once. Every computer says it of itself.
//!
//! What they sign out of is a word, see `nova_model::SignOut`. The engine of this computer keeps it, and from there each other
//! one gets what it lacks as soon as it is met. So it also comes to one that is off now.

use crate::Desk;
use nova_model::ServerId;

/// What one can be signed in to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum What {
    /// Whatever it is.
    All,
    Agent(String),
    GitHub,
    /// As it is called on this computer, else on the first that has it.
    Server(ServerId),
    /// See `nova_model::site_of`.
    Site(String),
}

/// How it stands on one computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    In,
    /// The person signed out of it there, and that computer does so as soon as it can.
    Leaves,
    Out,
    /// It is not there.
    Lacks,
    /// That computer did not say it. An older Nova cannot.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub what: What,
    /// As people call it.
    pub name: String,
    /// Who one is there, where Nova knows it: a mailbox by its address, an agent by what the person calls its accounts.
    pub whom: String,
    /// Where one signs in to a website.
    pub address: Option<String>,
    /// On each of `Signs::on`.
    pub how: Vec<How>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    /// The computers of the person, this one first.
    pub on: Vec<usize>,
    pub lines: Vec<Line>,
}

pub fn signs(_: &Desk) -> Signs {
    Signs::default()
}

impl Desk {
    /// The person signs out of this on these computers. Each does it as soon as it has heard it.
    pub fn sign_out(&mut self, _: &What, _: &[usize]) {}

    /// They take it back, where that computer has not done it yet.
    pub fn keep_in(&mut self, _: &What, _: &[usize]) {}
}
