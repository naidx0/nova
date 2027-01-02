use crate::files::{self, FileKind};
use crate::rooms::{Chosen, moves};
use crate::{
    AskId, Did, ItemId, Ms, Needs, Pick, Rev, RunId, ThingId, Would,
    rooms::{Person, Shared},
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use serde_json::Value;

/// One thing in a thread. It keeps its place for life and is replaced whole when it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written")]
pub struct Item {
    pub id: ItemId,
    pub thing: ThingId,
    /// Its place in the thread, counted from 1.
    pub n: u64,
    pub rev: Rev,
    pub at: Ms,
    /// The turn it belongs to.
    pub run: Option<RunId>,
    /// Only of a message that went into a turn that ran: it stands behind this place, where its agent read it, and behind
    /// everything until then. One that waits and has this is read when the turn is over, and not in the middle of it.
    /// Nothing also when an older version wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands: Option<u64>,
    #[serde(flatten, serialize_with = "written")]
    pub body: Body,
}

/// An item as it is kept and sent.
#[derive(Deserialize)]
struct Written {
    id: ItemId,
    thing: ThingId,
    n: u64,
    rev: Rev,
    at: Ms,
    run: Option<RunId>,
    #[serde(default)]
    stands: Option<u64>,
    body: Body,
    #[serde(default)]
    compacted: Option<Compacted>,
}

/// An older Nova knows a memory that was compacted only as a sentence. It reads that, and passes over what stands beside it.
fn written<S: Serializer>(body: &Body, to: S) -> Result<S::Ok, S::Error> {
    let mut all = to.serialize_map(None)?;
    if let Body::Compacted(it) = body {
        all.serialize_entry("body", &Body::Note(SHORTENED.into()))?;
        if *it != Compacted::default() {
            all.serialize_entry("compacted", it)?;
        }
    } else {
        all.serialize_entry("body", body)?;
    }
    all.end()
}

impl From<Written> for Item {
    fn from(it: Written) -> Self {
        let Written { id, thing, n, rev, at, run, stands, body, compacted } = it;
        let body = match body {
            Body::Note(text) if text == SHORTENED || text.starts_with(SUMMED) => {
                Body::Compacted(compacted.unwrap_or_default())
            }
            body => body,
        };
        Self { id, thing, n, rev, at, run, stands, body }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    Said(#[serde(with = "caller")] Said),
    /// What the agent says, as Markdown.
    Words {
        text: String,
        done: bool,
    },
    Thought {
        text: String,
        took: Option<Ms>,
    },
    Call(Call),
    /// What its agent did with Nova's own tools.
    Did(Did),
    /// One per turn, replaced as steps get done.
    Plan(Plan),
    Ask(Ask),
    Ended(Ended),
    /// What Nova itself has to say about the thread.
    Note(String),
    /// From here on somebody else speaks than before. It stands before the first that this one said or did.
    Speaks(Pick),
    Shared(Shared),
    /// Its program made the memory of the agent smaller. See `written`.
    #[serde(skip)]
    Compacted(Compacted),
    /// Made by a later version. It is shown as one line that says so, and kept as it is.
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub by: Who,
    pub text: String,
    /// Paths on the host, and what the person named with `@`: see `tools::NAMED`.
    pub files: Vec<String>,
    /// Who is to answer it. Kept with the message, because the thread's pick can change while it waits.
    pub pick: Option<Pick>,
    pub sent: Sent,
    /// It brings what came of these messages to other agents. The text has all of it for the agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answered>,
    /// The person wanted it back when the agent had it already, which was told right behind it to leave it out. An older
    /// Nova passes over this and says that the agent read it, which is so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_out: bool,
    /// Who and what one took from the list of a room: so it comes back into the box, and so it is sent again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chosen: Vec<Chosen>,
}

/// An older Nova knows nobody who is a program. It reads an agent that is nowhere, so it never takes these words for those
/// of the person, and passes over the name beside it.
mod caller {
    use super::{Said, ThingId, Who};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Written {
        #[serde(flatten)]
        said: Said,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caller: Option<crate::Caller>,
    }

    pub fn serialize<S: Serializer>(said: &Said, to: S) -> Result<S::Ok, S::Error> {
        let Who::Caller(by) = &said.by else { return said.serialize(to) };
        let caller = Some(by.clone());
        Written { said: Said { by: Who::Agent(ThingId(by.id.0)), ..said.clone() }, caller }.serialize(to)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Said, D::Error> {
        let Written { mut said, caller } = Written::deserialize(from)?;
        if let Some(by) = caller {
            said.by = Who::Caller(by);
        }
        Ok(said)
    }
}

/// What came of a message to another agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    /// The message that it answers.
    pub to: ItemId,
    pub from: ThingId,
    /// The last words of `from`, in its own talk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<ItemId>,
    /// How that turn ended. None: the message was taken back, or that session is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// Its first line, at most `LINE` letters.
    #[serde(default)]
    pub line: String,
}

/// All that one hears who goes on with the task of another. The talk so far it is told beside that.
pub const TAKES_OVER: &str =
    "Go on with this task from where it stands now. What is done stays done, so look at it and do not begin anew.";

impl Said {
    /// Its words become others, and whom one chose in them goes along.
    pub fn becomes(&mut self, text: String) {
        moves(&mut self.chosen, &self.text, &text, None);
        self.text = text;
    }

    /// Nobody said that: with `Act::Switch` this one takes over what was at work in its own thread.
    pub fn takes_over(&self, thing: ThingId) -> bool {
        self.by == Who::Agent(thing) && self.text == TAKES_OVER
    }
}

/// What is known of a memory that was compacted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compacted {
    /// So many tokens were in it before, and after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<u64>,
    /// What the agent still knows, as Markdown. Empty when its program does not say it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub says: String,
}

/// How a talk of before says that a memory was compacted, and how an older window still hears it.
pub const SHORTENED: &str = "The agent has shortened its memory. Of what stands above it knows only a summary now.";

/// The same of a program that did not look how full it was after that.
const SUMMED: &str = "Earlier messages are summed up now.";

/// The line of a session whose memory is being compacted, as an older window knows it. A newer one has its own words.
pub const SHORTENS: &str = "Shortening its memory";

/// The engine adds it to the answers of helpers that worked in copies. It is for the agent, and none of them said it.
pub const IN_COPIES: &str =
    "What they changed lies in their copies. The tool say with take: true, to: all brings all of it into the project.";

/// The note in a talk when the program of its agent could not give a message back. The message stays as it was, and comes
/// again right with this, so that whoever wanted it back knows which one it is.
pub const NOT_BACK: &str = "Could not take it back.";

/// So many letters of a message between two agents stand in its line.
pub const LINE: usize = 200;

/// The line of such a message.
pub fn said_line(text: &str) -> String {
    crate::plain_line(text).chars().take(LINE).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Me,
    /// Somebody else in the room. `Me` is always whose window it is.
    Person(Person),
    /// Another thread's agent.
    Agent(ThingId),
    /// Another program on this computer, through its own door. It is not the person, whatever it says. How it is written
    /// stands in `caller`.
    #[serde(skip)]
    Caller(crate::Caller),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
    /// Kept, not started. It can still be taken back.
    Waiting,
    /// Handed to the agent; not known yet whether it started.
    Starting,
    Taken,
    /// Handed over, and nothing came back that says it started. Never sent again by itself.
    Unsure,
    /// Never handed over: the agent could not start, or the turn before it went wrong. It can be sent again.
    NotSent,
    TakenBack,
}

/// The `result` of a file that was not there before.
pub const NEW_FILE: &str = "new file";
/// The `result` of a command that was to end and runs on, because nobody can say for sure which process it is.
pub const NOT_ENDED: &str = "Could not stop it";
/// How the `result` of a command ends that a clock of its program ended, behind the name of that program.
const CLOCK: &str = "'s time limit";

/// The `result` of a command that was fine until the clock of its program was over. `after`: nothing when nobody counted.
pub fn by_the_clock(after: Option<Ms>, program: &str) -> String {
    let many = |n: Ms, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    let after = after.map(|ms| {
        // It takes a moment to end one, and that is nothing that anybody set.
        let minutes = (ms / 1_000 + 30) / 60;
        match (minutes / 60, minutes % 60) {
            (0, 0) => many((ms / 1_000).max(1), "second"),
            (0, minutes) => many(minutes, "minute"),
            (hours, 0) => many(hours, "hour"),
            (hours, minutes) => format!("{} {}", many(hours, "hour"), many(minutes, "minute")),
        }
    });
    format!("Stopped{} by {program}{CLOCK}", after.map_or_else(String::new, |it| format!(" after {it}")))
}

/// The driver lost sight of a background command. This says nothing about its exit.
pub const COMMAND_UNSEEN: &str = "Nova can't tell if your command is still running.";
/// The `result` of a call of Codex for another program: what macOS wants, and for whom.
pub const NOT_LET: &str = "macOS has not allowed it yet. In System Settings, Privacy & Security, turn on ChatGPT Computer Use \
under Accessibility and under Screen Recording.";

/// The `result` of a command that looked for tests and found none.
pub const NO_TESTS: &str = "no tests";

/// What says that a command went well when it is over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proven {
    /// How it ended, as its agent says it.
    #[default]
    Exit,
    /// What it printed counts all its tests, and none of them failed.
    Count,
    /// Its agent says that it ended well, and what it printed speaks of an error.
    Unsure,
    /// Its agent says that it ended well, and what it printed counts in a way that Nova does not know.
    Strange,
    /// Nothing: its agent only says that it is over. Also for what a later Nova wrote.
    #[serde(other)]
    Nothing,
}

impl Proven {
    pub fn is_exit(&self) -> bool {
        *self == Self::Exit
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub tool: Tool,
    /// What says that a command that is over went well.
    #[serde(default, skip_serializing_if = "Proven::is_exit")]
    pub proven: Proven,
    /// A path below the workspace folder, a command, an address or what was searched for.
    pub target: String,
    /// What a command is for, in the words of its agent. Empty: it did not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// A short summary. Never the contents of a file read.
    pub result: String,
    /// What a press on it shows: the end of what a command said, a change as the lines it took and gave, or which lines
    /// were read. Of a file that was only read never what it holds. A guest does not get it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub out: String,
    /// So many lines stood before those in `out`, and are not here. They come when somebody asks for all of it. Never so in
    /// the store.
    #[serde(default, skip_serializing_if = "none_left")]
    pub cut: u32,
    /// The last lines with something in them of what a command said, each in the colours that its program gave it: `Inked`. Empty
    /// where it gave none, as nearly always when nobody but an agent reads it. A guest does not get it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inked: Vec<String>,
    /// When a command that runs last printed something. Nothing: it has not, or its program does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Ms>,
    pub state: CallState,
    pub took: Option<Ms>,
    pub changes: Option<Changes>,
    /// The number of tests in its result is its own. Who said so read the whole command, and here it can be a shorter one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tested: bool,
    /// Its turn does not wait for it: a command in the background, or a helper that works on. `state` says how it stands,
    /// also after that turn, until it has ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub behind: bool,
    /// A command exit that the driver needs Nova to tell the session about.
    #[serde(skip)]
    pub report_exit: Option<i64>,
    /// No longer listed as running, but a final exit code may still arrive.
    #[serde(skip)]
    pub exit_unknown: bool,
    /// Its program ended it by the clock and says nothing of that to the session, so Nova does.
    #[serde(skip)]
    pub unheard: bool,
    /// Its program gave a command no more than a title, so nobody can find what it started by its words.
    #[serde(skip)]
    pub titled: bool,
    /// It opened a browser within its agent's program, which stays open after it, or it closed that one.
    #[serde(skip)]
    pub holds: Option<bool>,
    /// The session of the helper that this call started, once it has said or done something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<ThingId>,
    /// What its program calls the kind of helper that it started: "Explore". Nothing for the ordinary one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Where it was done, when its program says so: the folder of a command, or the first file that it changed. Written down
    /// is only the first: two commands in two folders are not the same.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
    /// What it saw outside of Nova: a picture file on the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The skill that its agent called with this, by the name that its program uses. Only the engine gets it.
    #[serde(skip)]
    pub skill: String,
    /// The same as its program gave it, in base64. Only the engine gets it: it keeps the file.
    #[serde(skip)]
    pub saw: String,
}

impl Call {
    /// Its result is a number of tests and nothing else: "2 failed, 46 passed". Or that there were none.
    fn counts(&self) -> bool {
        let one = |it: &str| {
            let of = it.split_once(' ').filter(|it| it.1 == "passed" || it.1 == "failed");
            of.is_some_and(|it| it.0.bytes().all(|b| b.is_ascii_digit()))
        };
        self.result == NO_TESTS || self.result.split(", ").all(one)
    }

    /// What came of it, in the words of its engine. Empty where that is a number of tests and it only read: an older engine took
    /// it from whatever a command printed, also from an old log.
    pub fn own_result(&self) -> &str {
        // Of a long command the end is not kept, and there its tests can stand.
        let only_reads = || match self.tool {
            Tool::Run => !self.target.ends_with('…') && crate::only_reads(&self.target),
            // Codex says so of a command that only reads.
            Tool::Read | Tool::Search => true,
            _ => false,
        };
        if self.counts() && !self.tested && only_reads() { "" } else { &self.result }
    }

    /// Before its command is made shorter: whether the number in its result stays one of its own.
    pub fn knows_its_tests(&mut self) {
        self.tested = self.tool == Tool::Run && self.counts() && !self.own_result().is_empty();
    }
}

/// So many of the last lines keep their colours.
pub const INKED: usize = 5;

/// The colour of some letters of a line: one bit each for red, green and blue, as the terminals count them, and 8 for what a
/// program says more quietly. 0: that of the others. In the line it stands as an escape sign and its number before the letters.
pub type Ink = u8;

/// The parts of a line of `Call::inked`.
pub fn inks(line: &str) -> Vec<(Ink, &str)> {
    let mut parts = line.split('\u{1b}');
    let first = parts.next().map(|it| (0, it));
    let of = |it: &'_ str| it.chars().next().and_then(|c| c.to_digit(10)).map_or(0, |it| it as Ink);
    let rest = parts.map(|it| (of(it), it.get(1..).unwrap_or("")));
    first.into_iter().chain(rest).filter(|it| !it.1.is_empty()).collect()
}

fn none_left(lines: &u32) -> bool {
    *lines == 0
}

/// So many of the last lines of what failed stay, for its row says why with three of them.
const SAYS: usize = 4;
/// What is shorter goes as it is.
const SHORT: usize = 120;
/// And so does what would still be longer than this.
const MOST: usize = 600;

impl Item {
    /// Of a step that is over only the last line of what it said, and a few of one that failed.
    pub fn cut(&mut self) {
        let Body::Call(it) = &mut self.body else { return };
        // What a helper said begins its line. Of a patch of several files only this says which they were.
        if it.state == CallState::Running
            || it.tool == Tool::Agent
            || it.out.len() <= SHORT
            || it.tool == Tool::Write && crate::proof::is_several(it)
        {
            return;
        }
        let lines = if it.state == CallState::Done && !it.result.contains("failed") { 1 } else { SAYS };
        let out = it.out.trim_end();
        let says = |at: &usize| !out[at + 1..].lines().next().unwrap_or_default().trim().is_empty();
        let from = out.match_indices('\n').map(|(at, _)| at).rev().filter(says).nth(lines - 1).map_or(0, |at| at + 1);
        it.inked.drain(..it.inked.len().saturating_sub(lines));
        if from > 0 && out.len() - from <= MOST {
            (it.cut, it.out) = (out[..from].lines().count() as u32, out[from..].into());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    #[default]
    Read,
    Search,
    Write,
    Run,
    Web,
    Agent,
    Other(String),
}

/// What an agent has in hand outside of Nova: a browser, or the computer of the person.
pub const OUTSIDE: [&str; 6] =
    ["Chrome", "Edge", "Playwright's browser", "a browser of Codex", "your Mac", "your computer"];

impl Tool {
    /// It works in a page or in another program, and its picture is a look at that.
    pub fn is_outside(&self) -> bool {
        matches!(self, Self::Other(name) if name == "JavaScript" || OUTSIDE.contains(&&**name))
    }

    /// Whether Nova can keep a yes for this in a session: only what the person could see whole. A tool of a service has no
    /// more than its name, and one without a name could be anything.
    pub fn can_hold(&self, target: &str) -> bool {
        let whole = target.len() < TARGET && !target.ends_with('…');
        whole && if let Self::Other(name) = self { !name.is_empty() } else { !target.is_empty() }
    }
}

/// A yes for always that holds in every session on this computer, given by the person to this agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lasting {
    pub agent: String,
    pub tool: Tool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
}

/// Longer ones are cut.
pub const TARGET: usize = 8_000;

/// The result of a step that wanted another browser: nobody refused it, and it goes on in Nova's.
pub const IN_NOVA: &str = "Opened in Nova";

impl Call {
    /// Somebody said no to it.
    pub fn is_refused(&self) -> bool {
        self.state == CallState::Refused && !self.is_in_nova()
    }

    /// Nobody stopped it and nothing went wrong with it: see `by_the_clock`.
    pub fn is_by_the_clock(&self) -> bool {
        self.state == CallState::CutOff && self.result.starts_with("Stopped ") && self.result.ends_with(CLOCK)
    }

    pub fn is_in_nova(&self) -> bool {
        self.state == CallState::Refused && self.result == IN_NOVA
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    #[default]
    Running,
    Done,
    Failed,
    /// The turn ended before it did.
    CutOff,
    /// The person said no to it, so it never ran, whatever its program makes of that.
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub phases: Vec<Phase>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phase {
    /// Empty when the agent gave one flat list.
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub state: StepState,
    /// Behind this place of the talk its agent called it done first: what came of it stands before. Nothing also when an
    /// older engine keeps the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Todo,
    Now,
    Done,
}

/// A question only the person can answer. When its item has no `run` it was asked with Nova's own tool and outlives the
/// turn: an answer that comes later is the agent's next message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    /// Also the id of its item, so an answer finds its question and nothing else.
    pub id: AskId,
    pub kind: AskKind,
    pub text: String,
    pub why: String,
    /// The agent wants to use a window of the computer, called about so. The first answer lends it, and the window of
    /// Nova that gives this answer has lent it before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// It comes from a window that is lent. Only the person answers it, the window of Nova that lends it hears the answer
    /// here, and the agent hears nothing of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Needs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub would: Option<Would>,
    /// The helper within the program of its session that asks this. The answer goes to the session all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<ThingId>,
    #[serde(default, skip_serializing_if = "Wants::is_leave")]
    pub wants: Wants,
    pub state: AskState,
}

impl Ask {
    /// An agent wants to know something, so anybody in a room may say it. Whatever gives a right is the owner's alone.
    pub fn is_for_a_room(&self) -> bool {
        self.wants == Wants::Word && matches!(self.kind, AskKind::Choice { .. })
    }

    /// What agents read of it: what it is about only where the person said yes to that.
    pub fn for_agents(&self) -> &str {
        let yes = match (&self.state, &self.kind) {
            // The last choice is the no.
            (AskState::Answered(Answer::Picked(at)), AskKind::Choice { options, .. }) => {
                at.len() == 1 && (at[0] as usize) + 1 < options.len()
            }
            _ => false,
        };
        if self.wants == Wants::Tells && !yes { WITHOUT_NAME } else { &self.text }
    }

    /// Only who sits at the computer of that window can say yes to it.
    pub fn is_given_there(&self) -> bool {
        self.window.is_some() || self.needs.is_some()
    }
}

pub const WITHOUT_NAME: &str = "Allow this session to message that one?";

/// Who may answer it. Whoever makes a question has to say so: a rule of the person, or what Nova knows of them, answers
/// only what an agent wants to know, and never presses a yes that gives a right or starts something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wants {
    /// An agent wants to know something, and asked with the tool for questions.
    Word,
    /// A program waits for a yes and gave only a title of what for. That may stand for anything, so Nova keeps no yes to it.
    Title,
    /// An agent has a plan and goes on when the person has read it. An older window takes it for `Leave`.
    Plan,
    /// An agent wants sessions that other programs began. The first choice opens the list in the window with the `why` of the
    /// question in the search, and is given when something came: `Act::Bring`. An older window takes it for `Leave`.
    Sessions,
    /// Whether a session may write to another one elsewhere. Without a yes no agent hears what that one is called:
    /// `Ask::for_agents`. An older window takes it for `Leave`.
    Tells,
    /// An agent wants to be signed in on a page, see `WantsIn`. Only the person answers that, and no agent reads as whom. An
    /// older window takes it for `Leave`.
    SignsIn,
    /// Nobody asks this any more. An older engine did, before a browser or programs outside of Nova.
    Outside,
    /// Nova itself, or a program, waits for a yes. Also what an older engine wrote down without a word about it.
    #[default]
    #[serde(other)]
    Leave,
}

impl Wants {
    fn is_leave(&self) -> bool {
        *self == Self::Leave
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    /// May it do this? Only a press answers it, never words typed in the chat.
    Permission {
        tool: Tool,
        target: String,
        /// Its program can keep a yes for the rest of the talk. Else `AllowAlways` would be a yes for once.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        always: bool,
    },
    Choice {
        options: Vec<Choice>,
        /// More than one may be picked.
        many: bool,
        /// Own words are fine too.
        free: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskState {
    Open,
    Answered(Answer),
    /// The turn ended first, so no answer counts any more.
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Allow,
    /// Allow this and everything like it until the thread ends.
    AllowAlways,
    Deny,
    /// Places in `options`.
    Picked(Vec<u32>),
    Words(String),
}

impl Answer {
    /// Only a press allows, only a real option counts, and words only where they were asked for. No is always an
    /// answer.
    pub fn fits(&self, kind: &AskKind) -> bool {
        match (kind, self) {
            (_, Self::Deny) | (AskKind::Permission { .. }, Self::Allow | Self::AllowAlways) => true,
            (AskKind::Choice { options, many, .. }, Self::Picked(picked)) => {
                let twice = picked.iter().enumerate().any(|(i, p)| picked[..i].contains(p));
                let one = picked.len() == 1 || *many && !picked.is_empty();
                one && !twice && picked.iter().all(|p| (*p as usize) < options.len())
            }
            (AskKind::Choice { free, .. }, Self::Words(words)) => *free && !words.trim().is_empty(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    pub why: Why,
    pub took: Ms,
    /// The tokens of this answer, its helpers not counted.
    pub spent: Option<Spent>,
    /// The model that gave it, by its program's own name for it, once that has said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Whose turn it was: what `Pick::agent` holds. Empty in what was kept before 25 December 2026.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    /// Files that are others after it though no step says so: a command wrote them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrote: Vec<Wrote>,
    /// What came out of it for the person to look at, each by its address: files, and sites of this computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made: Vec<String>,
    /// More about each site among these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<Site>,
    /// Those of `made` that its last words name only in a list of four or more, so none of them is the result. An older window passes
    /// over it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listed: Vec<String>,
    /// The last file or site of this computer that the agent opened for the person. It can be none of `made`: an older one, or one
    /// that lies elsewhere. Nothing: it opened none, or an engine from before 0.0.15 ended it. An older window passes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// It was ended for this message, which is for somebody else. Nothing went wrong, and nobody stopped the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_on: Option<ItemId>,
    /// It was cut so that the same agent reads this message at once. Nobody stopped the work. An older Nova passes over this
    /// and says that the person stopped it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steered: Option<ItemId>,
    /// The limit that ended it is one of credits or money, or its program did not say which. Nothing goes on by itself then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pays: bool,
    /// It did a step of a plan and said that it could not: why. An older window passes over it and says "Done".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gave_up: Option<String>,
    /// With it a whole plan was through: what all its steps came to. An older window passes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Box<Through>>,
    /// What the person could say next, when its program had an idea. It comes a moment later than the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offers: Option<String>,
    /// Which pages were read for it, and which could not be, as Nova wrote it down. An older window passes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Box<crate::sources::Read>>,
    /// When a file of code that it changed was last another one, by the clock of its folder: also a command writes some.
    /// Nothing: none was, the folder is watched by nobody, or an engine from before 0.0.12 ended it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<Ms>,
    /// Why the request failed that ended it, when that is known. An engine or window from before passes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<crate::Reason>,
    /// Whether Nova knows all that its commands changed. `false`: another agent worked in the same folder, or git did not say
    /// it. Nothing: none ran, or an engine from before asked nobody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<bool>,
    /// What the same command measured before the first change and after the last one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<crate::proof::Measured>,
}

/// Of what a turn made and nobody showed: what goes before what, when one is to look at it. Nothing of what one reads or hears.
fn looks(url: &str) -> Option<u8> {
    match files::file_path(url).map(|it| FileKind::of(&it)) {
        None | Some(FileKind::Page) => Some(0),
        Some(FileKind::Pdf) => Some(1),
        Some(FileKind::Plug(_)) => Some(2),
        Some(FileKind::Video) => Some(3),
        Some(FileKind::Picture) => Some(4),
        Some(FileKind::Solid | FileKind::Blender) => Some(5),
        Some(FileKind::Markdown | FileKind::Table | FileKind::Sound | FileKind::Text) => None,
    }
}

impl Ended {
    /// What its person is to look at: what the agent showed, whatever that is. Else the first page that it names, and so on. Of
    /// pictures the last one, for one says what was before and then what is now. Nothing of a list of many. `seen`: this one was
    /// seen elsewhere.
    pub fn result(&self, seen: impl Fn(&str) -> bool) -> Option<&str> {
        if let Some(it) = self.shown.as_deref() {
            return Some(it).filter(|it| !seen(it));
        }
        let all = self.came().enumerate().filter(|(_, it)| !seen(it) && self.listed.iter().all(|listed| listed != it));
        let all = all.filter_map(|(n, it)| Some((looks(it)?, n, it)));
        all.min_by_key(|(looks, n, _)| (*looks, if *looks == 4 { usize::MAX - n } else { *n })).map(|it| it.2)
    }

    /// What the agent showed, and all else that came out of it.
    pub fn came(&self) -> impl Iterator<Item = &str> {
        let alone = self.shown.iter().filter(|it| !self.made.contains(it));
        alone.chain(&self.made).map(|it| &**it)
    }
}

/// What a plan came to whose last step is done, told once under that step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Through {
    /// The place of the message that its first step began with.
    pub from: u64,
    /// Its first turn and its last one that changed something.
    pub turns: [RunId; 2],
    pub steps: u32,
    /// So many of them were done in talks of their own. What those changed is not in here.
    #[serde(default)]
    pub helpers: u32,
    /// How long all of its turns here worked.
    pub took: Ms,
    /// What is surely of this thread. What others changed in the same folder is not in it.
    pub files: Vec<Wrote>,
    /// Files that somebody else had a hand in too, or may have had.
    #[serde(default)]
    pub unsure: u32,
}

/// A server of this computer that shows pages, by its port: `localhost` and `127.0.0.1` are the same one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub port: u16,
    /// The title of its page. Empty when it has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wrote {
    /// From the top of the repository, with `/`.
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// It was not there before that turn. One from an older version does not say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    #[default]
    Done,
    /// The person stopped it.
    Stopped,
    /// The host or the agent died. The thread can go on.
    CutOff,
    /// In plain words, with what to do.
    Failed(String),
    /// The plan's limit is reached; when it opens again, if known.
    Limit { until: Option<Ms> },
}

/// What is in the memory of the agent that works in a thread, in tokens, as its program said it last. What it does not
/// say is `None`, never zero and never a guess.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fill {
    pub used: u64,
    pub all: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Parts>,
    /// From here on it shortens the talk by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortens_at: Option<u64>,
    /// How often it was shortened since the agent began with this talk. The host counts.
    #[serde(default, skip_serializing_if = "none")]
    pub shortened: u32,
}

impl Fill {
    /// As a part of all.
    pub fn part(&self) -> f32 {
        (self.used as f32 / self.all.max(1) as f32).min(1.0)
    }

    /// How full it is when its program makes room by itself.
    pub fn mark(&self) -> Option<f32> {
        self.shortens_at.map(|at| at as f32 / self.all.max(1) as f32).filter(|at| *at < 1.0)
    }
}

fn none(count: &u32) -> bool {
    *count == 0
}

/// What `Fill::used` is made of. Together they are all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    pub talk: u64,
    /// What it read in files. When its program does not say, that is within the talk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    /// Its tools and rules: all that it is told before anybody says something.
    pub tools: u64,
    /// So much of that is rules, when its program says them apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<u64>,
}

/// What a turn used. What is not known is `None`, never zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    /// Of `input`, what was written into the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<u64>,
    /// Of `output`, what it thought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<u64>,
    pub dollars: Option<f64>,
    /// Memory in use and its limit, in tokens.
    pub memory: Option<(u64, u64)>,
}

#[cfg(test)]
mod caller_tests {
    use super::*;

    #[test]
    fn words_of_a_program_are_an_agents_to_an_older_nova_and_never_the_persons() {
        let id = crate::CallerId::new();
        let by = Who::Caller(crate::Caller { id, name: "Editor".into() });
        let said = Said {
            by,
            text: "say x".into(),
            files: vec![],
            pick: None,
            sent: Sent::Waiting,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        let body = Body::Said(said.clone());
        let written = serde_json::to_value(&body).unwrap();
        assert_eq!(serde_json::from_value::<Body>(written.clone()).unwrap(), body);
        // The older one reads what it knows, which is this without the name.
        let older: Said = serde_json::from_value(written["said"].clone()).unwrap();
        assert_eq!(older, Said { by: Who::Agent(ThingId(id.0)), ..said.clone() });
        // All others stay as they were.
        let mine = Said { by: Who::Me, ..said };
        assert_eq!(
            serde_json::to_value(Body::Said(mine.clone())).unwrap()["said"],
            serde_json::to_value(mine).unwrap()
        );
    }
}

#[test]
fn a_step_is_cut_to_its_last_lines_and_says_so() {
    let step = |tool, state, result: &str, out: &str| Item {
        id: ItemId(uuid::Uuid::nil()),
        thing: ThingId(uuid::Uuid::nil()),
        n: 1,
        rev: 1,
        at: 1,
        run: None,
        stands: None,
        body: Body::Call(Call { tool, state, result: result.into(), out: out.into(), ..Call::default() }),
    };
    let cut = |mut it: Item| {
        it.cut();
        let Body::Call(it) = it.body else { panic!("a step") };
        (it.out, it.cut)
    };
    let long: String = (1..=40).map(|n| format!("line {n}\n\n")).collect();
    assert_eq!(cut(step(Tool::Run, CallState::Done, "ok", &long)), ("line 40".into(), 78));
    let why = "line 37\n\nline 38\n\nline 39\n\nline 40";
    assert_eq!(cut(step(Tool::Run, CallState::Failed, "exit 1", &long)), (why.into(), 72));
    assert_eq!(cut(step(Tool::Run, CallState::Done, "2 failed", &long)), (why.into(), 72));
    // One long line stays what it is, and so do what still runs, what a helper said and what is short.
    let one = "a".repeat(5_000);
    assert_eq!(cut(step(Tool::Run, CallState::Done, "ok", &one)), (one.clone(), 0));
    for (tool, state, out) in [
        (Tool::Run, CallState::Running, &*long),
        (Tool::Agent, CallState::Done, &long),
        (Tool::Run, CallState::Done, "one\ntwo"),
        (Tool::Read, CallState::Done, ""),
    ] {
        assert_eq!(cut(step(tool, state, "ok", out)), (out.into(), 0));
    }
}
