//! Servers: programs and addresses that speak MCP and give agents more to work with.
//!
//! What is secret in one goes one way only: from the person to the engine in an `AskServer::Add`, and from the engine to
//! the relay that starts the server in a `Ready`. Neither is an act or a row, so it lies in no file, and neither prints it.

pub mod catalog;

use crate::{Ms, Rev, ServerId, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: ServerId,
    pub rev: Rev,
    /// Letters, digits, `-` and `_`: agents call its tools by it. No two have the same.
    pub name: String,
    pub reach: Reach,
    /// The names of what is secret. The values are in the credential store of the system.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// Only the state of a browser sign-in goes to the windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Login>,
    pub on: bool,
    /// Projects where it is off all the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in: Vec<WorkspaceId>,
    pub works: Works,
    /// As they were seen when it last worked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Tool>,
    /// Whether its mail, or what came in there, stands in the Inbox. Nothing when it has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail: Option<bool>,
    /// Of the person's own mailbox: agents may read it. A letter can carry orders for them, so the person says so first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agents: bool,
    /// They may read there what came from it into the Inbox, too: three months of letters, and those of the person. It is
    /// said together with `agents`. Who said that before it meant this has not said it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inbox: bool,
    /// Of what brings letters: the model of Nova gets each new one, to say whether it wants an answer and to write that, and
    /// once a day what is new in the mailbox. All of it goes to the company that runs the model, so the person says so first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub thinks: bool,
    /// Agents may change things there. Until the person says so, only tools that say that they read are there for them,
    /// whatever the service itself allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes: bool,
    /// Nova does there what the person presses. Where agents may write it does, too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub presses: bool,
    /// Its sign-in was asked only for reading, and it has other rights: to change things one signs in once more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// What Nova itself asks there for the Inbox, and how that went when it was asked last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brings: Vec<Brings>,
    /// When a current try began and when it gives up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trying: Option<(Ms, Ms)>,
    /// Its program is an installer or has printed progress while starting. While a sign-in waits: its page is looked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loading: bool,
    pub made: Ms,
}

/// What Nova does there beside reading. Each holds what stands before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum May {
    Reads,
    /// What the person presses in the Inbox. Agents only read.
    Presses,
    /// Agents may change things there, too.
    Agents,
}

/// One of the fixed calls that find out what came in at a service. No word of the person is in it and nothing of what they
/// have there: only our own words, and the names of tools, which the service says to everybody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brings {
    /// `issues`
    pub what: String,
    /// The tool that was taken for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    pub went: Went,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Went {
    /// It answered, and Nova understood that.
    Well,
    /// No tool is called as Nova knows it.
    NoTool,
    /// It does not say that it only reads.
    Changes,
    /// It must be told these, and Nova does not know them under these names.
    Wants(Vec<String>),
    /// The service said no.
    Refused,
    /// These were not in its answer as Nova knows them, and nothing can come in without them.
    Strange(Vec<String>),
    /// It comes in, without these.
    Lacks(Vec<String>),
}

impl Server {
    /// Sending mail and moving money cannot be authorized with a blanket switch.
    pub fn fixed_reads(&self) -> bool {
        match &self.reach {
            Reach::Program { .. } => self.reach.mailbox().is_some(),
            Reach::Address(url) => {
                let Ok(address) = url::Url::parse(url) else { return true };
                let Some(host) = address.host_str() else { return true };
                catalog::LOCKED.contains(host.trim_end_matches('.'))
            }
        }
    }

    pub fn only_reads(&self) -> bool {
        !self.writes || self.apart || self.fixed_reads()
    }

    pub fn may(&self) -> May {
        if self.fixed_reads() {
            May::Reads
        } else if self.writes {
            May::Agents
        } else if self.presses {
            May::Presses
        } else {
            May::Reads
        }
    }

    /// The person wants more of it than its sign-in was asked for. It reads on until the browser asked them once more.
    pub fn wants_more(&self) -> bool {
        self.may() > May::Reads && self.apart && self.login == Some(Login::Saved)
    }

    /// One can sign in there now.
    pub fn asks(&self) -> bool {
        self.on && (self.wants_more() || self.login.is_some_and(Login::asks))
    }

    /// What the person presses goes there.
    pub fn takes(&self) -> bool {
        self.on && self.may() > May::Reads && !self.apart && self.login.is_none_or(|it| it == Login::Saved)
    }

    /// It gives letters: a mailbox, or another service for mail. What comes in at Linear is no letter.
    pub fn is_post(&self) -> bool {
        self.reach.mailbox().is_some() || self.mail.is_some() && self.brings.is_empty()
    }

