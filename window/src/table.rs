//! What one can take, where one can let it go, and what happens there: one table, and whatever is pulled asks here. One rule
//! holds for all of it: a row takes, and a head sorts. What is not in it goes back to where it was. Nothing in it sends, opens
//! or runs what came from outside.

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
mod tests;
