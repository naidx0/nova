use crate::{
    Along, Fill, Goal, HostId, Ms, Pick, Rev, RoutineId, ThingId, Times, Waiting, Who, WorkspaceId, clip, first_name,
    plain_line,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a piece of work lives: its threads, pages, terminals, rooms and drawings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub rev: Rev,
    pub name: String,
    /// The folder agents and terminals start in.
    pub folder: Option<String>,
    /// Put away: not in the list, nothing deleted.
    pub closed: bool,
    pub made: Ms,
    /// All available skills are on unless switched off in this project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_off: Vec<crate::SkillId>,
}

impl Workspace {
    /// A new one, in which nothing is yet.
    pub fn new(id: WorkspaceId, name: String, folder: Option<String>, made: Ms) -> Self {
        Self { id, rev: 0, name, folder, closed: false, made, skills_off: vec![] }
    }
}

/// The line of a session that the person stopped, until something is said there again.
pub const STOPPED: &str = "Stopped";
/// What came of a command that ended because somebody else goes on with the task.
pub const LEFT_OFF: &str = "Not finished";
/// In the line of a session whose program sends a request once more by itself, behind why it has to.
pub const TRIES: &str = ". Trying again";

/// So long after the last sign of a helper it is quiet: a step can take its time, and between two of them nobody knows
/// what its model does.
pub const SILENT: Ms = 3 * 60_000;
/// `did` is written anew no more often than this.
const DID: Ms = 15_000;

/// So far ahead of the clock of the engine a press may be. Computers differ by minutes, and by hours where somebody set the
/// clock by hand. One that is further on is wrong, and its time would stand over all others until that day has come.
pub const AHEAD: Ms = 24 * 3_600_000;

/// How a helper stands, whoever started it. What matters most comes first, and in this order they stand beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fares {
    /// Only the person can go on: it asks, or what it changed in its copy waits.
    Needs,
    /// It is over before its end. Its line says why. A limit and a press on Stop are no failure.
    Stopped {
        failed: bool,
    },
    /// Nothing came of it for a while, and no step of it runs.
    Quiet,
    Works,
    /// It is waiting for a command, room on its computer or the return of its plan.
    Waits,
    /// It did not get to its end, and the person has decided: they go on without it, or another one does its work.
    Aside,
    Done,
}

/// What a computer has too little of for one more helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lacks {
    Memory,
    Processor,
    /// Nobody measured what, or a newer version has a word for it.
    #[serde(other)]
    Room,
}

