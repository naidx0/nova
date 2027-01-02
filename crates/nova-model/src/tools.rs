//! What agents, and Nova itself, can do with Nova. `nova mcp` turns a tool call into a `Use`; the host decides from the
//! proof who is calling and answers in words that a model reads.

use crate::{ItemId, LentId, MemoryId, Ms, Rev, Thing, ThingId};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Number, Value};
use std::fmt;
use uuid::Uuid;

/// The proof is handed over under this name, and nowhere else.
pub const PROOF: &str = "NOVA_PROOF";

/// One call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    /// What the host gave to the program that calls. Who that is follows from this alone.
    pub proof: String,
    /// Made by the caller. The same one again is not done again.
    pub id: Uuid,
    pub want: Want,
}

/// Without the proof, so that it gets into no log.
impl fmt::Debug for Use {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut request = f.debug_struct("Use");
        request.field("id", &self.id);
        if !matches!(self.want, Want::UseTool { .. }) {
            request.field("want", &self.want);
        }
        request.finish_non_exhaustive()
    }
}

/// The result of a connected tool, including pictures or structured content.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResult(pub Value);

impl fmt::Debug for ToolResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ToolResult(..)")
    }
}

/// The tools, with their arguments as a model gives them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    FindTool {
        /// A search, or `next` from a long definition. Join its `part` strings to read the full JSON.
        words: String,
    },
    UseTool {
        /// The choice from `find_tool`, valid only for the same tool on the same service.
        tool: String,
        #[serde(default)]
        arguments: Map<String, Value>,
    },
    Find {
        /// Without words: what is going on.
        #[serde(default)]
        words: String,
    },
    /// What came in for the person, to read only.
    Inbox {
        #[serde(default)]
        words: String,
        /// A name or an address, or a part of one.
        #[serde(default)]
        from: String,
        /// Mail, meetings, or a service or mailbox by its name.
        #[serde(default)]
        source: String,
        days: Option<u32>,
        /// All that was said in this one.
        id: Option<i64>,
    },
    Read {
        /// The end of an id, a name, or a file of the project.
        what: String,
        /// Of a thread: what was before this place. Of a file: from this line on.
        from: Option<u64>,
    },
    /// To use one window of the person's computer. They choose it, or say no.
    Borrow {
        /// What it is called, as far as the agent knows.
        window: String,
        #[serde(default)]
        why: String,
    },
    /// A small program that works on a page or in a lent window.
    Run {
        page: String,
        program: String,
        /// The person hears this first. On anything but a yes the program does not run.
        ask: Option<String>,
    },
    /// Onto a drawing: the one that is open when none is named.
    Draw {
        #[serde(default)]
        page: String,
        /// See `canvas.md`. Some write the whole list as one string.
        steps: Value,
    },
    Say {
        to: String,
        #[serde(default)]
        words: String,
        #[serde(default)]
        when: When,
        #[serde(default)]
        wait: bool,
        /// Also one that the person has put away.
        #[serde(default)]
        wake: bool,
        /// Instead of words: what this helper changed in its own copy goes into the project.
        #[serde(default)]
        take: bool,
        /// For a helper: "opus high" answers there from its next turn, and with `When::Instead` goes on at once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    Start {
        words: String,
        name: Option<String>,
        agent: Option<String>,
        model: Option<String>,
        effort: Option<String>,
        /// A folder, or the name of a project.
        project: Option<String>,
        /// An existing worktree of this project, owned by the person.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
        /// Not a helper: nobody waits for what comes of it.
        #[serde(default)]
        alone: bool,
        /// It works in a copy of the project that nobody else is in.
        #[serde(default)]
        copy: bool,
        /// Which part of the work it does, when many do one work.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<String>,
        /// It only watches work somewhere else: the name of that computer or service.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        follows: Option<String>,
        /// The name of another computer of the person, to work there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        computer: Option<String>,
        /// The branch of the project goes along when that computer has no such repository.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bring: bool,
    },
    Open {
        /// An address, a file of the project or a command.
        what: String,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        side: Option<Side>,
        /// Gives back what stands on the page, as `Read` would.
        #[serde(default)]
        read: bool,
        /// The person asked to see it: it comes in front.
        #[serde(default)]
        asked: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wake: bool,
    },
    /// Columns and rows, seen in one of five ways. The same data does for all of them.
    Show {
        #[serde(default, rename = "as")]
        shape: Shape,
        #[serde(default)]
        title: String,
        /// The first has the names.
        #[serde(default)]
        columns: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<Value>>,
    },
    /// One thing a line: what one takes in at a glance, or presses.
    Part {
        #[serde(rename = "as")]
        kind: PartKind,
        #[serde(default)]
        title: String,
        #[serde(default)]
        columns: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<Value>>,
    },
    /// To the person, in the middle of the work. They read it as they read an answer.
    TellPerson {
        words: String,
    },
    Ask {
        question: String,
        #[serde(default)]
        why: String,
        #[serde(default)]
        answers: Vec<String>,
    },
    Remember {
        #[serde(default)]
        words: String,
        /// For the main agent: about this project only. Everybody else notes things about their own.
        project: Option<String>,
        /// The one that is no longer true.
        instead: Option<String>,
        /// The person has just said that something was done wrong.
        #[serde(default)]
        corrected: bool,
        /// The lines of the project that show it: `src/pay.ts:12-30`.
        #[serde(default, rename = "where")]
        place: Option<String>,
        /// For the main agent: these are the words for what the person makes of it, in place of the old ones.
        #[serde(default, rename = "as")]
        own: Option<Own>,
    },
    Forget {
        what: String,
    },
    /// Only for the main agent: something to do by itself from now on, or a change of one.
    Routine {
        /// What it is called in a list, in two or three words.
        name: Option<String>,
        what: Option<String>,
        /// As a person says it, see `routines::When::read`.
        when: Option<String>,
        /// The end of the id of one that is there.
        which: Option<String>,
        state: Option<RoutineState>,
        project: Option<String>,
        a_day: Option<u32>,
        minutes: Option<u32>,
    },
    /// Only for the main agent: something it was asked for, and how that stands. With `which` alone all that is written
    /// down about it.
    Errand {
        /// Makes one, or other words for one.
        what: Option<String>,
        /// The end of the id of one that is there. Nothing: a new one, or the only one that is open.
        which: Option<String>,
        thread: Option<String>,
        state: Option<ErrandState>,
        /// What it waits for, what came of it, or why it is given up.
        say: Option<String>,
    },
    /// What is to be done in this thread, step by step: the person reads it, changes it and starts it. Nothing given: how
    /// it stands.
    Plan {
        title: Option<String>,
        /// One sentence.
        why: Option<String>,
        /// All of it, from the top.
        #[serde(default)]
        steps: Vec<WantStep>,
        /// These steps are only those that change.
        #[serde(default)]
        change: bool,
        /// For the main agent: where its helpers work.
        project: Option<String>,
        /// How the step stands that this very thread does, and what came of it or why it stopped.
        state: Option<PlanState>,
        came: Option<String>,
    },
    /// The person may bring sessions of other programs over. Nothing is looked at before they choose.
    Bring {
        /// What they search for first.
        #[serde(default)]
        find: String,
    },
    /// Which command decides the goal that the person gave this thread.
    Goal {
        command: String,
        #[serde(default)]
        files: Vec<String>,
        /// The number in its last line has to be so.
        at_most: Option<Number>,
        at_least: Option<Number>,
    },
    /// Everything that came in for the person, asked in SQL or words. Neither: what there is to ask.
    Query {
        #[serde(default)]
        sql: String,
        #[serde(default)]
        words: String,
    },
    /// What is done with talks of the inbox. All of it can be taken back.
    Change {
        #[serde(rename = "do")]
        does: String,
        #[serde(default)]
        talks: Vec<i64>,
        /// Its first column has the talks.
        #[serde(default)]
        sql: String,
        #[serde(default, deserialize_with = "name")]
        to: Option<String>,
    },
    /// Only for the main agent: how everything that Nova is connected to stands, asked now.
    Check {},
    /// Only for the main agent: what the person does with the app itself, done for them.
    App {
        #[serde(rename = "do")]
        deed: Deed,
        /// A thing, or a `Place`.
        what: Option<String>,
        /// The name, group, project or model, or what it comes beside.
        to: Option<String>,
    },
    /// Nova's own settings and routines, for the person who asks for a change. Nothing given: all of them.
    Settings {
        /// A setting, "routine" for a new one, or the end of the id of one.
        #[serde(default)]
        what: Option<String>,
        #[serde(default)]
        to: Option<String>,
    },
    /// No tool: the agent's program gave up the call with this very id. What it waited for comes as a message.
    GaveUp,
}

