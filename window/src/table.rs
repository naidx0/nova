//! What one can take, where one can let it go, and what happens there: one table, and whatever is pulled asks here. One rule
//! holds for all of it: a row takes, and a head sorts. What is not in it goes back to where it was. Nothing in it sends, opens
//! or runs what came from outside.

use std::rc::Rc;

use nova_desk::notice::About;
use stencil_math::Vec2;
use stencil_ui::{Document, NodeId};

use crate::gives::{Below, Over, Parcel, To};
use crate::nova::Nova;

/// Whatever is given by hand. To build the next one: say what it is (`sign`, `name`), where it may go and what one reads there
/// (`over`), and put it there (`lands`, with `Nova::tell_back` for its way back), then hand it to `moving::taken` where it is
/// pressed: the hand, the light, Escape, the list at the edge and the way home come with that. A place of one's own is any
/// element with the class `takes` and an id: it comes as `Below::Place`.
pub trait Taken {
    fn sign(&self, doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId;
    fn name(&self) -> String;
    /// More than one lie in the hand as a pile.
    fn many(&self) -> usize {
        1
    }
    /// What would happen over this. Nothing: nobody takes it there. `was`: what it was over until now.
    fn over(&self, nova: &Nova, at: &Below, was: Option<&Over>) -> Option<Over>;
    /// It was let go there, with its plate here. False when nobody takes it any more: it goes home.
    fn lands(self: Rc<Self>, nova: &mut Nova, to: To, plate: Vec2) -> bool;
    /// The same for another window of Nova, which has a desk of its own. Nothing: it stays in this one.
    fn parcel(&self) -> Option<Parcel> {
        None
    }
    /// This line of the Inbox is it, or in it.
    fn is(&self, _: About) -> bool {
        false
    }
}

/// What is in the hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A letter, a ticket, a question of an agent, or several of them.
    Letter,
    Session,
    /// Or a file, or a terminal: what stands beside a session.
    Page,
}

/// What is under the hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A session in the list.
    Row,
    /// In the list, where nothing stands. The plus begins something new, too.
    Empty,
    /// The box of a talk, and all of the talk over it.
    Box,
    Tabs,
    /// The left or the right side of a pane.
    Side,
    /// The head of a group.
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// It lies in the box, and nothing is sent.
    Gives,
    /// A new session with it in its box.
    Begins,
    /// It stands there as a tab.
    Tab,
    Beside,
    /// It goes into that group. On an empty place that is Default.
    Sorts,
}

pub fn does(what: What, place: Place) -> Does {
    use Does::*;
    match (what, place) {
        (_, Place::Row | Place::Box) => Gives,
        (_, Place::Tabs) => Tab,
        (_, Place::Side) => Beside,
        (What::Session, Place::Empty | Place::Group) => Sorts,
        (What::Letter | What::Page, Place::Empty | Place::Group) => Begins,
    }
}

#[cfg(test)]
pub mod tests;
