//! Several sign-ins of the person at one agent, each in a folder of its own that the maker's program keeps. The first is the
//! one that this program has anyway. Nova knows their names and what the program says of itself, never what lies in there.

use crate::Pick;
use serde::{Deserialize, Serialize};

/// Letters of what a person calls one.
pub const ACCOUNT_LETTERS: usize = 40;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Empty for the first.
    #[serde(default)]
    pub id: String,
    /// As the person calls it. No address: Nova does not ask whose it is.
    pub name: String,
    /// What its program says. Nothing until it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// The commands of its own program, typed in a terminal, that sign in to this one and out of it.
    pub sign_in: String,
    pub sign_out: String,
}

/// All of them for one agent. An engine that says nothing of it, or an agent that cannot, has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounts {
    /// The first one first, then in the order they came.
    pub all: Vec<Account>,
    /// The id of the one that every run begins with. Only a press of the person changes it.
    #[serde(default)]
    pub uses: String,
    /// The one to come, with its command. It is there from `DoAccount::New` on.
    pub next: Account,
}

impl Accounts {
    pub fn get(&self, id: &str) -> Option<&Account> {
        self.all.iter().find(|it| it.id == id)
    }

    /// What the person calls it. Nothing for an only one that has no name yet.
    pub fn called(&self, id: &str) -> Option<&str> {
        self.get(id).map(|it| &*it.name).filter(|name| self.several() || *name != unnamed(id))
    }

    /// There is something to choose.
    pub fn several(&self) -> bool {
        self.all.len() > 1
    }
}

/// Why the only account of an agent stays where it is.
pub const KEPT_ACCOUNT: &str = "A session is using this account. Stop it, or wait until it's done.";
/// The same in the terminal that was to sign out. A window of every version looks for these words there.
pub const KEEPS_ACCOUNT: &str = "A session works with this account. Stop it, or wait until it is done.";

/// `agent` is what `Pick::agent` holds, `account` the id. Only the owner does any of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoAccount {
    /// Also of one that is there: its folder is, when its sign-in begins.
    New {
        agent: String,
        account: String,
    },
    Name {
        agent: String,
        account: String,
        name: String,
    },
    /// From the next message on. What runs ends with the one it has.
    Use {
        agent: String,
        account: String,
    },
    /// Nova forgets it, and its folder stays. A window offers it once nobody is signed in there. One in use stays.
    Remove {
        agent: String,
        account: String,
    },
    /// The person signs out of the only one that this agent can have. What was said of it, and of its plan, counts no more,
    /// and programs that rest let go of it.
    SignsOut {
        agent: String,
    },
    /// Each time its plan is used up this other agent goes on, with the model that the person used last there. Nothing: it
    /// waits, and nobody goes on by itself.
    Then {
        agent: String,
        to: Option<Pick>,
    },
}

impl DoAccount {
    pub fn agent(&self) -> &str {
        let (Self::New { agent, .. }
        | Self::Name { agent, .. }
        | Self::Use { agent, .. }
        | Self::Remove { agent, .. }
        | Self::Then { agent, .. }
        | Self::SignsOut { agent }) = self;
        agent
    }
}

/// Until the person says how they call it.
pub fn unnamed(id: &str) -> String {
    format!("Account {}", if id.is_empty() { "1" } else { id })
}

/// Below the folder of the engine, for each but the first.
pub fn account_folder(agent: &str, id: &str) -> String {
    format!("accounts/{agent}-{id}")
}

/// How a run, a plan or a limit names the agent with the account: `claude`, or `claude@2`.
pub fn account_key(agent: &str, id: &str) -> String {
    if id.is_empty() { agent.into() } else { format!("{agent}@{id}") }
}

/// An agent that Nova ran once and does not run any more, as people call it. Sessions of it stay.
pub fn gone(agent: &str) -> Option<&'static str> {
    (of_account(agent).0 == "gemini").then_some("Gemini CLI")
}

pub fn no_longer(label: &str) -> String {
    format!("Nova no longer supports {label}. Choose another agent.")
}

/// The agent, and the id of the account.
pub fn of_account(key: &str) -> (&str, &str) {
    let number = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    key.rsplit_once('@').filter(|(agent, id)| !agent.is_empty() && number(id)).unwrap_or((key, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its words for the person are in `acts`: a link never breaks off over it.
    #[test]
    fn what_a_later_version_does_with_an_account_reads_as_something_unknown() {
        for later in [r#"{"account":{"lends":{"agent":"codex"}}}"#, r#"{"account":{"signs_out":{"who":"codex"}}}"#] {
            assert!(matches!(serde_json::from_str(later), Ok(crate::Act::Unknown(_))), "{later}");
        }
        let act = crate::Act::Account(DoAccount::SignsOut { agent: "codex".into() });
        assert_eq!(serde_json::to_string(&act).unwrap(), r#"{"account":{"signs_out":{"agent":"codex"}}}"#);
    }

    #[test]
    fn an_agent_with_a_sign_in_its_name_is_no_account() {
        for (key, is) in [
            ("claude", ("claude", "")),
            ("claude@2", ("claude", "2")),
            ("me@home", ("me@home", "")),
            ("@2", ("@2", "")),
        ] {
            assert_eq!(of_account(key), is);
        }
        assert_eq!(account_key("codex", ""), "codex");
        assert_eq!(of_account(&account_key("codex", "12")), ("codex", "12"));
    }
}