/// A step as a model gives it. Another one is named by its id, or by its number in the list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantStep {
    /// One that is there.
    #[serde(default, deserialize_with = "name")]
    pub step: Option<String>,
    /// Where a new one comes when only some change. Nothing: at the end.
    #[serde(default, deserialize_with = "name")]
    pub after: Option<String>,
    pub words: Option<String>,
    pub done: Option<String>,
    #[serde(default, deserialize_with = "names")]
    pub needs: Option<Vec<String>>,
    pub helper: Option<bool>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub folder: Option<String>,
    pub copy: Option<bool>,
    pub computer: Option<String>,
    #[serde(default)]
    pub drop: bool,
}

/// A number is a name, too: a model writes `2` as often as `"2"`.
#[derive(Deserialize)]
#[serde(untagged, expecting = "a step is named by its id or its number")]
enum Name {
    Words(String),
    Number(u64),
}

impl From<Name> for String {
    fn from(it: Name) -> Self {
        match it {
            Name::Words(it) => it,
            Name::Number(it) => it.to_string(),
        }
    }
}

fn name<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<Name>::deserialize(from)?.map(Into::into))
}

fn names<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<String>>, D::Error> {
    Ok(Option::<Vec<Name>>::deserialize(from)?.map(|all| all.into_iter().map(Into::into).collect()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Table,
    Bar,
    Line,
    Pie,
    Cards,
}

/// What `show` draws besides those. The library keeps none of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    Numbers,
    Steps,
    Choice,
    Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    Done,
    Stopped,
    /// Not of a step: the person wants the whole plan of this session gone.
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrandState {
    AtIt,
    Waits,
    Done,
    GaveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutineState {
    On,
    Paused,
    Gone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// After what it does now. No agent is offered it any more.
    Next,
    /// Into what it does now.
    #[default]
    Now,
    /// It stops what it does. Without words that is all.
    Instead,
}

/// Where the person sees what an agent opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// At the side of its talk.
    Beside,
    /// In a tab of its own.
    Tab,
}

/// What the menus, keys and drags of the app do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deed {
    /// In front. Of nothing: only says what is open.
    Show,
    /// Of nothing: what is in front. With `to`: every other tab.
    Close,
    /// In a tab of its own. Of nothing: an empty one.
    Tab,
    /// Of nothing: an empty half.
    Beside,
    Below,
    Settle,
    Back,
    Rename,
    Pin,
    Unpin,
    Group,
    Project,
    Stop,
    Model,
}

impl Deed {
    pub fn did(self) -> What {
        match self {
            Self::Show => What::Opened,
            Self::Close => What::Closed,
            Self::Settle => What::Settled,
            Self::Stop => What::Stopped,
            _ => What::Changed,
        }
    }
}

/// What the window has besides threads, pages and terminals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Inbox,
    Usage,
    Find,
    Settings,
    Connections,
    Routines,
    Memory,
    Keys,
}