/// Anything a person can open. The row the list shows; what is inside is its items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    pub id: ThingId,
    pub rev: Rev,
    pub workspace: WorkspaceId,
    pub kind: Kind,
    #[serde(deserialize_with = "name")]
    pub name: String,
    /// The first line of what was said first, when the name leaves out some of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// What is happening, or what came of it, in a few words.
    pub line: String,
    pub mark: Mark,
    /// While its mark is `Stopped`: the limit of its plan did that, and it is no fault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<AtLimit>,
    /// Which piece of work it is at, or was at last: it goes up when new work begins, and stays while the same work goes on
    /// by itself. The store counts, see `Write::put_thing`. 0: nobody counts, as in an engine from before 0.0.12.
    #[serde(default, skip_serializing_if = "nothing")]
    pub task: u32,
    pub settled: bool,
    /// When the person put it away. Only of one that is settled, and an engine from before 0.0.10 does not say it: see `put_away`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<Ms>,
    pub made: Ms,
    /// When something last happened in it. The list is sorted by this.
    pub touched: Ms,
    /// The thread whose agent started it.
    pub from: Option<ThingId>,
    /// It works on this other computer. Nothing: on the one that says this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Box<crate::afar::On>>,
    /// A helper within the program of `from`. It is a session to look into: nobody can write to it, it stands in no list,
    /// and it ends with that program. The call that started it has its id.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inside: bool,
    /// Of such a helper: that call. The helper is known by it from before it has a session until after its end. An engine from
    /// before this does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<crate::ItemId>,
    /// This helper had failed or was stopped when the person put it away: they go on without it. `Act::Settle` says so. Within
    /// a program it is settled anyway.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without: bool,
    /// Of such a helper: what its program calls its kind, and how many steps it took.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "nothing")]
    pub steps: u32,
    /// Such a helper works at the maker of its agent, and that program said so. On no computer that Nova knows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    /// Whoever started it said that it only watches work somewhere else, and where. It never ran there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    /// Its agent opened this page to work on it by itself, and not to show it: nobody has to look at it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub behind: bool,
    /// It is behind only because nobody asked for it and there was enough beside the session, or because the person had closed
    /// it: no page to work on. An older engine does not say it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extra: bool,
    /// The person asked its agent to see it, so it comes in front beside the session. Else it only stands there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wanted: bool,
    /// The person closed what an agent opened. Until they ask for it, it comes back only behind.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shut: bool,
    /// Of a page that its agent opened: that one may be there as the person, where they let agents use their sign-ins. Not
    /// where others are at the table and not where nobody sits. An older engine does not say it, and then it is nobody.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person: bool,
    /// The session that a page or a terminal belongs to since the person put it there. It gives that one's agent no
    /// right to it, which `from` does. Itself: it stands alone, whoever opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<ThingId>,
    /// The group that the person put it into, by its name: so it is the same group on every computer and in every
    /// window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// What its agent may do, when the person chose that for this session alone. Its computer knows it for itself too: an
    /// older version loses it here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<crate::JustHere>,
    /// The agent whose program said that it may not work without asking, though the person lets it: so an organisation can
    /// have settled it, or a file of the program itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forbidden: Option<String>,
    /// Nova's own session in a store that is new: nobody has chosen what agents may do, and nobody has said a word yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks_may: bool,
    /// The person wants it on top of its group, whatever happens in the others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// It is ordered, and its computer has no room for it yet: nothing of it runs. An older version sees it at work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Then what is missing. Nothing: its plan is used up, or an older version said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lacks: Option<Lacks>,
    /// The part of the work that this helper was started for, as whoever started it calls it. Those of one part stand
    /// together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// The helpers that were started for the same message. One that a helper started does not say it: it belongs to the batch
    /// of that one. An engine from before 0.0.12 does not say it either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<crate::BatchId>,
    /// While it works: when its program last did or said something. Told a few times a minute at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did: Option<Ms>,
    /// While its line says that its program tries again (`TRIES`): when it does so. Nothing: at once, or nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<Ms>,
    /// Another program on this computer started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<crate::Caller>,
    /// It is one run of this routine: it stands in no list, only behind the routine, unless it needs the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<RoutineId>,
    /// The store keeps it, whoever writes the row.
    #[serde(default, skip_serializing_if = "Times::is_empty")]
    pub times: Times,
    /// How full the memory of its agent is, once its program has said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    /// The program and the model that answered last, by that program's own name for it, once it has said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Pick>,
    /// The sign-in that its last turn ran with, as `account_key` writes it. Nothing while its agent has only one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Who has the turn that runs now, or stands at the limit of its plan, as the person chose it. Who comes next is in
    /// `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_it: Option<Pick>,
    /// Where and as whom its turns really ran, the first one first. Its engine writes it when a turn begins, and only what is
    /// another than before. An engine from before 0.0.11 does not say it, and then nobody knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ran: Vec<Ran>,
    /// When the person last said something to its agent themselves. No helper, routine or goal is that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke: Option<Ms>,
    /// Its last moment with the person: they wrote there, or it or somebody who helps it asked them something. Nothing else
    /// moves it in the list (decided 131). The store keeps it, whoever writes the row, and an older engine does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moment: Option<Ms>,
    /// Last report from the running program, including between turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    /// Commands whose results this session still expects after giving an answer. Includes Nova terminals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// The person allowed its agent something for always.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allowed: bool,
    /// The top folder of the repository that its agent works in, by the whole path, when that is not in its project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works: Option<String>,
    /// The branch that lies in the folder it works in. Nothing where git keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// It works in a copy of its project that nobody else is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<Box<Copied>>,
    /// What it works towards by itself, or did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<Goal>,
    /// On Nova itself: what the person allowed on its computer for always and for every session. An older version loses it,
    /// and then it is asked again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lasting: Vec<crate::Lasting>,
    /// On Nova itself: the short name that the person gave to its computer. Nothing: each window makes the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nick: Option<String>,
    /// On Nova itself: how its face looks. Nothing: as it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Face>,
    /// On Nova itself: after how long its computer puts away what nobody used. Nothing: as it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tidy: Option<Tidy>,
    /// Nova put it away because nobody used it, and the person has not heard of that or said nothing to it yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tidied: bool,
    /// Nova put it away, and nobody pressed that. It says so for as long as it is settled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_itself: bool,
    /// On Nova itself: in which order the person wants the panels of what is known. Nothing: as they come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panels: Option<Sorted>,
    /// On Nova itself: in which order the person put the heads of the list of sessions, by their names. The empty one is
    /// Default. Nothing: as they come. An older version loses it here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heads: Option<Sorted>,
    /// On Nova itself: whether the helpers of a session are shown as a board. Nothing: as a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Board>,
    /// On Nova itself: sessions on its computer are called after their first words, and no agent names them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unnamed: bool,
    /// On Nova itself: it keeps the programs of the agents on its computer up to date, until a person says no.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renews: bool,
    /// On Nova itself: a session that a limit cut off waits for the person, also once that is over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stays: bool,
    /// On Nova itself: which browser the agents on its computer use.
    #[serde(default, skip_serializing_if = "Browser::is_novas")]
    pub browser: Browser,
    /// On Nova itself: the agents that may something else than the others on its computer. Its computer knows it for itself
    /// too: an older version loses it here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differs: Vec<crate::AgentMay>,
    /// Where its file lay before it got the name that the person gave it, the last one at the end. What was said then still
    /// finds it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    /// Its agent works only on these frames of a drawing, until the person points at something else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Box<Along>>,
    /// The messages in it that nobody has read, as the person put them, and the one that is being changed.
    #[serde(default, skip_serializing_if = "Waiting::is_empty")]
    pub waiting: Waiting,
    /// It goes on with the work of another one, or another one with its. An older version passes over it.
    #[serde(default, skip_serializing_if = "Relay::is_empty")]
    pub relay: Relay,
    /// It goes on at another computer, or went there. An engine from before 0.0.12 does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Box<Elsewhere>>,
    /// The version of its plan that the person put away: `Plan::version`. An engine from before 0.0.12 does not say it, and
    /// then each window keeps it for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_off: Option<uuid::Uuid>,
    /// It began with all that was said in another one. An engine from before 0.0.15 does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked: Option<Box<Forked>>,
}

