//! What waits in the command centre beside the questions of agents: things that went wrong and need a hand, things that
//! came from outside, and what was decided about them. And the person's rules.

use crate::{Act, AskId, DecisionId, ItemId, Kind, Ms, Rev, RuleId, ServerId, ThingId, WorkspaceId};
use serde::{Deserialize, Serialize};

/// On the card of a message that did not get through. The message in its talk has a button of its own.
pub const SEND_IT_AGAIN: &str = "Send it again";
/// The agent begins without its memory of the session, and what that takes from it.
pub const START_FRESH: &str = "Start fresh";
pub const FORGETS: &str = "If it starts fresh, it only keeps a summary of this session.";
/// What Nova writes to an agent that was cut off in its work.
pub const GO_ON: &str = "Go on where you stopped.";
const FOLDER: (&str, &str) = ("The folder ", " no longer exists.");
/// What was kept, and what older hosts say.
const FOLDER_BEFORE: &str = " is not there any more.";

/// Why nothing could begin: there is nowhere to work.
pub fn no_folder(path: &str) -> String {
    [FOLDER.0, path, FOLDER.1].concat()
}

/// Which folder that was about.
pub fn folder_gone(words: &str) -> Option<&str> {
    let path = words.strip_prefix(FOLDER.0)?;
    path.strip_suffix(FOLDER.1).or_else(|| path.strip_suffix(FOLDER_BEFORE))
}

pub const ANOTHER_ACCOUNT: &str = "Another account is signed in now. This session was with the one before.";

pub const WHICH_ACCOUNT: &str = "Nova can't tell if the same account is still signed in.";

/// A program did not go on with a talk because another account is signed in now than the one it was with. Known by how its
/// sentence begins, and by nothing behind that.
pub fn other_account(words: &str) -> bool {
    let words = words.trim_start();
    words.strip_prefix("Error: ").unwrap_or(words).starts_with("This session was started with ")
}

/// The account that is signed in pays for nothing that this program goes with, as the programs say it. "Does not have access"
/// is said of a model as well, which is another thing.
pub fn no_plan(words: &str) -> bool {
    let low = words.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|it| low.contains(it));
    has(&["has no plan", "no active subscription", "no subscription", "with your chatgpt plan, upgrade to"])
        || low.contains("does not have access to")
            && has(&["account", "organization", "subscription"])
            && !low.contains("model")
}

/// Something to decide, with the reason and what would happen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub id: DecisionId,
    pub rev: Rev,
    /// What brought it: `agent`, `agents`, `trouble`, `github`, `page`, `mail`, `nova`.
    pub source: String,
    /// Where it comes from, as people call it: a thread, a repository, a page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    pub title: String,
    pub why: String,
    pub choices: Vec<Way>,
    /// The thread or page to look at.
    pub about: Option<(ThingId, Option<ItemId>)>,
    /// Others that stand still for the same reason, and go on with the same press.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<ThingId>,
    /// Where it can be looked at outside of Nova.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Lines added and removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<(u32, u32)>,
    /// When what it waits for is over, say a plan's limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
    /// Work stands still until this is decided.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub holds: bool,
    /// The person's own words can go there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replies: bool,
    /// What came of the last answer, or why nothing did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub came: String,
    /// The person sees to it then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub later: Option<Ms>,
    /// All of a letter, as it was written.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whole: String,
    /// The answer Nova wrote to it. It goes only when the person sends it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    /// A letter that wants nothing of the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub would: Option<Would>,
    /// What an agent said that read it, once the person asked for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
    /// The last answer is on its way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    /// What it is called where it came from. The same on another computer that is connected there is the same thing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub same: String,
    /// The service that takes an answer to it, and what it is called there: `PAY-12`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub there: Option<(ServerId, String)>,
    pub made: Ms,
    pub state: Decided,
}

/// What Nova would choose, by what it knows of the person. It only says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Would {
    pub choice: u32,
    pub why: String,
}

/// An agent reads what a decision is about, with nothing in its hands. It only says what it thinks of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Checked {
    /// It is at it.
    Reads,
    Read {
        good: Vec<String>,
        bad: Vec<String>,
        merge: bool,
    },
    /// Why nothing came of it.
    Not(String),
}

/// The `source` of a mail. `from` is who wrote, `title` what about, `why` what Nova has already done with it. One without
/// choices needs nothing.
pub const MAIL: &str = "mail";

/// How the titles about pull requests begin, before the name, and what stands after who asks for a look. A line has room
/// for one word in place of that.
pub const LOOK_AT: &str = "Look at";
pub const CHECKS_FAILED: &str = "Checks failed on";
pub const ASKS_REVIEW: &str = " asks you to review it.";

/// What one can press at a service, as its button says it. Each can be put back there.
pub const START: &str = "Start";
pub const DONE_THERE: &str = "Done there";
pub const SOLVED: &str = "Solved";
pub const QUIET: &str = "Quiet until it grows";
pub const SETTLED: &str = "Settled";
/// An agent finds out why, in the project that it belongs to.
pub const LOOKS: &str = "Let an agent look";
/// It changes no code, so nobody has to be told that it cannot be taken back.
pub const RUN_AGAIN: &str = "Run again at GitHub";

/// The `source` of what came in at a service that the person connected.
pub const SERVICES: [&str; 5] = ["linear", "notion", "sentry", "vercel", "slack"];