impl Place {
    pub fn read(words: &str) -> Option<Self> {
        serde_json::from_value(words.to_lowercase().into()).ok()
    }
}

/// Where a press leads that is no thing of its own: "mail:12 Paper", "inbox:paper prices", "settings". It goes as these words,
/// so that a window from before it only shows the Inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    /// A talk of the Inbox by its number, and what it is about.
    Letter(i64, String),
    /// The Inbox, with these words looked for.
    Inbox(String),
    Place(Place),
}

impl Lead {
    pub fn read(words: &str) -> Option<Self> {
        let words = words.trim();
        let (kind, rest) = words.split_once(':').unwrap_or((words, ""));
        match &*kind.to_lowercase() {
            "mail" => {
                let (n, about) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                Some(Self::Letter(n.parse().ok()?, about.trim().into()))
            }
            "inbox" => Some(Self::Inbox(rest.trim().into())),
            _ => Place::read(words).filter(|it| *it != Place::Find).map(Self::Place),
        }
    }

    pub fn place(&self) -> Place {
        match self {
            Self::Letter(..) | Self::Inbox(_) => Place::Inbox,
            Self::Place(it) => *it,
        }
    }

    /// As its row calls it.
    pub fn name(&self) -> String {
        match self {
            Self::Letter(_, about) if !about.is_empty() => about.clone(),
            Self::Letter(..) => "Letter".into(),
            Self::Inbox(words) if !words.is_empty() => format!("{words} in the Inbox"),
            it => format!("{:?}", it.place()),
        }
    }
}