/// Where a session has what was said before its first own message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forked {
    pub from: ThingId,
    /// The place of the line that says so. All before it was said there.
    pub n: u64,
    /// The person has said nothing in it yet, so who answers and where can still be another one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    /// What did not come along, in one sentence. Empty: all of it did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub left: String,
    /// The first one did not work in the folder of the project, so the same folder is no choice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
}

/// Why another one cannot begin with what was said there.
impl Forked {
    pub const INSIDE: &str = "This helper runs inside another agent. Fork the session that started it.";
    pub const FAR: &str = "This session runs on another computer. Fork it there.";
    pub const ALONE: &str = "This session runs automatically, so it can't be forked.";
    pub const CALLED: &str = "Another app started this session, so it can't be forked.";
}

/// Where a session goes on, and as which one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Elsewhere {
    pub host: Host,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nick: Option<String>,
    pub thing: ThingId,
    pub way: Leaving,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leaving {
    /// It works here to the end of its turn first.
    Waits,
    /// All of it is on its way, and it can still stay.
    Goes,
    /// All of it is there, and that computer has not heard yet that it is its own now. Nothing happens here any more.
    Closed,
    /// The same, and that computer is not paired any more. It may have begun there, so only the person lets it go on here.
    Lost,
    /// It is there. Also what an older version makes of a word that it does not know.
    #[default]
    #[serde(other)]
    Went,
}

impl Elsewhere {
    /// Nobody writes here any more.
    pub fn is_shut(&self) -> bool {
        self.way != Leaving::Waits
    }

    pub fn may_stay(&self) -> bool {
        matches!(self.way, Leaving::Waits | Leaving::Goes | Leaving::Lost)
    }
}

/// How far a helper is with the parts of its work, and who goes on with whose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
    /// This one goes on with the work of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ThingId>,
    /// That one goes on with the work of this one, which was stopped for it. Nothing more comes of this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<ThingId>,
    /// So many parts are finished, with those from before it, of so many. 0 of 0: nobody kept a list.
    #[serde(default, skip_serializing_if = "nothing")]
    pub done: u32,
    #[serde(default, skip_serializing_if = "nothing")]
    pub of: u32,
    /// The part that it is at, or that comes next.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub next: String,
}

impl Relay {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// So many of them a row keeps.
pub const RAN: usize = 6;

/// The computer, the agent and the folder of its turns from this time on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ran {
    pub at: Ms,
    /// The computer whose engine started the program.
    pub host: Host,
    /// What it was started with.
    pub pick: Pick,
    /// The model that answered, by its program's own name, once that has said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lies: Option<Lies>,
    /// What its program may do, as it was started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<crate::Rights>,
    /// Its sign-in, as `account_key` writes it. Nothing while its agent has only one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// What the folder of a turn is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lies {
    /// That of its project, where others work too.
    Project,
    /// Nova made it for this session alone.
    Copy,
    /// The person has it beside their project.
    Worktree,
    #[serde(other)]
    Unknown,
}