impl Decision {
    /// Whether an answer to it helps this session.
    pub fn is_about(&self, thing: ThingId) -> bool {
        self.about.is_some_and(|it| it.0 == thing) || self.also.contains(&thing)
    }

    pub fn new(id: DecisionId, source: &str, title: impl Into<String>, why: impl Into<String>, made: Ms) -> Self {
        Self {
            id,
            rev: 0,
            source: source.into(),
            from: String::new(),
            title: title.into(),
            why: why.into(),
            choices: vec![],
            about: None,
            also: vec![],
            url: None,
            lines: None,
            until: None,
            holds: false,
            replies: false,
            came: String::new(),
            later: None,
            whole: String::new(),
            draft: String::new(),
            quiet: false,
            would: None,
            checked: None,
            busy: false,
            same: String::new(),
            there: None,
            made,
            state: Decided::Open,
        }
    }

    /// What a press on this one says.
    pub fn press(&self, choice: u32) -> Option<Act> {
        let choice = self.choices.get(choice as usize)?.label.clone();
        Some(Act::Decide { decision: self.id, choice, asked: self.made })
    }

    /// Which one the person means who read this question then.
    pub fn meant(&self, choice: &str, asked: Ms) -> Option<u32> {
        self.choices.iter().position(|way| way.label == choice && asked == self.made).map(|n| n as u32)
    }

    /// It is news and no question: no work stands still for it.
    pub fn came_in(&self) -> bool {
        self.source == MAIL || SERVICES.contains(&&*self.source)
    }

    /// It came in, and nobody wrote or sent an answer to it yet.
    pub fn is_plain(&self) -> bool {
        self.came_in() && self.draft.is_empty() && self.came.is_empty() && !self.busy
    }

    /// Whether what was decided can be taken back now.
    pub fn can_undo(&self) -> bool {
        let back = |way: &Way| matches!(way.does, Does::Back | Does::There);
        match self.state {
            Decided::Chosen { choice, .. } => self.choices.get(choice as usize).is_some_and(back),
            Decided::Handled { undo, .. } => undo,
            Decided::Open | Decided::Passed { .. } => false,
        }
    }
}

/// One answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Way {
    pub label: String,
    /// What speaks for it, when Nova looked at it for the person.
    pub speaks: String,
    pub does: Does,
}

/// As it lies in files: only its words, when there is nothing more to it.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Plain(String),
    Whole {
        label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        speaks: String,
        #[serde(default)]
        does: Does,
    },
}

impl From<Written> for Way {
    fn from(written: Written) -> Self {
        match written {
            Written::Plain(label) => Self { label, speaks: String::new(), does: Does::Back },
            Written::Whole { label, speaks, does } => Self { label, speaks, does },
        }
    }
}

impl From<Way> for Written {
    fn from(way: Way) -> Self {
        let Way { label, speaks, does } = way;
        if speaks.is_empty() && does == Does::Back { Self::Plain(label) } else { Self::Whole { label, speaks, does } }
    }
}

impl Way {
    pub fn new(label: &str, does: Does) -> Self {
        Self { label: label.into(), speaks: String::new(), does }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// The host does it, and can take it back.
    #[default]
    Back,
    /// It goes to the service that this came from, once and only by a press of the person, and can be put back there.
    There,
    /// The host does it in a project that the person names first, with `DoControl::LookIn`.
    Which,
    /// The window opens this, and nothing is decided by it.
    Open(Kind),
    /// The window lets the person choose another model, or another folder, for the session it is about. Once there is one
    /// the host goes on, so nothing is decided by the press.
    Model,
    Folder,
    /// The host does it, and nobody can take it back. The card says so before the press, and no rule ever chooses it.
    /// Also what an older version makes of one that it does not know.
    #[serde(other)]
    Final,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
    #[default]
    Open,
    /// The person chose.
    Chosen { choice: u32, at: Ms },
    /// Nova handled it by a rule of the person, and says which.
    Handled { how: String, at: Ms, undo: bool },
    /// It no longer needs anyone.
    Passed { at: Ms },
}

/// A sentence of the person by which Nova may decide. No agent can write one or change one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: RuleId,
    pub rev: Rev,
    pub text: String,
    pub made: Ms,
}

/// What a person does in the command centre, beside `Act::Decide` and `Act::Undo`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoControl {
    /// The person's own words go to where this came from. Nobody can take them back.
    Reply {
        decision: DecisionId,
        text: String,
    },
    /// An agent reads what this is about and says what it thinks. That decides nothing.
    Check {
        decision: DecisionId,
    },
    /// An agent looks at it in this project, and at the next thing from the same place, too.
    LookIn {
        decision: DecisionId,
        workspace: WorkspaceId,
    },
    /// The person writes a rule down, or changes one.
    Rule {
        id: RuleId,
        text: String,
    },
    DropRule {
        id: RuleId,
    },
    /// Put away until then, on every device. Nothing: it is back now.
    Later {
        decision: DecisionId,
        until: Option<Ms>,
    },
    /// An answer to an agent is taken back as far as that goes: the question stands again, and its agent is told.
    AskAgain {
        ask: AskId,
    },
}
impl AskId {
    /// The same question once more, after its answer was taken back. Always the same one, so two windows cannot ask twice.
    pub fn again(self) -> Self {
        Self(uuid::Uuid::new_v5(&self.0, b"again"))
    }
}