impl fmt::Display for Lead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Letter(n, about) => write!(f, "{}", format!("mail:{n} {about}").trim_end()),
            Self::Inbox(words) => write!(f, "{}", format!("inbox:{words}").trim_end_matches(':')),
            Self::Place(it) => write!(f, "{}", format!("{it:?}").to_lowercase()),
        }
    }
}

/// A `Deed` for a window. It answers with `Up::Paged` and the same `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoHere {
    pub id: Uuid,
    pub deed: Deed,
    pub place: Option<Place>,
    pub what: Option<ThingId>,
    /// The thing that it comes beside, or the project.
    pub on: Option<Uuid>,
    pub to: Option<String>,
}

/// An agent proposes a setting of a window, by its `key`. Without one: which there are. Answered like a `DoHere`. It is no
/// `Deed`: an older window passes over a whole word that it does not know, but not over a new kind within one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetHere {
    pub id: Uuid,
    pub key: Option<String>,
    pub to: Option<String>,
}

/// What `Did::leads` begins with when it is a window that is lent, before its id. A window of Nova from before it does nothing then.
pub const LENT: &str = "window:";

/// What an agent did with Nova: one line in the talk. `verb` and `name` together say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
    pub what: What,
    /// Where a press goes. For a routine that was made or changed this is its own id, and for a run its thread.
    pub thing: Option<ThingId>,
    pub name: String,
    /// Why it was refused.
    pub no: Option<String>,
    /// What it saw of a page or a program: a picture file on the host. Empty while it still looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Whether one signs in on that picture. `None`: nobody knows, as of one from before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<bool>,
    /// It changed a setting or a routine, or proposes that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Set>,
    /// What it did on a drawing. Not there while it is at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drew: Option<Drew>,
    /// It sent this to another agent: `thing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Sending>,
    /// It did this with talks of the Inbox, and the person can take it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sorted: Option<Sorted>,
    /// It leads to a `Lead`, in its words, and not to a `thing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads: Option<String>,
    /// It opened this for the person, and not to work on it: Nova's own talk tells them too. An older engine does not say it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shown: bool,
    /// Of that the address, when it is a file or a site of its computer: what a turn can be for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// So many talks of the Inbox at once, under one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sorted {
    pub batch: i64,
    /// It was taken back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back: bool,
}

/// What came onto a drawing at once, or what became of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drew {
    pub did: Drawn,
    /// "Supplier, Review and 2 arrows".
    pub name: String,
    /// Their ids on the drawing. A press shows them there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<String>,
    /// The person had closed the drawing, and it did not stand in front of them since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unseen: bool,
    /// Something was cleared for it. By this it is found, so that it can come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawn {
    #[default]
    Added,
    Changed,
    Removed,
    /// Nothing is different: it only points at them.
    Shown,
    /// It stands there as a sketch until the person takes or leaves it.
    Proposed,
}

/// A message to another agent, in the talk of the one that sent it. The other talk has all of it, under the same id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sending {
    pub id: ItemId,
    /// Its first line, at most `LINE` letters.
    #[serde(default)]
    pub line: String,
    /// An answer is still to come back.
    #[serde(default)]
    pub waits: bool,
}

/// A change that stands in the talk, so that one sees it and can take it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    /// The setting. Empty for a routine, whose id the step has.
    pub key: String,
    /// How it was and how it is, in the words that set it. Nothing: there was none, or it is gone.
    pub was: String,
    pub now: String,
    /// Nothing changed yet: only a press of the person does that. Of a routine that is gone: it was off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    /// How that routine was called, so that it is called so again. Of a setting: how it is now, as a person says it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Looked,
    Found,
    /// A connected tool that is not there. The name is what it looked for.
    Lacked,
    Read,
    /// Worked on a page.
    Ran,
    Drew,
    Told,
    /// What a helper changed in its own copy.
    TookOver,
    Asked,
    Stopped,
    Helper,
    Started,
    Opened,
    Showed,
    /// Another window of a program that the person lends whole.
    Took,
    AskedYou,
    Remembered,
    Forgot,
    Routine,
    Errand,
    /// Nova's next words are about this wish of the person, on which that session worked.
    Answers,
    Plan,
    /// The plan of its session, which the person can have back.
    Removed,
    Closed,
    Settled,
    Changed,
    /// One of Nova's own settings.
    Set,
    /// Of a later version.
    #[serde(other)]
    Other,
}