impl Lies {
    /// In the middle of a line.
    pub fn says(self) -> &'static str {
        match self {
            Self::Project => "in the folder of the project",
            Self::Copy => "in a separate copy",
            Self::Worktree => "in a worktree",
            Self::Unknown => "in",
        }
    }
}

/// Which browser an agent uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    /// The person is asked each time.
    Ask,
    Any,
    /// Nova's pages. Another one only when the person named it, or a page of Nova cannot do what is needed: then they are asked.
    #[default]
    #[serde(other)]
    Nova,
}

impl Browser {
    fn is_novas(&self) -> bool {
        *self == Self::Nova
    }
}

fn nothing(count: &u32) -> bool {
    *count == 0
}

/// How the helpers of every session are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// In columns. Otherwise as a list.
    #[serde(default)]
    pub on: bool,
    /// When the person chose it: of two the later one counts, on each of their computers.
    #[serde(default)]
    pub at: Ms,
}

/// The colour and the shape of Nova's face, by name. A window that does not know one of them draws that as it came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub shape: String,
    /// When the person chose it: of two the later one counts, on each of their computers.
    #[serde(default)]
    pub at: Ms,
}

/// By what the panels of what is known stand in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortedBy {
    /// As the person put them.
    Hand,
    Newest,
    Name,
    /// Also what an older window makes of one that it does not know.
    #[default]
    #[serde(other)]
    Used,
}

/// In which order the person wants those panels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sorted {
    #[serde(default)]
    pub by: SortedBy,
    /// The names of all that stood there when the person put one of them somewhere, also while another order holds. What is
    /// about the person is the empty one. Empty: nobody ever did.
    #[serde(default)]
    pub hand: Vec<String>,
    /// When the person chose it: of two the later one counts, on each of their computers.
    #[serde(default)]
    pub at: Ms,
    /// Advances when an edit is made at `LAST` so a later edit always outranks its predecessor regardless of group names.
    #[serde(default, skip_serializing_if = "zero_rev")]
    pub rev: u64,
}

fn zero_rev(n: &u64) -> bool {
    *n == 0
}

impl Sorted {
    /// The year 10000: no clock shows it, and after such a one none could be later.
    const NEVER: Ms = 253_402_300_800_000;
    /// The last valid millisecond before `NEVER`.
    pub const LAST: Ms = Self::NEVER - 1;

    /// Of two the higher one counts, wherever they meet: the later one, and of the same moment always the same one.
    /// Nothing: it counts nowhere.
    pub fn rank(&self) -> Option<(Ms, u64, &[String])> {
        (self.at < Self::NEVER && self.rev < u64::MAX).then_some((self.at, self.rev, &*self.hand))
    }
}

/// What nobody used for so long goes by itself: sessions settle, and tabs close.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidy {
    /// The sessions. 0: never.
    pub hours: u32,
    /// The tabs of a window. Nothing: it was chosen while there was one choice for both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<u32>,
    /// When the person chose it: of two the later one counts, on each of their computers.
    #[serde(default)]
    pub at: Ms,
}

impl Tidy {
    /// All there is to choose from. Of sessions whoever chose for both keeps one of `TABS`.
    pub const TABS: [u32; 6] = [0, 6, 12, 24, 72, 168];
    pub const SESSIONS: [u32; 6] = [0, 24, 72, 168, 336, 720];
    /// As it came.
    pub const FIRST: Self = Self { hours: 0, tabs: Some(12), at: 0 };

    pub fn tabs(&self) -> u32 {
        self.tabs.unwrap_or(self.hours)
    }

    pub fn is_a_choice(&self) -> bool {
        Self::TABS.contains(&self.tabs()) && (Self::SESSIONS.contains(&self.hours) || Self::TABS.contains(&self.hours))
    }
}

/// So many letters the short name of a computer has at most.
pub const NICK: usize = 10;

/// A plan is used up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtLimit {
    /// When it opens again, if its program said so.
    pub until: Option<Ms>,
}

/// What a session is called until its first message.
pub const NEW: &str = "New session";

/// It was called a thread once, and those that nobody wrote in are stored like that.
fn name<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let name = String::deserialize(from)?;
    Ok(if name == "New thread" { NEW.into() } else { name })
}

