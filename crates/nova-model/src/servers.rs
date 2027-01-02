//! Servers: programs and addresses that speak MCP and give agents more to work with.
//!
//! What is secret in one goes one way only: from the person to the engine in an `AskServer::Add`, and from the engine to
//! the relay that starts the server in a `Ready`. Neither is an act or a row, so it lies in no file, and neither prints it.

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

impl Went {
    /// Something comes from there.
    pub fn reads(&self) -> bool {
        matches!(self, Self::Well | Self::Lacks(_))
    }
}

impl Server {
    /// What goes out of the person's own mailbox the person sends, in the Inbox. No agent does.
    pub fn only_reads(&self) -> bool {
        !self.writes || self.apart || self.reach.mailbox().is_some()
    }

    pub fn may(&self) -> May {
        if self.writes {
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

    /// The person wants it tried now. What went wrong before is not so until it is read again.
    pub fn is_tried_anew(&mut self) {
        (self.works, self.trying, self.loading) = (Works::Trying, None, false);
        if !self.brings.iter().all(|it| it.went.reads()) {
            self.brings.clear();
        }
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
        self.tools.iter().filter(|tool| tool.reads || self.writes).count()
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
pub const WANTS_KEY: &str = "The API key is missing or wasn't accepted.";
pub const NO_SIGN_IN: &str = "It doesn't support sign-in from Nova. Add an API key.";
pub const NO_REGISTER: &str = "It doesn't allow sign-in from Nova. Add an API key.";
pub const NO_KEY: &str = "is no longer saved on this computer. Add it again.";
/// The same of a mailbox.
pub const NO_PASSWORD: &str = "The password is no longer saved. Enter it again.";
pub const NO_PROGRAM: [&str; 2] = ["Program not found: ", "."];
/// The same from hosts that are older.
const KEY_BEFORE: [&str; 3] = [
    "It wants a key, or does not take this one.",
    "It has no sign-in for Nova, so it needs a key.",
    "It does not let Nova sign you in, so it needs a key.",
];
const NO_KEY_BEFORE: &str = "is not in the key store of this computer any more. Add it again.";
const NO_PASSWORD_BEFORE: &str = "Nova has no password for it any more.";
const NO_PROGRAM_BEFORE: [&str; 2] = ["There is no program ", " here."];

/// A key that is not there, or one that is not taken. To try once more with the same one gives the same answer.
pub fn lacks_key(why: &str) -> bool {
    why == WANTS_KEY || why == KEY_BEFORE[0] || why.ends_with(NO_KEY) || why.ends_with(NO_KEY_BEFORE)
}

/// The password of a mailbox is not there.
pub fn lacks_password(why: &str) -> bool {
    [NO_PASSWORD, NO_PASSWORD_BEFORE].contains(&why)
}

/// Only another key helps, also where there is no way to sign in.
pub fn wants_key(why: &str) -> bool {
    lacks_key(why) || [NO_SIGN_IN, NO_REGISTER].contains(&why) || KEY_BEFORE.contains(&why)
}

/// The program that a server is started with, when that is not here.
pub fn no_program(why: &str) -> Option<&str> {
    let of = |says: [&str; 2]| why.strip_prefix(says[0])?.strip_suffix(says[1]);
    of(NO_PROGRAM).or_else(|| of(NO_PROGRAM_BEFORE))
}

/// Where Slack takes calls. It has no way in for programs like Nova but this one, which it describes for everybody.
pub const SLACK: &str = "https://slack.com/api";
/// Nova's own number there, once it is in Slack's Marketplace: outside of that one app for everybody gets 15 messages a
/// minute. It is no secret, as it stands in every link that signs somebody in.
pub const SLACK_APP: &str = "";
/// Until then each person has an app of their own there, which Nova fills in. Decided on 29 December 2026, with Slack's terms
/// on templates for apps in view: https://slack.com/terms-of-service/api, "Commercial Distribution".
pub const SLACK_OWN: bool = true;
/// It sends the browser back only to an address that it knows before: these three, should somebody else have one.
pub const SLACK_PORTS: [u16; 3] = [47823, 47824, 47825];
/// What Nova may read there, and what it needs to answer. All of it as the person, and never as a robot of its own.
pub const SLACK_READS: &str = "search:read,im:history,mpim:history,channels:history,groups:history,im:read,mpim:read,channels:read,groups:read,users:read";
pub const SLACK_WRITES: &str = "chat:write";
/// What the person's own app is called there.
pub const SLACK_NAME: &str = "Nova";

/// Slack, or one on this computer that a test made up.
pub fn is_slack(address: &str) -> bool {
    let here = address.strip_prefix("http://127.0.0.1:").and_then(|it| it.strip_suffix("/slack/api"));
    address == SLACK || here.is_some_and(|port| port.parse::<u16>().is_ok())
}

/// The number of an app there, as `1234567890.1234567890`. No secret of Slack looks like that.
pub fn is_slack_app(words: &str) -> bool {
    let part = |it: &str| (5..=20).contains(&it.len()) && it.bytes().all(|b| b.is_ascii_digit());
    words.split_once('.').is_some_and(|(a, b)| part(a) && part(b))
}

/// Slack's own page for a new app, with everything filled in. The person signs in there and presses Create.
pub fn slack_form(address: &str) -> String {
    let at = address.strip_suffix("/api").filter(|_| address != SLACK).unwrap_or("https://api.slack.com");
    let rights: Vec<_> = SLACK_READS.split(',').chain([SLACK_WRITES]).collect();
    let app = serde_json::json!({
        "display_information": {"name": SLACK_NAME, "description": "Brings what you were asked in Slack to Nova on your computer"},
        "oauth_config": {
            "redirect_urls": SLACK_PORTS.map(|port| format!("http://localhost:{port}/")),
            "scopes": {"user": rights},
            "pkce_enabled": true,
        },
        "settings": {"org_deploy_enabled": false, "socket_mode_enabled": false, "token_rotation_enabled": false},
    });
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    let app = app.to_string().bytes().fold(String::new(), |all, b| {
        if plain(b) { all + char::from(b).encode_utf8(&mut [0; 4]) } else { all + &format!("%{b:02X}") }
    });
    format!("{at}/apps?new_app=1&manifest_json={app}")
}

/// Under this name a mailbox gets its password from the key store.
pub const MAIL_PASSWORD: &str = "PASSWORD";

/// And under this one its address. Whoever is at this computer can read with what words a program was started.
pub const MAIL_ADDRESS: &str = "NOVA_MAILBOX";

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

    /// Its address, and the words that its program is started with, in which that is not.
    pub fn starts_mailbox(&self) -> Option<(&str, Vec<String>)> {
        let (address, Self::Program { args, .. }) = (self.mailbox()?, self) else { return None };
        Some((address, [&args[1..2], &args[3..]].concat()))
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
    /// How often agents used each, and when last. Answered with `Got::ServerUses`.
    Uses,
}

impl fmt::Debug for AskServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Install { .. } => f.write_str("Install"),
            Self::RemovePlugin { .. } => f.write_str("RemovePlugin"),
            Self::Plugins => f.write_str("Plugins"),
            Self::Uses => f.write_str("Uses"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_number_of_an_app_reads_as_one() {
        assert!(["4711001122.9922003344", "33336676.569200954261"].into_iter().all(is_slack_app));
        let others = [
            "",
            "4711001122",
            "47.99",
            "4711001122.",
            "4711001122.99220033a4",
            "4711001122.9922.0033",
            " 4711001122.9922003344",
            "4711001122.the-word",
            "A0123456789",
            "1712345678.123456 ",
        ];
        assert!(!others.into_iter().any(is_slack_app));
    }

    /// As Slack describes a link with a manifest, and what it asks of an app that has no secret.
    #[test]
    fn the_form_at_slack_has_all_that_the_sign_in_needs_and_no_robot() {
        let form = slack_form(SLACK);
        let app = form.strip_prefix("https://api.slack.com/apps?new_app=1&manifest_json=").unwrap();
        assert!(app.bytes().all(|b| b.is_ascii_alphanumeric() || b"%-_.~".contains(&b)), "{app}");
        let mut parts = app.split('%');
        let mut plain = parts.next().unwrap().to_owned();
        for part in parts {
            plain.push(char::from(u8::from_str_radix(&part[..2], 16).unwrap()));
            plain += &part[2..];
        }
        let app: Value = serde_json::from_str(&plain).unwrap();
        let oauth = &app["oauth_config"];
        assert!(oauth["pkce_enabled"] == true && oauth["scopes"].get("bot").is_none() && app.get("features").is_none());
        assert_eq!(oauth["redirect_urls"][0], "http://localhost:47823/");
        let rights: Vec<_> = oauth["scopes"]["user"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(rights.contains(&"search:read") && rights.contains(&SLACK_WRITES), "{rights:?}");
        assert!(slack_form("http://127.0.0.1:9/slack/api").starts_with("http://127.0.0.1:9/slack/apps?new_app=1&"));
    }
}