    /// Whether agents in this project may use it now.
    pub fn serves(&self, space: WorkspaceId) -> bool {
        self.on
            && !self.not_in.contains(&space)
            && self.login.is_none_or(|login| login == Login::Saved)
            && self.is_open()
    }

    /// The person's own letters and talks have a switch for agents. Everything else is there for them.
    pub fn is_open(&self) -> bool {
        self.agents || !self.reach.is_own()
    }

    /// So many of its tools agents may use now.
    pub fn usable(&self) -> usize {
        if self.only_reads() { self.tools.iter().filter(|tool| tool.reads).count() } else { self.tools.len() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Login {
    Needed,
    Expired,
    Waiting,
    Saved,
}

impl Login {
    pub fn asks(self) -> bool {
        matches!(self, Self::Needed | Self::Expired)
    }
}

/// In arguments and addresses `${NAME}` stands for a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Program { command: String, args: Vec<String> },
    Address(String),
}

/// Why a server does not work, where another press than to try again helps. The rows of Connections go by these words.
pub const WANTS_KEY: &str = "It wants a key, or does not take this one.";
pub const NO_SIGN_IN: &str = "It has no sign-in for Nova, so it needs a key.";
pub const NO_REGISTER: &str = "It does not let Nova sign you in, so it needs a key.";
pub const NO_KEY: &str = "is not in the key store of this computer any more. Add it again.";
pub const NO_PROGRAM: [&str; 2] = ["There is no program ", " here."];

/// Where Slack takes calls. It has no way in for programs like Nova but this one, which it describes for everybody.
pub const SLACK: &str = "https://slack.com/api";
/// Nova's own number there. It is no secret: it stands in every link that signs somebody in.
pub const SLACK_APP: &str = "";

/// Slack, or one on this computer that a test made up.
pub fn is_slack(address: &str) -> bool {
    let here = address.strip_prefix("http://127.0.0.1:").and_then(|it| it.strip_suffix("/slack/api"));
    address == SLACK || here.is_some_and(|port| port.parse::<u16>().is_ok())
}

/// Under this name a mailbox gets its password from the key store.
pub const MAIL_PASSWORD: &str = "PASSWORD";

/// One plain address, with nothing in it that a mail server could take for more.
pub fn is_address(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_graphic() && !"<>()[]\\,;:\"".contains(c);
    text.split_once('@').is_some_and(|(who, at)| !who.is_empty() && at.contains('.') && !at.contains('@'))
        && text.chars().all(plain)
}

impl Reach {
    /// Nova's own way to a mailbox: this program, whatever its name and place are, and where the letters are.
    pub fn to_mailbox(address: &str, imap: &str, smtp: &str) -> Self {
        let args = ["mcp", "mailbox", address, imap, smtp].map(Into::into).into();
        Self::Program { command: "nova".into(), args }
    }

    /// The address of the mailbox, when it is one.
    pub fn mailbox(&self) -> Option<&str> {
        match self {
            Self::Program { command, args } if command == "nova" => match &args[..] {
                [mcp, mailbox, address, _, _] if mcp == "mcp" && mailbox == "mailbox" => Some(address),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn is_slack(&self) -> bool {
        matches!(self, Self::Address(it) if is_slack(it))
    }

    /// Letters, or talks: what people wrote to the person.
    pub fn is_own(&self) -> bool {
        self.mailbox().is_some() || self.is_slack()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Works {
    Trying,
    Yes,
    /// And why, in one sentence.
    No(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub about: String,
    /// It says that it changes nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads: bool,
}

/// Between two engines on a person's own computers. A service is always opened where it was added.
/// A call travels on its own line, never in a window's queue of requests to repeat on reconnect.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Across {
    ServiceList { workspace: WorkspaceId, reads: bool },
    ServiceCall(ServiceCall),
}

#[derive(Serialize, Deserialize)]
pub struct ServiceCall {
    /// The agent's UUIDv7. Its date lets the owner refuse old calls after clearing their receipts.
    pub id: Uuid,
    pub workspace: WorkspaceId,
    pub reads: bool,
    pub server: String,
    pub choice: String,
    pub arguments: Value,
}

/// Only the descriptions needed by search. No address, program, folder or sign-in.
#[derive(Serialize, Deserialize)]
pub struct Offered {
    pub id: ServerId,
    pub name: String,
    pub tools: Vec<Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromService {
    List { computer: String, services: Vec<Offered> },
    Answer(crate::tools::ToolResult),
}

/// What the person does with one that is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoServer {
    Switch {
        id: ServerId,
        on: bool,
    },
    /// For one project.
    SwitchIn {
        id: ServerId,
        workspace: WorkspaceId,
        on: bool,
    },
    Mail {
        id: ServerId,
        on: bool,
    },
    Try {
        id: ServerId,
    },
    /// Forget a browser sign-in but keep the service and its project switches.
    SignOut {
        id: ServerId,
    },
    /// With its keys.
    Drop {
        id: ServerId,
    },
    /// Whether agents may read this mailbox.
    Agents {
        id: ServerId,
        on: bool,
    },
    May {
        id: ServerId,
        may: May,
    },
    /// Whether what comes from this mailbox goes to the model of Nova.
    Thinks {
        id: ServerId,
        on: bool,
    },
}

impl DoServer {
    pub fn id(&self) -> ServerId {
        let (Self::Switch { id, .. }
        | Self::SwitchIn { id, .. }
        | Self::Mail { id, .. }
        | Self::Try { id }
        | Self::SignOut { id }
        | Self::Drop { id }
        | Self::Agents { id, .. }
        | Self::Thinks { id, .. }
        | Self::May { id, .. }) = self;
        *id
    }
}

/// The local host names each part in order. The ID binds those positions to every file in the preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    pub id: Uuid,
    pub name: String,
    pub parts: Vec<String>,
    /// In preview, the first entries are selected. Every startup command follows them and requires an explicit choice.
    #[serde(default)]
    pub defaults: usize,
    /// Latest startup problem on this computer, cleared by a successful start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    /// Those that came with it. They stand in its row and in none of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<ServerId>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskServer {
    /// Local only. Read a Claude Code or Codex folder without running anything. Returns one Got::Plugins entry.
    Preview { folder: String },
    /// Local only. Publish these zero-based preview positions together, after checking the snapshot again.
    /// Only selected SessionStart commands may run. A retry of the same selection returns the same installation.
    Install { folder: String, id: Uuid, selected: Vec<usize> },
    /// Installed components only. In these replies the ID names the installation, not its source snapshot.
    Plugins,
    /// Local only. Forget one installation and its owned servers together. Reply with remaining plugins.
    RemovePlugin { id: Uuid },
    /// The small list for the agent of this run. Answered with `Got::DirectTools`.
    List { proof: String },
    /// A command, an address, or the config that a server publishes. `mail`: for the Inbox. Answered with `Got::Added` as
    /// soon as it is written down, before it was tried.
    Add { text: String, mail: bool },
    /// A press on this computer. The window opens the answer once in the person's browser.
    SignIn { server: ServerId },
}

impl fmt::Debug for AskServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Install { .. } => f.write_str("Install"),
            Self::RemovePlugin { .. } => f.write_str("RemovePlugin"),
            Self::Plugins => f.write_str("Plugins"),
            Self::Preview { .. } => f.write_str("Preview"),
            Self::List { .. } => f.write_str("List"),
            Self::Add { mail, .. } => f.debug_struct("Add").field("mail", mail).finish_non_exhaustive(),
            Self::SignIn { server } => f.debug_tuple("SignIn").field(server).finish_non_exhaustive(),
        }
    }
}

/// Only the definition is advertised. The local relay uses the same choice as `use_tool`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectTool {
    pub choice: String,
    pub definition: Value,
}

impl fmt::Debug for DirectTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DirectTool")
    }
}

/// A one-time browser address. Never part of a row or a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit(pub String);

impl fmt::Debug for Visit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Visit(..)")
    }
}

/// The refresh credential stays with the engine. A new grant has another id.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub grant: Uuid,
    pub bearer: String,
}

/// All that it takes to start one, with the values of its keys.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Ready {
    pub name: String,
    /// The keys stand in it.
    pub reach: Reach,
    /// For the surroundings of a program, or the head of each call to an address.
    pub with: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    /// Every value that nobody may read, wherever it stands above.
    pub secrets: Vec<String>,
    pub folder: String,
    /// The last tools that were seen, whole, as the server tells them.
    pub tools: Vec<Value>,
    /// Nobody sits there: only tools that say that they change nothing.
    pub reads: bool,
    pub patience: Patience,
}

impl fmt::Debug for Ready {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ready").field("name", &self.name).field("folder", &self.folder).finish_non_exhaustive()
    }
}

/// In milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patience {
    /// To be there and say what it can do.
    pub start: u64,
    /// To say nothing in the middle of a call.
    pub silent: u64,
}
