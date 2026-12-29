//! What Nova puts along with the words of a person: what they point at beside the talk, or what became of what the agent
//! proposed. It goes among the files of the message, so the bubble keeps the words that were typed, and the engine tells the
//! agent.

use serde::{Deserialize, Serialize};

use crate::ThingId;

/// Among the files of a message, with an `Along` behind it.
pub const ALONG: &str = "nova:along/";
/// In a box, before the message goes: something of the Inbox, with a `Letter` behind it.
pub const LETTER: &str = "nova:letter/";
/// So many shapes are lit again by a press on it.
pub const SHAPES: usize = 64;

/// The person sees it at the box before it goes, and one press takes it away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Along {
    /// The drawing it is about. Nothing real when it is a letter.
    pub from: ThingId,
    /// "2 shapes".
    pub says: String,
    /// The same for the agent, word by word as it hears it.
    pub tells: String,
    /// The person points at it. What they pointed at before does not count any more.
    #[serde(default)]
    pub points: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<String>,
    /// These are frames, and the agent works on nothing else until the person points at something else.
    #[serde(default)]
    pub only: bool,
    /// It came from the Inbox, and `tells` has the words of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter: Option<Box<Letter>>,
}

/// Something of the Inbox that lies in a box. Only where it is and what stands on it, no words of it: those are looked up
/// when the message goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    /// What it is, by the name that the window has for it. The same thing twice is one.
    pub about: String,
    pub says: String,
    /// The key of its source, for the sign.
    pub feed: String,
    /// From whom it is and about what, as the agent hears it. It counts when the list shows it no longer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
}

impl Letter {
    pub fn file(&self) -> String {
        format!("{LETTER}{}", serde_json::to_string(self).unwrap_or_default())
    }

    pub fn of(file: &str) -> Option<Self> {
        serde_json::from_str(file.strip_prefix(LETTER)?).ok()
    }
}

impl Along {
    pub fn file(&self) -> String {
        format!("{ALONG}{}", serde_json::to_string(self).unwrap_or_default())
    }

    pub fn of(file: &str) -> Option<Self> {
        serde_json::from_str(file.strip_prefix(ALONG)?).ok()
    }

    /// All of the drawing is meant again.
    pub fn lifts(&self, name: &str) -> Self {
        Self {
            says: "All of the drawing".into(),
            tells: format!("The limit to {} is gone: you may work on all of the drawing \"{name}\" again.", self.says),
            points: true,
            shapes: vec![],
            only: false,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_along_is_found_again_among_the_files() {
        let it = Along {
            from: ThingId::new(),
            says: "Frame A/B".into(),
            tells: "This is about the frame \"A/B\".".into(),
            points: true,
            shapes: vec!["one".into()],
            only: true,
            letter: None,
        };
        assert_eq!(Along::of(&it.file()), Some(it.clone()));
        let lifted = it.lifts("Shop");
        assert!(lifted.points && !lifted.only && lifted.shapes.is_empty() && lifted.tells.contains("Frame A/B"));
        assert_eq!(
            [Along::of("nova:along/none"), Along::of("/along/x"), Along::of("nova:tool/canvas")],
            [None, None, None]
        );
    }
}