/// In place of why it was refused: it searched, and there is no such thing.
pub const NOTHING: &str = "nothing found";

impl Did {
    /// It went well, and nothing came of it.
    /// The window of another program, lent to it, in which this was. A press leads there.
    pub fn lent(&self) -> Option<LentId> {
        self.leads.as_deref()?.strip_prefix(LENT)?.parse().ok().map(LentId)
    }

    pub fn found_nothing(&self) -> bool {
        self.what == What::Found && self.no.as_deref() == Some(NOTHING)
    }

    pub fn verb(&self) -> &'static str {
        self.verbs().0
    }

    /// What was done to a routine stands first in its name: "Made, every day at 8: Say 14". One that ran has no ": ",
    /// also when it is called "Removed".
    pub fn of_routine(&self) -> Option<(&'static str, &str)> {
        let (how, rest) = self.name.split_once(", ").filter(|it| self.what == What::Routine && it.1.contains(": "))?;
        // "Made" is how it is kept.
        let all = [("Made", "Created"), ("Changed", "Changed"), ("Paused", "Paused"), ("Removed", "Removed")];
        Some((all.into_iter().find(|it| it.0 == how)?.1, rest))
    }

    /// Its name as one says it today. A step from before 0.0.9 has a look by the word under which it is kept, and another look
    /// is called that now.
    pub fn called(&self) -> &str {
        if self.what == What::Set && self.name == "frame to black" { "frame to Ultra black" } else { &self.name }
    }

    /// The whole of it in one line.
    pub fn line(&self) -> String {
        format!("{} {}", self.verb(), self.of_routine().map_or(self.called(), |it| it.1))
    }

    /// While it is at it, when that is worth a word.
    pub fn now(&self) -> Option<&'static str> {
        self.verbs().1
    }

    fn verbs(&self) -> (&'static str, Option<&'static str>) {
        match self.what {
            What::Looked => ("Looked at", Some("Looking at")),
            What::Found | What::Lacked => ("Looked for", Some("Looking for")),
            What::Read => ("Read", Some("Reading")),
            What::Ran => ("Worked on", Some("Working on")),
            What::Drew => match self.drew.as_ref().map(|it| it.did) {
                None => ("Drew on", Some("Drawing on")),
                Some(Drawn::Added) => ("Drew", None),
                Some(Drawn::Changed) => ("Changed", None),
                Some(Drawn::Removed) => ("Removed", None),
                Some(Drawn::Shown) => ("Showed", None),
                Some(Drawn::Proposed) => ("Proposed", None),
            },
            What::Told => ("Told", Some("Telling")),
            What::TookOver => ("Took over", Some("Taking over")),
            What::Asked => ("Asked", Some("Asking")),
            What::Stopped => ("Stopped", Some("Stopping")),
            What::Helper => ("Started a helper:", None),
            What::Started => ("Started", None),
            What::Opened => ("Opened", Some("Opening")),
            What::Showed => ("Showed", None),
            What::Took => ("Took", None),
            What::AskedYou => ("Asked you:", None),
            What::Remembered => ("Remembered:", None),
            What::Forgot => ("Forgot:", None),
            What::Routine => match self.of_routine() {
                Some((how, _)) => (how, None),
                None if self.no.is_some() => ("Set up", None),
                None => ("Ran", None),
            },
            What::Errand => ("Worked on", None),
            What::Answers => ("To", None),
            What::Plan => ("Planned", Some("Planning")),
            What::Removed => ("Removed", Some("Removing")),
            What::Closed => ("Closed", Some("Closing")),
            What::Settled => ("Settled", None),
            What::Changed => ("Changed", Some("Changing")),
            What::Set => ("Set", None),
            What::Other => ("Did:", None),
        }
    }
}

/// What the person makes of Nova.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Own {
    Role,
    Instructions,
}

/// The role that the person gives Nova, and what they always want of it. Both go from one computer to the other as what is
/// remembered about everything does, and stand in no list of that.
pub const ROLE: MemoryId = MemoryId(Uuid::from_u128(0x6e6f_7661_0000_8000_8000_0000_0000_0001));
pub const WANTS: MemoryId = MemoryId(Uuid::from_u128(0x6e6f_7661_0000_8000_8000_0000_0000_0002));
pub const ROLE_LETTERS: usize = 80;
/// So many letters a sentence that is remembered has at most.
pub const SENTENCE_LETTERS: usize = 300;

