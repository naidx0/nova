//! One workspace across computers: what works at this one, what works as long as another one of the person is on, and what
//! needs a sign-in here. Not told apart yet.

use crate::Desk;
use crate::connected::{Connected, Row, Stands};
use nova_model::{AgentInfo, ServerId};

/// The three groups, in the order in which they stand.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Where {
    Here,
    There,
    SignIn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    pub at: Where,
    pub needs: Option<usize>,
    pub good: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Plugged {
    pub name: String,
    pub place: Place,
}

const HERE: Place = Place { at: Where::Here, needs: None, good: true };

pub fn several(d: &Desk) -> bool {
    d.own_computers().len() > 1
}

pub(crate) fn folded(_: &Desk, _: Row) -> bool {
    false
}

pub fn others_in(_: &Desk, _: Row) -> Vec<(usize, ServerId)> {
    vec![]
}

pub(crate) fn has_row(_: &Desk, _: Row) -> bool {
    false
}

pub(crate) fn theirs(_: &Desk) -> Vec<Row> {
    vec![]
}

pub fn their(d: &Desk, computer: usize, at: usize) -> Option<&AgentInfo> {
    d.agents_at(computer)?.get(at)
}

pub(crate) fn place(_: &Desk, _: Row, _: Option<Place>) -> Place {
    HERE
}

pub fn plugins(d: &Desk) -> Vec<Plugged> {
    d.plugins.iter().map(|it| Plugged { name: it.name.clone(), place: HERE }).collect()
}

pub(crate) fn says(_: &Connected, _: &Desk, _: Row, _: Place, own: Stands) -> Stands {
    own
}

pub fn wrong_here(_: &Connected, _: &Desk, _: Row) -> Option<Stands> {
    None
}