impl Thing {
    /// Another one that begins with what was said in this. `n` is the place of the line that says so.
    pub fn fork(&self, id: ThingId, n: u64, at: Ms) -> Self {
        let name = clip(&format!("Fork of {}", self.name), 160);
        Self {
            group: self.group.clone(),
            forked: Some(Box::new(Forked {
                from: self.id,
                n,
                fresh: true,
                left: String::new(),
                apart: self.copy.is_some(),
            })),
            ..Self::new(id, self.workspace, self.kind.clone(), name, at)
        }
    }

    /// A turn begins like this. Of what was before the first one stays, whatever comes later.
    pub fn runs(&mut self, it: Ran) {
        self.forked.iter_mut().for_each(|it| it.fresh = false);
        let how = |it: &Ran| (it.host.id, it.pick.clone(), it.folder.clone(), it.lies, it.rights, it.account.clone());
        let same = |last: &Ran| how(last) == how(&it);
        if self.ran.last().is_some_and(same) {
            return;
        }
        if self.ran.len() >= RAN {
            self.ran.remove(1);
        }
        self.ran.push(it);
    }

    /// The program that is at it says which model answers.
    pub fn runs_with(&mut self, model: &str, now: Ms) {
        let Some(last) = self.ran.last_mut() else { return };
        match &last.model {
            None => last.model = Some(model.into()),
            Some(said) if said != model => {
                let next = Ran { at: now, model: Some(model.into()), ..last.clone() };
                if self.ran.len() >= RAN {
                    self.ran.remove(1);
                }
                self.ran.push(next);
            }
            Some(_) => {}
        }
    }

    /// Where it stands in a list, the newest on top: the same in every window and on the phone.
    pub fn stands_at(&self) -> (Ms, Ms, ThingId) {
        (self.moment.or(self.spoke).unwrap_or(self.made), self.made, self.id)
    }

    /// A new one, in which nothing has happened yet.
    pub fn new(id: ThingId, workspace: WorkspaceId, kind: Kind, name: String, made: Ms) -> Self {
        Self {
            id,
            rev: 0,
            workspace,
            kind,
            name,
            asked: None,
            line: String::new(),
            mark: Mark::Idle,
            limit: None,
            task: 0,
            settled: false,
            settled_at: None,
            made,
            touched: made,
            from: None,
            on: None,
            inside: false,
            call: None,
            without: false,
            role: String::new(),
            steps: 0,
            cloud: false,
            follows: None,
            behind: false,
            extra: false,
            wanted: false,
            shut: false,
            person: false,
            with: None,
            group: None,
            rights: None,
            forbidden: None,
            asks_may: false,
            pinned: false,
            waits: false,
            lacks: None,
            part: None,
            batch: None,
            did: None,
            again: None,
            caller: None,
            routine: None,
            times: Times::default(),
            fill: None,
            answers: None,
            account: None,
            at_it: None,
            ran: vec![],
            spoke: None,
            moment: None,
            background: None,
            commands: vec![],
            allowed: false,
            works: None,
            branch: None,
            copy: None,
            goal: None,
            lasting: vec![],
            nick: None,
            face: None,
            tidy: None,
            tidied: false,
            by_itself: false,
            panels: None,
            heads: None,
            board: None,
            unnamed: false,
            stays: false,
            renews: false,
            browser: Browser::Nova,
            differs: vec![],
            before: vec![],
            only: None,
            waiting: Waiting::default(),
            relay: Relay::default(),
            elsewhere: None,
            plan_off: None,
            forked: None,
        }
    }

    /// What was said first gives it its name.
    pub fn called_after(&mut self, said: &str, files: &[String]) {
        let said = crate::own_words(said);
        let Some(name) = first_name(said, files) else { return };
        let asked = clip(&plain_line(said), 240);
        self.asked = (asked.trim_end_matches(['.', '!', '?']).to_lowercase() != name.to_lowercase())
            .then_some(asked)
            .filter(|it| !it.is_empty());
        self.name = name;
    }

    /// A command that it began still runs and will end.
    pub fn waits(&self) -> bool {
        !self.commands.is_empty() || self.background.as_ref().is_some_and(|it| !it.serves)
    }

    /// Out of the list, or of a helper within a program: one goes on without it.
    pub fn settle(&mut self, settled: bool) {
        *(if self.inside { &mut self.without } else { &mut self.settled }) = settled;
    }