/// So many it has, in whatever writing, with one space between two words.
pub fn sentence_letters(text: &str) -> usize {
    let words = text.split_whitespace();
    words.map(|it| it.chars().count() + 1).sum::<usize>().saturating_sub(1)
}

/// It is paid for with every turn.
pub const WANTS_LETTERS: usize = 4_000;

/// One plain sentence that later threads get to see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub id: MemoryId,
    pub rev: Rev,
    pub text: String,
    /// The folder it is about. Nothing: everything.
    pub folder: Option<String>,
    /// The thread that noted it. Nothing: the person.
    pub from: Option<ThingId>,
    pub made: Ms,
    /// When it got its words. One about everything is on all computers of the person, and there the last word counts.
    #[serde(default)]
    pub changed: Ms,
    /// When a thread last got it at its start, and which.
    pub used: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<ThingId>,
    /// What the person said there when it was noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<ItemId>,
    /// The person said it in a thread, as a wish or as a correction.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub learned: bool,
    #[serde(default)]
    pub came: Came,
    /// Both could not be true, and this one had to go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<Box<Memory>>,
    /// The person took back that this one was forgotten. What was counted of it is counted of the new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<MemoryId>,
}

/// How often sessions were given what is remembered, in the last four weeks. Of what was forgotten nothing is said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub of: Vec<(MemoryId, u64)>,
    pub days: Vec<GivenDay>,
    /// The agents of those sessions, by their id. An engine up to 0.0.11 does not say them.
    #[serde(default)]
    pub agents: Vec<(String, u64)>,
    /// The first day that anything was counted, 0 when that is longer ago than these weeks. Before it nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// All sentences of one folder together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenDay {
    pub folder: Option<String>,
    /// Of the person's calendar, counted from 1970.
    pub day: i64,
    pub times: u64,
}

/// Where a sentence comes from. Its words cannot tell whether to trust it, this can.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Came {
    /// The person said it or keeps it, or an agent noted it in a talk with nothing from outside in it.
    #[default]
    Here,
    /// These lines of the project say so. The hash is of what they said then.
    Found { file: String, line: u32, lines: u32, hash: String },
    /// Its agent had read this, a page or a letter: anybody can have written it. No agent hears it until the person
    /// keeps it, and only then the one goes that it replaces.
    Outside { what: String, instead: Option<MemoryId> },
}

impl Memory {
    pub fn new(id: MemoryId, text: String, folder: Option<String>, from: Option<ThingId>, now: Ms) -> Self {
        let (by, said, over, learned, came) = (None, None, None, false, Came::Here);
        Self {
            id,
            rev: 0,
            text,
            folder,
            from,
            made: now,
            changed: now,
            used: now,
            by,
            said,
            learned,
            came,
            over,
            was: None,
        }
    }

    /// Only the writer advances past the word they saw, even on a stopped clock.
    pub fn next_change(&self, now: Ms) -> Ms {
        now.max(self.changed.saturating_add(1))
    }

    /// What stays of one about everything that is forgotten, so that no other computer brings it back.
    pub fn forgotten(&self, now: Ms) -> Self {
        Self { changed: self.next_change(now), ..Self::new(self.id, String::new(), None, None, self.made) }
    }

    pub fn gone(&self) -> bool {
        self.text.is_empty()
    }

    /// No sentence of the memory, but what the person makes of Nova.
    pub fn own(&self) -> bool {
        self.id == ROLE || self.id == WANTS
    }

    /// Two words of the same moment are told apart by what they say, everywhere alike.
    /// An edit from an older window has no time and takes effect when it arrives.
    pub fn accepts(&self, at: Option<Ms>, text: &str) -> bool {
        at.is_none_or(|at| (at, text) > (self.changed, self.text.as_str()))
    }

    /// Whether this is a later word than that.
    pub fn after(&self, other: &Self) -> bool {
        other.accepts(Some(self.changed), &self.text)
    }

    /// Whether agents hear it.
    pub fn counts(&self) -> bool {
        !matches!(self.came, Came::Outside { .. })
    }
}

/// Behind a message stands so what was open in front of the person, by its name and its link.
pub const IN_FRONT: &str = "\n\nOpen in front of me: [";

