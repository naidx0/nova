//! A computer leaves: what this computer keeps about the person's other computers as links end, in one pure step
//! ([`step`]), with no store, network or lock. [`super::devices`] calls it and does the effects; `leave/model.rs`
//! walks every order of events of two computers through it.

use super::devices::Rejoin;
use seq_peer::id::KeyId;

/// The most computers kept as removed here.
pub(crate) const MAX_REMOVED: usize = 256;

/// What this computer keeps about removals. Stored with the device list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Leave {
    /// The computers the person removed here (Remove, or starting again without one), oldest first, so the account
    /// never links one again on its own, even after the circle that kept the removal is gone. One leaves when it is
    /// linked again, which only the person does.
    pub removed: Vec<KeyId>,
    /// The computers that removed this one, by the name this one knew each by: each keeps its row, saying the link
    /// ended there, until Remove here or a new link with it.
    pub ended: Vec<(KeyId, String)>,
    /// Removed by another computer, how this one stands with linking by the account; none once it is linked again.
    pub again: Option<Rejoin>,
}

/// What happens to [`Leave`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person removed this linked computer here, and the circle took it.
    Removed(KeyId),
    /// That computer removed this one (its name as known here; `key` is this computer's own when none is named).
    EndedThere(KeyId, String),
    /// The device list as it now is: `computers` are linked as the person's computers, `all` every link; `me` is
    /// this computer.
    Links {
        computers: Vec<KeyId>,
        all: Vec<KeyId>,
        me: KeyId,
    },
    /// The person said yes to this computer on another one: its removal here is let go.
    LetGo(KeyId),
    /// Remove on the row of a computer that removed this one: the row goes.
    Dismiss(KeyId),
    /// How this computer now stands with linking again by the account.
    Rejoin(Rejoin),
}

/// What the caller of [`step`] does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    /// The account forgets these computers' removals (they are linked again).
    ForgetRemovals(Vec<KeyId>),
}

/// [`Leave`]'s one transition.
pub(crate) fn step(l: &Leave, event: Event) -> (Leave, Vec<Effect>) {
    let mut next = l.clone();
    let mut effects = Vec::new();
    match event {
        Event::Removed(k) => {
            next.removed.retain(|x| *x != k);
            next.removed.push(k);
            let over = next.removed.len().saturating_sub(MAX_REMOVED);
            next.removed.drain(..over);
        }
        Event::EndedThere(by, name) => {
            next.ended.retain(|(k, _)| *k != by);
            next.ended.push((by, name));
            next.again = Some(Rejoin::Out);
        }
        Event::Links { computers, all, me } => {
            // A removed computer linked here again as one of the person's computers (only the person's yes does it)
            // is no longer removed; one linked as a server over SSH still is.
            let (back, still): (Vec<KeyId>, Vec<KeyId>) =
                next.removed.iter().partition(|k| computers.contains(k));
            next.removed = still;
            if !back.is_empty() {
                effects.push(Effect::ForgetRemovals(back));
            }
            next.ended.retain(|(k, _)| !all.contains(k));
            // Only a link with another of the person's computers ends it; a server linked over SSH is no such link.
            if !computers.is_empty() {
                next.again = None;
                // The row of a removal that named no computer is under this computer's own key.
                next.ended.retain(|(k, _)| *k != me);
            }
        }
        Event::LetGo(k) => next.removed.retain(|x| *x != k),
        Event::Dismiss(k) => next.ended.retain(|(x, _)| *x != k),
        Event::Rejoin(r) => next.again = Some(r),
    }
    (next, effects)
}

#[cfg(test)]
mod model;