    /// Where a settled one stands among the others: when it was put away. Of one from before that is known: when something last
    /// happened in it.
    pub fn put_away(&self) -> Ms {
        self.settled_at.filter(|_| self.settled).unwrap_or(self.touched)
    }

    /// The press that puts it away or brings it back. The guess of a window and its engine both do exactly this, with the time
    /// that the press has: their clocks differ, and so do the moments when they hear of it. One that is settled stays where it is.
    pub fn pressed(&mut self, settled: bool, at: Ms) {
        let was = self.settled;
        if !self.inside {
            self.settled = settled;
        }
        // Whoever presses knows of it.
        self.tidied = false;
        self.by_itself &= self.settled;
        // Only what has failed can be decided. Who still works may fail later, and nobody knows of that yet.
        self.without = settled && self.halted();
        if !self.settled {
            self.settled_at = None;
        } else if !was {
            self.settled_at = Some(at);
        }
    }

    /// Somebody has read what came last, or wants to read it once more. Who works or asks keeps its mark.
    pub fn read(&mut self, read: bool) {
        match (read, &self.mark) {
            (true, Mark::Fresh) => self.mark = Mark::Seen,
            (false, Mark::Idle | Mark::Seen) => self.mark = Mark::Fresh,
            _ => {}
        }
    }

    /// The time that such a press has, for who hears of it `now`.
    pub fn pressed_at(at: Option<Ms>, now: Ms) -> Ms {
        at.filter(|at| *at <= now.saturating_add(AHEAD)).unwrap_or(now)
    }

    /// The time goes with the change, whoever makes it. What still happens in one that is settled does not move it.
    pub fn was_settled(&mut self, before: Option<&Self>, now: Ms) {
        self.settled_at = match before {
            _ if !self.settled => None,
            Some(it) if it.settled => it.settled_at.or_else(|| (self.touched != it.touched).then_some(it.touched)),
            Some(_) => self.settled_at.or(Some(now)),
            None => self.settled_at,
        };
        self.tidied &= self.settled;
        self.by_itself &= self.settled;
        // What it does now can fail anew, and one that is back is not left out any more.
        self.without &= !self.busy() && (self.inside || self.settled);
    }

    /// It was over before its end, also while what it changed in its copy still waits for the person.
    fn halted(&self) -> bool {
        self.mark == Mark::Stopped || matches!(self.mark, Mark::Idle | Mark::Seen) && self.line == STOPPED
    }

    /// It did not get to its end, and nobody has decided yet what now.
    pub fn undecided(&self) -> bool {
        // Of one that was put away before 0.0.10 nobody knows how it stood then.
        let decided =
            if self.inside { self.without } else { self.settled && (self.without || self.settled_at.is_none()) };
        !decided && self.relay.to.is_none() && matches!(self.fares(Ms::MIN), Fares::Stopped { .. })
    }

    /// How one that helps stands in every list, count and sign: what is decided is no failure any more.
    pub fn stands(&self, now: Ms) -> Fares {
        match self.fares(now) {
            Fares::Stopped { .. } if self.from.is_some() && !self.undecided() => Fares::Aside,
            it => it,
        }
    }

    /// The one place that says how the work of a helper went. Whether its computer is there only the window knows.
    pub fn fares(&self, now: Ms) -> Fares {
        match self.mark {
            Mark::Asks => Fares::Needs,
            Mark::Working { .. } if self.waits => Fares::Waits,
            Mark::Working { .. } if self.quiet_from().is_some_and(|from| now >= from) => Fares::Quiet,
            Mark::Working { .. } => Fares::Works,
            Mark::Idle | Mark::Fresh | Mark::Seen if self.waits() && self.line != STOPPED && !self.settled => {
                Fares::Waits
            }
            _ if self.copy.as_ref().is_some_and(|it| it.waits()) => Fares::Needs,
            Mark::Stopped => Fares::Stopped { failed: self.limit.is_none() },
            Mark::Idle | Mark::Seen if self.line == STOPPED => Fares::Stopped { failed: false },
            Mark::Idle | Mark::Fresh | Mark::Seen => Fares::Done,
        }
    }

    /// It works no more, and nothing that it left is still waited for.
    pub fn over(&self) -> bool {
        !self.busy() && self.fares(Ms::MIN) != Fares::Waits
    }

    /// When its last work ended. Its engine has written that down for each of them, also when nobody was there to see it.
    /// Nothing: it is not over, it never worked, or nobody wrote it down.
    pub fn ended(&self) -> Option<Ms> {
        self.times.last.last().filter(|_| self.over())?.until
    }

