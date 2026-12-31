//! One computer of a person tells another of theirs to bring itself to the newest Nova, or asks how far it is.
//!
//! It names no version and no address: the other one does what it does by itself, with the list that is signed for it. It is
//! said instead of `Hello`, on a line of its own, and like `MakeRoom` every version from now on must understand it, whatever
//! `PROTOCOL` says. An engine from before that ends the line.

use crate::Host;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newest {
    /// The person pressed it. Else somebody only asks how far it is. Said again, it does nothing twice.
    #[serde(rename = "newest")]
    pub begins: bool,
    /// The person knows what is cut off by it.
    #[serde(default)]
    pub now: bool,
}

/// The answers, each time something is different, until the line ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HowFar {
    /// Who says it, with the version that runs there now.
    pub host: Host,
    pub far: HowNew,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum HowNew {
    /// Nobody has pressed anything there, and nothing went wrong.
    Rests,
    Looks,
    Getting {
        version: String,
        percent: u8,
    },
    /// It is there, and work goes on that is not cut off. `sessions`: what works, by name.
    Waits {
        version: String,
        #[serde(default)]
        sessions: Vec<String>,
        #[serde(default)]
        terminals: u32,
    },
    /// The engine goes, and the new one starts. The line ends here.
    Changes {
        version: String,
    },
    /// A window is open there, and that one changes over.
    Opens {
        version: String,
    },
    /// It has the newest.
    Newest,
    /// That one did not open there, so the one that runs is the one from before.
    Bad {
        version: String,
    },
    /// That one cannot open the work there as things are. Nothing was stopped.
    Unread {
        version: String,
    },
    NoRoom,
    /// It does not reach the place where new versions lie.
    Away,
    Refused {
        why: String,
    },
    /// Its person turned updates off there.
    Off,
    /// This copy does not update itself.
    Cannot,
    /// What a newer version says there.
    #[serde(other)]
    Other,
}

impl HowNew {
    /// Nothing more comes by itself.
    pub fn is_over(&self) -> bool {
        !matches!(
            self,
            Self::Looks | Self::Getting { .. } | Self::Waits { .. } | Self::Changes { .. } | Self::Opens { .. }
        )
    }
}

/// The Nova of another computer beside the one here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    Same,
    Older,
    Newer,
}

/// The one answer to it. Numbers count as numbers, and one that cannot be read is older, never the same.
pub fn beside(theirs: &str, here: &str) -> Beside {
    let read =
        |it: &str| it.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>().filter(|it| it.len() == 3);
    match (read(theirs), read(here)) {
        (Some(theirs), Some(here)) if theirs > here => Beside::Newer,
        (Some(theirs), Some(here)) if theirs == here => Beside::Same,
        _ => Beside::Older,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_newer_by_its_numbers_and_never_the_same_when_it_cannot_be_read() {
        assert_eq!(beside("0.0.10", "0.0.9"), Beside::Newer);
        assert_eq!(beside("0.0.9", "0.0.10"), Beside::Older);
        assert_eq!(beside("0.0.9", "0.0.9"), Beside::Same);
        for odd in ["", "0.0", "0.0.9.1", "0.0.x", "next"] {
            assert_eq!(beside(odd, "0.0.9"), Beside::Older, "{odd}");
            assert_eq!(beside(odd, odd), Beside::Older, "{odd}");
        }
    }

    /// Two versions that never met speak it. So these words stay as they are.
    #[test]
    fn what_it_says_reads_in_every_version() {
        let press: Newest = serde_json::from_str(r#"{"newest":true,"later":1}"#).unwrap();
        assert_eq!(press, Newest { begins: true, now: false });
        assert_eq!(serde_json::to_string(&press).unwrap(), r#"{"newest":true,"now":false}"#);
        let far = |text: &str| serde_json::from_str::<HowNew>(text).unwrap();
        assert_eq!(
            far(r#"{"is":"getting","version":"0.0.9","percent":40}"#),
            HowNew::Getting { version: "0.0.9".into(), percent: 40 }
        );
        assert_eq!(
            far(r#"{"is":"waits","version":"0.0.9"}"#),
            HowNew::Waits { version: "0.0.9".into(), sessions: vec![], terminals: 0 }
        );
        assert_eq!(far(r#"{"is":"something new","version":"1.0.0"}"#), HowNew::Other);
        // It is no other first word, and none of those is this one.
        assert!(serde_json::from_str::<crate::MakeRoom>(r#"{"newest":true}"#).is_err());
        assert!(serde_json::from_str::<Newest>(r#"{"room":"nova","now":true}"#).is_err());
    }
}