/// So a thread, page or terminal stands among the files of a message when the person named it with `@`: this and its whole
/// id. The agent of that thread may read it from then on, and do nothing else with it.
pub const NAMED: &str = "nova:";
/// The same for another computer: its name, a `/`, and what goes on there as the window knows it.
pub const COMPUTER: &str = "nova:computer/";

/// Every agent hears it at its start. What refuses another browser says the same.
pub const BROWSER: &str = "For the web use Nova's browser: `open` an address, then `read` and `run`. No other one, and no curl where a \
                           sign-in is needed, unless they name one or this one cannot do it.";
/// Whether that is for each site, for all or for none they say themselves.
pub const SIGNED_IN: &str = "It has their sign-ins once they say yes.";
/// Among the files of a message about who helps: the id of each that it is for, because two can have one name.
pub const HELPER: &str = "nova:helper/";

/// Whom such a message is for, by their ids.
pub fn helpers_in(files: &[String]) -> impl Iterator<Item = ThingId> {
    files.iter().filter_map(|it| Some(ThingId(it.strip_prefix(HELPER)?.parse().ok()?)))
}

/// Whether it is for this one. A message from before has only their names.
pub fn is_for(files: &[String], names: &[&str], it: &Thing) -> bool {
    let mut ids = helpers_in(files).peekable();
    if ids.peek().is_some() { ids.any(|id| id == it.id) } else { names.contains(&&*it.name) }
}

/// Among the files of a message to Nova: the person wants a routine of these words.
pub const ROUTINE: &str = "nova:routine";

/// Among the files of a message: Nova wrote it in the name of the person, so nobody shows it as words of theirs. Behind it
/// stands how often the same step of a plan was tried here before.
pub const BY_NOVA: &str = "nova:wrote/";

/// How often it was tried before, of a message that Nova wrote.
pub fn by_nova(files: &[String]) -> Option<u32> {
    files.iter().find_map(|it| it.strip_prefix(BY_NOVA)).map(|it| it.parse().unwrap_or(0))
}

/// How a thread, page, terminal or sentence is named to a model: the end of its id. In a link `nova:9f3ab2`.
pub fn short(id: Uuid) -> String {
    let all = id.simple().to_string();
    all[all.len() - 6..].into()
}

/// Whether this names it: `9f3ab2`, more of it, all of it, or a link with it.
pub fn is(id: Uuid, end: &str) -> bool {
    end_of(end).is_some_and(|end| id.simple().to_string().ends_with(&end))
}

/// Where links to something of Nova stand in this: `nova:9f3ab2`, and `nova://9f3ab2` as it is copied.
pub fn links_at(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> {
    text.match_indices("nova:").filter_map(|(from, _)| {
        let rest = text[from + 5..].trim_start_matches('/');
        let end = rest.find(|c: char| !c.is_ascii_hexdigit() && c != '-').unwrap_or(rest.len());
        let end = rest[..end].trim_end_matches('-').len();
        let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let whole = !inside(text[..from].chars().next_back()) && !inside(rest[end..].chars().next());
        (whole && end_of(&rest[..end]).is_some()).then(|| from..text.len() - rest.len() + end)
    })
}

/// What they lead to, by the letters of the ids.
pub fn links_in(text: &str) -> impl Iterator<Item = String> {
    links_at(text).filter_map(|at| end_of(&text[at]))
}

/// The letters of an id that somebody wrote, if it is one. As it is copied it has two strokes before them: `nova://9f3ab2`.
pub fn end_of(written: &str) -> Option<String> {
    let end = written.trim().trim_start_matches("nova:").trim_matches('/').replace('-', "").to_lowercase();
    ((6..=32).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_hexdigit())).then_some(end)
}

#[test]
fn a_link_in_plain_words_is_found_where_it_stands() {
    let all = |text: &'static str| links_at(text).map(|it| &text[it]).collect::<Vec<_>>();
    assert_eq!(
        all("See nova://9f3ab2, [it](nova:9F3AB2) and nova:9f3ab2."),
        ["nova://9f3ab2", "nova:9F3AB2", "nova:9f3ab2"]
    );
    let none =
        ["nova://join/#5d5d5d", "nova:computer", "nova:9f3", "supernova:9f3ab2", "nova://9f3ab2x", "nova: 9f3ab2"];
    none.into_iter().for_each(|it| assert!(all(it).is_empty(), "{it}"));
    assert_eq!(links_in("nova://9f3a-b2-").collect::<Vec<_>>(), ["9f3ab2"]);
}