    /// How long it was at work, all its stretches together and also the one that goes on. What it waited for the person is not
    /// in it. Nothing: it never began, or nobody wrote it down.
    pub fn worked(&self, now: Ms) -> Option<Ms> {
        let over: Ms = self.times.hours.iter().map(|it| it.1).sum();
        let goes = self.times.last.last().filter(|it| it.until.is_none() && !it.waits).map(|it| (now - it.from).max(0));
        (goes.is_some() || over > 0 || !self.times.last.is_empty()).then(|| over + goes.unwrap_or_default())
    }

    /// From then on it is quiet, unless something comes of it. Nothing: a step of it runs, or it does not work.
    pub fn quiet_from(&self) -> Option<Ms> {
        if self.mark != (Mark::Working { work: Work::Think }) || self.waits || self.waits() {
            return None;
        }
        // An older engine tells only the other two.
        let heard = self.did.or(Some(if self.inside { self.touched } else { self.times.heard }));
        heard.filter(|at| *at > 0).map(|at| at + SILENT)
    }

    /// Something came of it.
    pub fn does(&mut self, now: Ms) {
        if self.did.is_none_or(|did| (now - did).abs() >= DID) {
            self.did = Some(now);
        }
    }

    pub fn is_thread(&self) -> bool {
        matches!(self.kind, Kind::Thread { .. })
    }

    /// Something went wrong, and that is no limit, also when it stood at one before.
    pub fn fails(&mut self, line: String) {
        (self.mark, self.line, self.limit) = (Mark::Stopped, line, None);
    }

    /// Its next message waits until its plan is open again. It goes by itself then, which can take days, and nothing runs.
    pub fn waits_for_plan(&self) -> bool {
        self.waits && self.limit.is_some() && matches!(self.mark, Mark::Working { .. })
    }

    /// New work begins here. The first number is any of four digits: a guest does not learn from it how much was done before
    /// they came, and it goes along with each change of the row.
    pub fn next_task(&mut self) {
        let next = || 1_000 + (ThingId::new().0.as_u128() % 9_000) as u32;
        self.task = self.task.checked_add(1).filter(|it| *it > 1).unwrap_or_else(next);
    }

    /// The press on Stop, or on "End now", for the work that this row shows.
    pub fn halt(&self, now: bool) -> crate::Act {
        match (self.id, self.task) {
            (thing, 0) if now => crate::Act::End { thing },
            (thing, 0) => crate::Act::Stop { thing },
            (thing, task) => crate::Act::Halt { thing, task, now, with: vec![] },
        }
    }

    /// It works, or cannot go on without the person.
    pub fn busy(&self) -> bool {
        matches!(self.mark, Mark::Working { .. } | Mark::Asks)
    }
}

/// A copy of a project for one helper, so that others can work in the same files at the same time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Copied {
    /// Where the helper works, by the whole path.
    pub folder: String,
    pub is: Copying,
    /// Files that are not as they were when it began, and all that lies there, in bytes.
    pub changed: u32,
    pub size: u64,
    /// These two are of when the helper came to rest at this time (`Thing::touched`).
    pub counted: Ms,
    /// The project has a `.env`. Git leaves that out, so the copy has none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_env: bool,
    /// Others had changed the same, and its helper was asked to settle that. Then it goes on for whoever wanted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<Who>,
    /// Why its changes are not in the project. Only the person can go on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<String>,
    /// What lies only there and cannot go along: git leaves it out, or it is a repository of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    /// When what it changed went into the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<Ms>,
}

/// How a copy is to be. The engine writes this down first and then does it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Copying {
    /// It is made right before its helper begins.
    #[default]
    ToCome,
    There,
    /// Its changes are on their way into the project, for whom.
    Goes(Who),
    /// They are there, and the copy is gone. The next message makes a new one.
    Taken,
    /// They are on their way out of the project again, into a copy as it was.
    Returns,
    Thrown,
}

impl Copied {
    /// It lies on the disk.
    pub fn there(&self) -> bool {
        matches!(self.is, Copying::There | Copying::Goes(_) | Copying::Returns)
    }

    /// It takes one of the few places that there are for copies.
    pub fn counts(&self) -> bool {
        !matches!(self.is, Copying::Taken | Copying::Thrown)
    }

    /// Something in it waits to be taken over or thrown away.
    pub fn waits(&self) -> bool {
        self.is == Copying::There && (self.changed > 0 || self.stuck.is_some() || !self.left.is_empty())
    }

