//! What a person typed in a thread and did not send yet. The engine of the thread keeps it, one for each device, so that
//! it is there on the others too. It is private: no guest and no agent ever gets it.
//!
//! Nothing is lost without a press. Words that were typed apart from each other stay apart. Words that went on from
//! others say so, and those are gone then.

use crate::{ActId, DraftId, Ms, Rev, ThingId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Longer ones stay on the device where they are typed, in bytes.
pub const LONG: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub id: DraftId,
    pub rev: Rev,
    pub thing: ThingId,
    /// The device where it was typed, as the others call it.
    pub on: String,
    pub text: String,
    /// When it was typed.
    pub at: Ms,
}

/// The box of one device says something else than before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoDraft {
    pub thing: ThingId,
    /// The place of this device: `DraftId::of`.
    pub draft: DraftId,
    pub on: String,
    /// Nothing: it was sent, or taken out of the box.
    pub text: String,
    /// It stood there before. When it does not any more, it was taken or sent on another device meanwhile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    /// Those of other devices that are in these words now, or that these took the place of, as they were seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub over: Vec<(DraftId, Rev)>,
    /// The last act of this device about the same box. It has its answer, so nobody has to remember it any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<ActId>,
}

/// What becomes of the drafts of a thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Becomes {
    pub gone: Vec<DraftId>,
    pub put: Option<Draft>,
}

impl DraftId {
    /// `device`: what the window there calls itself, for life.
    pub fn of(thing: ThingId, device: Uuid) -> Self {
        Self(Uuid::new_v5(&thing.0, device.as_bytes()))
    }
}

/// These words were gone on with in those, or are the same.
pub fn begins(long: &str, short: &str) -> bool {
    long.trim().starts_with(short.trim())
}

impl DoDraft {
    /// `all`: the drafts of this thread. `said`: whether the person said these words there, perhaps with more behind them.
    pub fn does(&self, all: &[Draft], said: impl FnOnce() -> bool, at: Ms) -> Becomes {
        let over = |it: &&Draft| self.over.contains(&(it.id, it.rev));
        let mut gone: Vec<DraftId> = all.iter().filter(|it| it.id != self.draft).filter(over).map(|it| it.id).collect();
        let mine = all.iter().find(|it| it.id == self.draft);
        let left: Vec<&Draft> = all.iter().filter(|it| it.id != self.draft && !over(it)).collect();
        if self.text.trim().is_empty() {
            gone.extend(mine.map(|it| it.id));
            return Becomes { gone, put: None };
        }
        // Typed while the line was out, and gone on with elsewhere since: that has all of it.
        if mine.is_none() {
            let continued = self.again && left.iter().any(|it| begins(&it.text, &self.text));
            if continued || self.again && said() {
                return Becomes { gone, put: None };
            }
        }
        // The same words on two devices are not two.
        gone.extend(left.iter().filter(|it| it.text.trim() == self.text.trim()).map(|it| it.id));
        let same = mine.is_some_and(|it| it.text == self.text && it.on == self.on);
        let (id, thing, on, text) = (self.draft, self.thing, self.on.clone(), self.text.clone());
        Becomes { gone, put: (!same).then_some(Draft { id, rev: 0, thing, on, text, at }) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: Uuid = Uuid::from_u128(1);
    const PHONE: Uuid = Uuid::from_u128(2);

    /// The drafts of a thread, and what each device does to them.
    struct Typed {
        thing: ThingId,
        all: Vec<Draft>,
        said: Vec<&'static str>,
        rev: Rev,
    }

    impl Typed {
        fn new() -> Self {
            Self { thing: ThingId::new(), all: vec![], said: vec![], rev: 0 }
        }

        fn does(&mut self, device: Uuid, text: &str, again: bool, over: &[(DraftId, Rev)]) {
            let (thing, draft, on) = (self.thing, DraftId::of(self.thing, device), "Desk".into());
            let it = DoDraft { thing, draft, on, text: text.into(), again, over: over.to_vec(), last: None };
            let said = || self.said.iter().any(|said| begins(said, text));
            let becomes = it.does(&self.all, said, 1);
            self.rev += 1;
            self.all.retain(|it| !becomes.gone.contains(&it.id));
            if let Some(mut put) = becomes.put {
                put.rev = self.rev;
                self.all.retain(|it| it.id != put.id);
                self.all.push(put);
            }
        }

        fn seen(&self) -> Vec<(DraftId, Rev)> {
            self.all.iter().map(|it| (it.id, it.rev)).collect()
        }

        fn texts(&self) -> Vec<&str> {
            self.all.iter().map(|it| it.text.as_str()).collect()
        }
    }

    #[test]
    fn what_goes_on_from_the_words_of_another_device_takes_their_place() {
        let mut all = Typed::new();
        all.does(DESK, "Half a", false, &[]);
        let seen = all.seen();
        all.does(PHONE, "Half a sentence", false, &seen);
        assert_eq!(all.texts(), ["Half a sentence"]);
        // The desk was away and had typed on a little. That is in there already.
        all.does(DESK, "Half a sen", true, &[]);
        assert_eq!(all.texts(), ["Half a sentence"]);
        all.does(DESK, "Half a loaf", true, &[]);
        assert_eq!(all.texts(), ["Half a sentence", "Half a loaf"], "and this is not");
    }

    #[test]
    fn what_was_typed_apart_stays_apart_until_a_press() {
        let mut all = Typed::new();
        all.does(DESK, "At the desk", false, &[]);
        let seen = all.seen();
        all.does(DESK, "At the desk, more", true, &[]);
        all.does(PHONE, "On the phone", false, &seen);
        assert_eq!(all.texts(), ["At the desk, more", "On the phone"], "the phone did not see the last words");
        let seen = [all.seen()[0]];
        all.does(PHONE, "On the phone", true, &seen);
        assert_eq!(all.texts(), ["On the phone"], "left");
    }

    #[test]
    fn what_was_sent_does_not_come_back_from_a_device_that_slept() {
        let mut all = Typed::new();
        all.does(DESK, "Half a", false, &[]);
        let seen = all.seen();
        all.does(PHONE, "", false, &seen);
        all.said.push("Half a sentence, whole");
        assert_eq!(all.texts(), [""; 0]);
        all.does(DESK, "Half a sentence", true, &[]);
        assert_eq!(all.texts(), [""; 0]);
        all.does(DESK, "Half a loaf", true, &[]);
        assert_eq!(all.texts(), ["Half a loaf"], "nobody ever sent that");
    }

    #[test]
    fn the_same_words_are_not_two() {
        let mut all = Typed::new();
        all.does(DESK, "Yes", false, &[]);
        all.does(PHONE, "Yes ", false, &[]);
        assert_eq!(all.texts(), ["Yes "]);
    }
}