    /// Its changes are on their way.
    pub fn moves(&self) -> bool {
        matches!(self.is, Copying::Goes(_) | Copying::Returns)
    }

    /// All of it is in the project, and one can still take it back.
    pub fn undoes(&self) -> bool {
        self.is == Copying::Taken && self.changed > 0 && self.taken.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Background {
    pub count: usize,
    /// Some programs only give the count. At most the first 32 descriptions travel with the row.
    pub names: Vec<String>,
    /// All of it are servers, which never end by themselves: the agent waits for nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub serves: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Thread {
        pick: Option<Pick>,
    },
    Page {
        url: String,
        profile: Profile,
    },
    Terminal {
        shell: Option<String>,
    },
    Room,
    /// Made by a later version. The list shows its name, and that this version cannot open it.
    #[serde(untagged)]
    Unknown(Value),
}

/// Whose sign-ins a page has. A page never changes profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Mine,
    /// Nova had some of its own before.
    #[serde(alias = "nova")]
    Agents,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    #[default]
    Idle,
    Working {
        work: Work,
    },
    /// Only the person can go on.
    Asks,
    /// Done, and not opened since.
    Fresh,
    Seen,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Read,
    Write,
    Run,
    /// Helpers that the agent started are at work.
    Help,
    /// Also what an older version makes of a kind that it does not know.
    #[default]
    #[serde(other)]
    Think,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub id: HostId,
    pub name: String,
    /// `windows`, `macos` or `linux`.
    pub system: String,
    /// One with a lid and a battery: it is drawn as one.
    #[serde(default)]
    pub laptop: bool,
    /// What it is, as far as its maker says that. An older one says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::computer::known")]
    pub made: Option<crate::computer::Kind>,
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Ms = 100 * SILENT;

    fn helper(mark: Mark) -> Thing {
        Thing {
            mark,
            did: Some(NOW - 1),
            ..Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 0)
        }
    }

    #[test]
    fn a_helper_stands_in_one_of_six_ways() {
        let works = |work| helper(Mark::Working { work });
        let fares = |it: Thing| it.fares(NOW);
        let long = Some(NOW - SILENT);
        assert_eq!(fares(Thing { waits: true, ..works(Work::Think) }), Fares::Waits);
        assert_eq!(fares(works(Work::Think)), Fares::Works);
        assert_eq!(fares(Thing { did: long, ..works(Work::Think) }), Fares::Quiet);
        assert_eq!(fares(Thing { did: long, ..works(Work::Run) }), Fares::Works, "a command of it runs");
        assert_eq!(fares(Thing { did: long, ..works(Work::Help) }), Fares::Works, "it waits for its own helpers");
        let build = Background { count: 1, names: vec![], serves: false };
        assert_eq!(
            fares(Thing { did: long, background: Some(build), ..works(Work::Think) }),
            Fares::Works,
            "one runs behind"
        );
        assert_eq!(fares(helper(Mark::Asks)), Fares::Needs);
        assert_eq!((fares(helper(Mark::Fresh)), fares(helper(Mark::Seen))), (Fares::Done, Fares::Done));
        assert_eq!(fares(helper(Mark::Stopped)), Fares::Stopped { failed: true });
        assert_eq!(
            fares(Thing { limit: Some(AtLimit::default()), ..helper(Mark::Stopped) }),
            Fares::Stopped { failed: false }
        );
        assert_eq!(
            fares(Thing { line: STOPPED.into(), ..helper(Mark::Seen) }),
            Fares::Stopped { failed: false },
            "the person did that"
        );
        let copy = Copied { is: Copying::There, changed: 3, ..Copied::default() };
        assert_eq!(
            fares(Thing { copy: Some(copy.into()), ..helper(Mark::Fresh) }),
            Fares::Needs,
            "what it changed waits"
        );
    }

    /// An older engine tells no `did`, and one within a program has only when its row changed.
    #[test]
    fn what_an_older_engine_says_is_enough_to_be_quiet() {
        let it = Thing { did: None, ..helper(Mark::Working { work: Work::Think }) };
        assert_eq!(it.fares(NOW), Fares::Works, "nobody knows, so nobody guesses");
        let times = Times { heard: NOW - SILENT, ..Times::default() };
        assert_eq!(Thing { times, ..it.clone() }.fares(NOW), Fares::Quiet);
        assert_eq!(Thing { inside: true, touched: NOW - SILENT, ..it }.fares(NOW), Fares::Quiet);
    }
}
