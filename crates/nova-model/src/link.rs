use crate::rooms::Room;
use crate::terminal::{Does, TerminalDown, TerminalUp};
use crate::{
    ActId, Another, Batch, Decision, Do, Draft, DraftId, Errand, ErrandId, Host, HostId, HowNew, Item, ItemId, Job,
    Lent, Memory, MemoryId, Ms, No, Outcome, PageAnswer, PageAsk, Pick, PieceId, PlanId, Rev, Routine, RoutineId, Rule,
    RuleId, Running, Sent, Server, ServerId, SiteMay, StartId, Thing, ThingId, Use, Weight, WindowAsk, Workspace,
    WorkspaceId, Yours,
    changes::{AskChanges, GotChanges},
    health::{Device, Health, Held, Load, Logged, Pace, Part, Spending, Takes, Used},
    plans::Plan,
    servers::{AskServer, DirectTool, Visit},
    tools::{DoHere, SetHere, Shape},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// The local notice when there is no reply. The host can send its own reason for closing instead.
pub const AWAY: &str = "Nova isn't responding. Your messages will be sent when it's back.";
/// Said only by the link in this program: the line broke, and nobody knows yet whether the computer there is away.
pub const COMING: &str = "Connecting";
/// The line broke after something that is said only once. See `Get::is_once`.
pub const BROKE: &str = "Lost the connection. It may not have been sent.";
/// It answers, and this computer may not use it, or no longer.
pub const NO_ENTRY: &str = "The other computer refused the connection. Ask for a new code.";
/// It answers, and speaks another `PROTOCOL`. Every version says it with these words, so that a window knows what it is.
pub const STRANGE: &str = "This window and Nova's engine are not the same version. The engine changes when nothing runs in it. If \
                           it does not, close Nova everywhere and open it again.";
/// For whoever comes to a room with a key that opens nothing any more, or never did.
pub const CLOSED: &str = "This room is not open to you. Ask its owner for a new invitation.";

/// So many of what was made a window gets at once. It asks for the next ones as soon as they are here:
/// the menus say how much there is of each.
pub const LIBRARY: usize = 200;

/// What a window sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Up {
    /// First, always.
    Hello {
        protocol: u32,
        /// Shown to the person where windows are listed.
        window: String,
    },
    /// Every row that changed after `since` (or all of them), then each change as it happens.
    Watch {
        since: Option<Since>,
    },
    /// The newest `last` items of a thread and those that changed after `since` (or only the newest), then each change
    /// as it happens. An item whose words still stream always comes.
    Open {
        thing: ThingId,
        since: Option<Since>,
        last: u32,
    },
    Close {
        thing: ThingId,
    },
    Do(Do),
    /// `id` is the window's own count; the answer carries it.
    Get {
        id: u64,
        get: Get,
    },
    Terminal {
        thing: ThingId,
        up: TerminalUp,
    },
    /// The pages that are alive in this window now, so that an agent's calls for them come here. Each time all of them.
    Pages(Vec<ThingId>),
    /// The pages, files and terminals here that may not go away by themselves now: the person sees them, or wrote in them
    /// and did not send it, or a file, a sound or a call is on its way there. Each time all of them.
    Keeps(Vec<ThingId>),
    /// The pages here that the person has while an agent waits. Each time all of them.
    Yours(Vec<Yours>),
    /// The windows of other programs that are lent here now. Each time all of them.
    Lent(Vec<Lent>),
    /// The one answer to `Down::Page`, `Down::Window` and `Down::Here`.
    Paged {
        id: Uuid,
        answer: PageAnswer,
    },
    /// Whether somebody looks in this window at how busy this computer is. Until it says yes, and after it says no, it
    /// hears nothing of it.
    Busy(bool),
    /// Whether the person wants to be offered what to say next in this window. Agents are asked for it only while one does.
    Offers(bool),
    /// Whether what a running command prints comes to this window by itself. A phone says no: over its line goes only what
    /// it asks for with `Get::Prints`. What came out of a command that is over always comes.
    Prints(bool),
    /// Somebody writes to an agent in a tab that has no thread yet: its program starts now, so that the first message finds
    /// it ready. Said again while they write. Nothing: nobody does any more.
    Soon(Option<Soon>),
    /// What the person had in hand here since this was said last.
    Uses(Uses),
    /// The pages of `Pages` that sleep here, and nothing would be lost if they closed. Each time all of them.
    Rests(Vec<ThingId>),
    /// How far this computer is on its way to the newest Nova, from the window that heard `ComesNewest`.
    Newest(HowNew),
}

/// So that nothing goes away by itself that somebody used a moment ago.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uses {
    /// What this window calls itself, for life.
    pub window: Uuid,
    /// How many milliseconds ago. Never at what time: its clock may be wrong.
    pub things: Vec<(ThingId, Ms)>,
    /// Where words or files of the person lie that are only in this window. Each time all of them.
    pub only_here: Vec<ThingId>,
}

/// What the tab becomes when its message goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Soon {
    pub thing: ThingId,
    pub workspace: WorkspaceId,
    pub pick: Pick,
}

/// Said instead of `Hello`, on a line of its own, by a window that belongs to another version than the engine may be. It
/// must be understood by every version from now on, whatever `PROTOCOL` says, or an old engine could never be changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MakeRoom {
    /// The program that this window would start as its engine. The one that runs leaves when it is another.
    #[serde(rename = "room")]
    pub program: String,
    /// The person knows what is cut off by it.
    pub now: bool,
    /// Check for idle shells here before leaving. Older engines ignore this and keep waiting.
    #[serde(default)]
    pub idle: bool,
    /// The person stops Nova here and no other version follows, so it goes at once, whatever program runs.
    #[serde(default)]
    pub stops: bool,
}

/// The answers to `MakeRoom`, each time something is different.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stays {
    /// It is that very program.
    Same,
    /// It leaves when these are done.
    Until { threads: u32, terminals: u32 },
    /// It has gone when this arrives.
    Leaves,
}

/// Up to where a window has everything. A `rev` alone does not say in whose past it lies: a folder can be copied, or an
/// old copy put back. So it goes with the start of the host that it was heard from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Since {
    pub start: StartId,
    pub rev: Rev,
    /// How much a window has of the answer that came after `rev`, when the line broke in the middle of it. An older host
    /// passes over this and gives the whole answer again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half: Option<Half>,
    /// Of a thread, from a window that bears a hole in it. An older host passes over this and leaves nothing out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<Tail>,
}

/// The last place that a window has. When far more than `last` came behind it, only so many of the newest are said, and what
/// lies between is asked for with `Get::Older` when somebody goes there. What changed up to `n` comes in any case, so that
/// nothing old is taken for new.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tail {
    pub n: u64,
    pub last: u32,
}

/// The items of an answer up to place `n`, as they were at `rev`. Or, where `n` is 0, the rows that changed up to `rev`.
/// It counts only for the start that it was heard from: a row that is still to come can stand before `rev` in an older copy
/// of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Half {
    pub rev: Rev,
    pub n: u64,
}

impl Half {
    /// Nothing when there is nothing in it.
    pub fn of_items(items: &[Item]) -> Option<Self> {
        Some(Self { rev: items.iter().map(|it| it.rev).max()?, n: items.last()?.n })
    }

    /// They come in the order in which they changed, and the next part can begin with one of the same moment.
    pub fn of_rows(rows: &[Row]) -> Option<Self> {
        Some(Self { rev: rows.iter().map(Row::rev).max()?.saturating_sub(1), n: 0 })
    }
}

impl Since {
    /// Where a window that was at `before` is after it heard everything up to `rev`.
    pub fn heard(start: StartId, before: Option<Self>, rev: Rev, anew: bool) -> Self {
        let before = before.filter(|_| !anew);
        let was = before.map_or(0, |it| it.rev);
        Self {
            start,
            rev: was.max(rev),
            half: before.filter(|it| it.start == start && rev <= was).and_then(|it| it.half),
            tail: None,
        }
    }

    /// The same for a part of an answer. Only the last part has a `rev` of its own; the others go by what is in them.
    pub fn heard_part(start: StartId, before: Option<Self>, rev: Rev, anew: bool, part: Option<Half>) -> Self {
        let mut now = Self::heard(start, before, rev, anew);
        if let Some(part) = part.filter(|_| rev <= before.filter(|_| !anew).map_or(0, |it| it.rev)) {
            now.half = Some(Half { rev: part.rev.max(now.half.map_or(0, |it| it.rev)), n: part.n });
        }
        now
    }
}

/// How the small window over other programs calls itself in `Up::Hello`. It has no pages, and what is set there is set nowhere else.
pub const SMALL: &str = "over";
/// So does the page of Nova on a phone.
pub const TAB: &str = "tab";
/// So do the commands that are typed in a terminal, and are no window.
pub const COMMANDS: [&str; 2] = ["nova status", "nova door"];

/// What a host sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Down {
    Welcome {
        protocol: u32,
        host: Host,
        start: StartId,
        /// The one main agent of this host: a thread like others, but in no list, and it always stays.
        nova: ThingId,
    },
    /// What its clock says now, to who watches the list, so that all windows put what happened on several computers into one
    /// order. An older window passes over this, and an older engine does not say it.
    Clock(Ms),
    /// The person wants the newest Nova on this computer, and said so at another one of theirs. The window that is open here
    /// gets it and changes over, and says how far it is with `Up::Newest`. An older window passes over this.
    ComesNewest,
    /// Something took the place of another one on this computer, or came back: `AskCarry::Swaps` says which. Only to the
    /// windows of this computer. An older one passes over this.
    Swaps,
    /// `rev` covers everything up to it: ask from there after a break. An answer in several parts has it only in the last;
    /// the others repeat the one that was asked from. `anew`: this is the beginning of all that there
    /// is, and rows that the window had before are void.
    Rows {
        rev: Rev,
        rows: Vec<Row>,
        anew: bool,
    },
    /// Oldest first. `older` is only there in the answer to `Open`, which can come in several of these: it says that
    /// there are more before the `last` newest that were asked for. Open questions and words that stream come too, also when
    /// they stand further up. `rev` covers everything in this thread up to it. `anew`: items that the window
    /// had of this thread before are void. To who asked with a `Tail` there can be a hole before the newest.
    ///
    /// A change of an old item comes also to a window that never loaded the items around it. So a window remembers from
    /// which place on it has everything, and does not take its lowest `n` for that.
    Items {
        thing: ThingId,
        rev: Rev,
        items: Vec<Item>,
        older: Option<bool>,
        anew: bool,
    },
    /// The answer to `Open` when the thread is there but cannot be read, and why. Everything else goes on.
    NotOpen {
        thing: ThingId,
        no: No,
    },
    /// More words for an open item. `at` is how many bytes of UTF-8 it had, not letters and not what a web page counts.
    /// When that is not so, open the thread again.
    Grow {
        thing: ThingId,
        item: ItemId,
        at: u64,
        text: String,
    },
    Done {
        id: ActId,
        outcome: Outcome,
    },
    Got {
        id: u64,
        got: Result<Got, No>,
    },
    Terminal {
        thing: ThingId,
        down: TerminalDown,
    },
    /// How the command of `Get::Runs` goes, to the window that asked. `said`: its last lines, once it asks something or is
    /// over.
    Does {
        thing: ThingId,
        id: Uuid,
        is: Does,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        said: Vec<String>,
    },
    /// An agent wants something of a page that this window has.
    Page(PageAsk),
    /// The same for a window that is lent here.
    Window(WindowAsk),
    Another(Another),
    /// Nova does something in this window for the person.
    Here(DoHere),
    SetHere(SetHere),
    /// An agent opened an address that it has already: this page is loaded anew, and shown if it is to be seen.
    Again {
        page: ThingId,
    },
    /// Another computer of the person wants the passwords that are saved here. Only to the windows of this computer.
    Passwords(crate::passwords::PasswordsAsk),
    /// The person wants to see this window, which is lent here. Only that: nobody works in it. Answered with `Up::Paged`.
    ShowLent {
        id: Uuid,
        lent: crate::LentId,
    },
    /// Nobody waits for this any more: end it. No answer is needed.
    PageCut {
        id: Uuid,
    },
    /// The answer to `PageAnswer::signed`: this thread may use the person's sign-in there, or not.
    PageMay {
        by: ThingId,
        site: String,
        may: SiteMay,
        /// On every other site as well. An older window reads what is said of this one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        everywhere: bool,
    },
    /// The threads that have the person's sign-in at a site without their answer, all of them each time: only while agents
    /// may do all. What the person says of one of them counts more. Only to the owner.
    Freely(Vec<(ThingId, String)>),
    /// The owner's other devices that have a window here, all of them each time. Only to the owner.
    Devices(Vec<Device>),
    /// What is used of the plans, for each agent whose program said it, all of them each time. Only to the owner.
    Plans(Vec<Used>),
    /// What agents on this computer may do. Only to the owner.
    Rights(Rights),
    /// The door for other programs on this computer, all of it each time. Only to the owner.
    Door(crate::door::Door),
    /// What goes on for sessions of this host without their turns, all of it each time. Only to the owner.
    Jobs(Vec<Job>),
    /// Of what came in all that waits for a word of the person, all of it each time. What is a question on a card of its
    /// own is not in it. Only to the owner.
    Waits(Vec<crate::brain::Talk>),
    /// Where the person is signed in with Nova's own browser on this computer, all of it each time. Only to the owner.
    Signed(crate::Signed),
    /// The program of an agent changed, or is about to. Only to the owner.
    Renewal(Renewal),
    /// How busy this computer is: at most once in two seconds, and only to a window of the owner that said `Up::Busy`.
    Busy(Load),
    /// The host ends this connection, and why.
    Bye {
        words: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(clippy::large_enum_variant, reason = "most rows are sessions, so a box would only be one more step to each")]
pub enum Row {
    Workspace(Workspace),
    Thing(Thing),
    Decision(Decision),
    Memory(Memory),
    Rule(Rule),
    Room(Room),
    Routine(Routine),
    Errand(Errand),
    Server(Server),
    Plan(Plan),
    Draft(Draft),
    Batch(Batch),
    Gone(Gone),
    /// Made by a later version. It is shown as one line that says so, and kept as it is.
    #[serde(untagged)]
    Unknown(Value),
}

/// What a row can hold. So one asks for a row by what is wanted of it.
pub trait InRow: Sized {
    /// Every row that is written down begins with it.
    const NAME: &'static str;
    fn seen(row: &Row) -> Option<&Self>;
    fn out(row: Row) -> Option<Self>;
}

macro_rules! in_row {
    ($($kind:ident $name:literal)*) => {
        $(impl InRow for $kind {
            const NAME: &'static str = $name;
            fn seen(row: &Row) -> Option<&Self> {
                if let Row::$kind(it) = row { Some(it) } else { None }
            }
            fn out(row: Row) -> Option<Self> {
                if let Row::$kind(it) = row { Some(it) } else { None }
            }
        })*

        impl Row {
            /// The id and the revision of what is there and not from a later version.
            fn known(&self) -> Option<(Uuid, Rev)> {
                match self {
                    $(Self::$kind(it) => Some((it.id.0, it.rev)),)*
                    Self::Gone(_) | Self::Unknown(_) => None,
                }
            }
        }
    };
}

in_row! {
    Workspace "workspace" Thing "thing" Decision "decision" Memory "memory" Rule "rule" Room "room" Routine "routine"
    Errand "errand" Server "server" Plan "plan" Draft "draft" Batch "batch"
}

impl Row {
    /// Nothing only when a later version made it and it has none.
    pub fn id(&self) -> Option<Uuid> {
        Some(match self {
            Self::Gone(
                Gone::Thing(ThingId(id))
                | Gone::Memory(MemoryId(id))
                | Gone::Rule(RuleId(id))
                | Gone::Routine(RoutineId(id))
                | Gone::Errand(ErrandId(id))
                | Gone::Plan(PlanId(id))
                | Gone::Server(ServerId(id))
                | Gone::Draft(DraftId(id)),
            ) => *id,
            Self::Unknown(odd) => odd.as_object()?.values().next()?.get("id")?.as_str()?.parse().ok()?,
            known => known.known()?.0,
        })
    }

    /// 0 when it does not carry one.
    pub fn rev(&self) -> Rev {
        let odd = |odd: &Value| odd.as_object()?.values().next()?.get("rev")?.as_u64();
        if let Self::Unknown(it) = self { odd(it) } else { self.known().map(|it| it.1) }.unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gone {
    Thing(ThingId),
    Memory(MemoryId),
    Rule(RuleId),
    Routine(RoutineId),
    Errand(ErrandId),
    Server(ServerId),
    Plan(PlanId),
    Draft(DraftId),
}

impl Get {
    /// The person did it now, and not hours later. After a break the link does not ask it again: it answers with `BROKE`.
    pub fn is_once(&self) -> bool {
        matches!(self, Self::Inbox(crate::brain::AskBrain::Letter(crate::wrote::DoLetter::Send { .. })))
    }
}

/// Something to know. It changes nothing, except `Use`, which has an id of its own so that it counts once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Get {
    /// Items before place `before`, newest first, at most `count`.
    Older {
        thing: ThingId,
        before: u64,
        count: u32,
        /// Of steps that are over only the last lines of what they said: `Call::cut` says where that is so. For who only wants
        /// to know what was done. An engine from before sends all of it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        light: bool,
    },
    /// Every thread that holds these words, best first.
    Find {
        text: String,
        count: u32,
    },
    Agents,
    /// Asks this part for real, now. One question for each, so that none waits for another.
    Check(Part),
    /// The person wants the newer program of this agent now, or as soon as nothing works with the one it has. How that goes
    /// comes as `Down::Renewal`. Only for the owner.
    Renew(String),
    /// An agent uses one of Nova's own tools.
    Use(Use),
    Changes(AskChanges),
    Server(AskServer),
    /// The words of what was put into a room.
    Shared {
        thing: ThingId,
        id: ItemId,
    },
    /// The files of the folder that the agent of this thread works in, for the box: of its project, as long as there is no
    /// thread or it is nowhere else.
    Names {
        workspace: WorkspaceId,
        thing: ThingId,
    },
    /// What the program of this agent does in this project for a word behind `/`. Some say so only in a talk, and for that
    /// one is opened only when somebody has typed the sign and what is known is old.
    Slashes {
        workspace: WorkspaceId,
        agent: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        typed: bool,
    },
    /// The skills this computer found for the project.
    Skills(WorkspaceId),
    /// What other programs on this computer wrote down. Only a press asks for it, and only in a window of this computer.
    Sessions,
    /// Whether there are any, and none of them was ever imported. No log is opened for it.
    SessionsThere,
    /// Which of them the person can take away, and which were. Git is asked for it, so it comes by itself.
    SkillWays(WorkspaceId),
    /// Those that lie only where one agent keeps its own, looked for now. What is named here comes to all agents first.
    /// Only for the owner.
    OwnSkills(Vec<String>),
    /// What is used of the plans, asked now and not after a turn. Only for the owner.
    Plans,
    /// How fast each model was here lately. Only for the owner.
    Paces,
    /// What runs on this computer and is no job of a session, looked for now. Only for the owner.
    Running,
    /// How much each job of a session holds now. Only for the owner.
    Holds,
    /// What the turns since then used. Only for the owner.
    Spent {
        since: Ms,
    },
    /// The same from the logs of the agents' own programs. It reads on for a moment, and says how far it is. Only for the owner.
    Logged {
        since: Ms,
    },
    /// Which programs take this computer now, or with `disk` which of Nova's folders. Looked at for this question alone.
    /// Only for the owner.
    Takes {
        #[serde(default)]
        disk: bool,
    },
    /// What this engine holds in memory, by owner. It goes through all of it. Only for the owner.
    Held,
    /// What agents made for the person. Only for the owner.
    Library,
    /// Of that what holds these words, the newest first. Only for the owner.
    Made(String),
    /// As many as come after this one, which was made then: by now it may be gone, or made again. Only for the owner.
    LibraryAfter(Ms, PieceId),
    /// How often sessions were given what is remembered, in the last four weeks. Only for the owner.
    Given,
    /// When something came into what is remembered. Only for the owner.
    Moments(crate::AskMoments),
    /// The words of something that an agent only showed in its talk, or their beginning: for its small picture. The answer is
    /// `Got::Shared`. Only for the owner.
    Showed {
        thing: ThingId,
        id: ItemId,
    },
    /// What changed there after this, the first change first, also what is gone: for another computer of the person, whose
    /// agents find it too. Nothing that came from elsewhere. Only for the owner.
    MadeSince(Ms),
    /// What another computer of the person has, as `MadeSince` gave it. None: only how far this one knows it. Only for the
    /// owner.
    Shelve {
        on: HostId,
        name: String,
        pieces: Vec<Piece>,
    },
    SkillLinks {
        workspace: WorkspaceId,
        link: String,
    },
    /// A piece of a file that goes with a message to come: the agent works here, and the person sits elsewhere. The next one
    /// goes when this one is answered, so that nothing else waits behind a large file.
    Bring {
        id: Uuid,
        name: String,
        /// How much of it was sent before this.
        at: u64,
        /// Base64.
        piece: String,
        last: bool,
    },
    /// The folders in this one, for a person who sits at another computer and chooses where to work. Empty: their home.
    /// Only for the owner.
    Folders(String),
    /// A piece of a file of this computer, for a person who sits at another one and reads it there. `name` is as somebody in
    /// `thing` wrote it: beside the file that this is, or where the session works. Behind its end the piece is empty, and
    /// says how the file is now. Only for the owner.
    File {
        thing: ThingId,
        name: String,
        at: u64,
    },
    /// The picture that an agent had before it in this step, as small as it stands under the line of the step: all of it at
    /// once and never more than 60 KB, or a no when it cannot be made so. The answer is a `File`. Whole it is one like any
    /// other. Only for the owner.
    Seen {
        thing: ThingId,
        item: ItemId,
    },
    /// The picture that an answer in `thing` names, for its place in a window or on a phone of the person: with no more than
    /// so many `dots`, wide and high, all of it at once and never more than 512 KB. `name` and where it may lie are as in
    /// `File`, and the answer is one. One without a piece is a picture that cannot be made small there: whoever asks takes it
    /// as a `File`. What is no picture by its first bytes is a no that is `Failed`. Only for the owner.
    Picture {
        thing: ThingId,
        name: String,
        dots: [u32; 2],
    },
    /// The person lets this computer use the one they sit at: with this link and these digits it pairs, as if they had been
    /// typed here. Only for the owner.
    Join {
        link: String,
        digits: String,
    },
    /// Whether this computer has any internet, looked at now, in ten seconds at most. Only for the owner.
    Online,
    /// The last lines that this running command has printed, as soon as they are others than `had`, but not at once: the
    /// window asks again with what it was given. 0: it has none yet. Only for the owner.
    Prints {
        thing: ThingId,
        item: ItemId,
        had: u32,
    },
    /// What agents said to each other in the work that began in this session, in it and in all below it: those before place
    /// `before`, the newest first, at most 200. Only for the owner.
    Hops {
        thing: ThingId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
    },
    /// Everything that came in. Only for the owner.
    Inbox(crate::brain::AskBrain),
    /// Nova's own command for this terminal, one line. The host types it once the shell stands at its prompt and says as
    /// `Down::Does` how it goes, also when no window looks. Asked again with the same `id` it runs once. Only a window of this
    /// computer's person may.
    Runs {
        thing: ThingId,
        id: Uuid,
        command: String,
    },
    /// Saved passwords of another computer of the person, and the answer to who asks for those of this one. Only for a
    /// window of this computer.
    Passwords(crate::passwords::AskPasswords),
    /// Where the work of this helper can go on, this computer first. The others are asked for it, and that takes a moment.
    /// Only for the owner.
    Places(ThingId),
    /// The other computers at which this session could go on, and what would stay behind. It is answered with `Places`.
    Elsewhere(ThingId),
    /// Brings in front, on the computer that has it, what a step of this session is about. Nobody works in it for that, and
    /// nothing of it comes over the line. The answer is `Got::Shown`. Only for the owner.
    Show {
        thing: ThingId,
        what: InFront,
    },
    /// What another computer of the person has and this one lacks. Only for a window of this computer.
    Carry(crate::carry::AskCarry),
    /// What this window knows of where the person is signed in. Each of them says it, and of two that say something else of one
    /// site the one counts of which it is so since later. Only for a window of this computer.
    Signed(Vec<crate::SignedSite>),
    /// Of a later version. It is refused, and says that this host needs an update.
    #[serde(untagged)]
    Unknown(Value),
}

/// What a step was about, and what only its own computer can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InFront {
    Page(ThingId),
    /// A window of another program that is lent to the session.
    Lent(crate::LentId),
}

fn is_none(it: &u32) -> bool {
    *it == 0
}

/// A computer at which the work of a helper could go on, or a whole session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub host: HostId,
    /// As the person sees it.
    pub name: String,
    /// Why not there, in a few words that stand beside the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Of a whole session that goes there: what of its folder stays here, and how much more there is of that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
    #[serde(default, skip_serializing_if = "is_none")]
    pub more: u32,
    /// Keys that go there, for a commit has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub along: Vec<String>,
    /// It has a plan that is not done, and that stays here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
}

impl Place {
    pub fn new(host: HostId, name: impl Into<String>, why: Option<String>) -> Self {
        Self { host, name: name.into(), why, stays: vec![], more: 0, along: vec![], plan: false }
    }
}

/// One message from an agent to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hop {
    /// Its place in the order of time. What comes later has a larger one.
    pub n: u64,
    /// The message. Its answer has the same id.
    pub id: ItemId,
    #[serde(default)]
    pub answer: bool,
    pub from: ThingId,
    pub to: ThingId,
    pub at: Ms,
    /// Its first line, at most `LINE` letters.
    #[serde(default)]
    pub line: String,
    /// How far it came. An answer is there, so it is taken.
    pub sent: Sent,
    /// Its answer is still to come. It waits since `at`.
    #[serde(default)]
    pub waits: bool,
    /// Where `from` said it, in its own talk. None: that is not known, or `from` is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilePiece {
    /// The whole path of the one that was asked for.
    pub path: String,
    /// When it was written last, and how large it is. Pieces that differ in one of these are not of the same file.
    pub written: Ms,
    pub size: u64,
    pub at: u64,
    /// Base64.
    pub piece: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    /// The whole path of the one that was asked for.
    pub at: String,
    /// The one it is in.
    pub up: Option<String>,
    /// By name. Hidden ones are left out, and there are never more than 2,000.
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Got {
    /// `Runs` or `Renew` was taken.
    Runs,
    Folders(Folders),
    Places(Vec<Place>),
    /// It is in front now, on this computer. Nothing: on that of the engine.
    Shown(Option<String>),
    File(FilePiece),
    Joined,
    Online(bool),
    Older {
        items: Vec<Item>,
        older: bool,
    },
    Find(Vec<Found>),
    Agents(Vec<AgentInfo>),
    Checked(Health),
    /// What `Use` gives, for the model to read, and pictures as PNG in base64.
    Used {
        text: String,
        pictures: Vec<String>,
    },
    ToolResult(crate::tools::ToolResult),
    DirectTools(Vec<DirectTool>),
    Changes(GotChanges),
    /// In the order they stood in.
    Added(Vec<ServerId>),
    Plugins(Vec<crate::servers::Plugin>),
    Carry(crate::carry::GotCarry),
    Signed,
    Passwords(crate::passwords::GotPasswords),
    ServerUses(crate::ServerUses),
    Visit(Visit),
    Shared(String),
    /// Never more than 20,000.
    Names(crate::files::Files),
    Slashes(Vec<Slash>),
    Skills(Vec<crate::Skill>),
    Sessions(crate::Sessions),
    SessionsThere(bool),
    SkillWays(crate::SkillWays),
    OwnSkills(crate::OwnSkills),
    SkillLinks(Vec<crate::SkillLink>),
    Plans(Vec<Used>),
    Paces(Vec<Pace>),
    Running(Vec<Running>),
    Holds(Vec<Weight>),
    Spent(Vec<Spending>),
    Logged(Logged),
    Takes(Vec<Takes>),
    Held(Held),
    /// The newest first.
    Library(Vec<Piece>),
    Given(crate::Given),
    Moments(Vec<crate::Moment>),
    /// The last change of that computer that this one knows.
    Shelved(Ms),
    /// Where the file lies on that computer, once all of it is there.
    Brought(Option<String>),
    Prints {
        text: String,
        had: u32,
        /// It does not run any more.
        over: bool,
    },
    Inbox(crate::brain::GotBrain),
    Hops {
        hops: Vec<Hop>,
        /// There are some before these.
        older: bool,
    },
}

/// One thing that came out of a talk for the person to look at. Made again it is the same one, with a version more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    #[serde(default)]
    pub id: PieceId,
    pub at: Ms,
    /// Where it was made, and what that is called.
    pub thing: ThingId,
    pub item: ItemId,
    pub from: String,
    pub is: Made,
    #[serde(default)]
    pub name: String,
    /// What is in it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<WorkspaceId>,
    /// What the person had said there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<ItemId>,
    /// What its talk had read from outside by then. It stays when the talk is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<String>,
    /// Nova made it, or somebody who works for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    /// An agent gave it better words, and they stay when it is made again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub better: bool,
    /// As it was before, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<Version>,
    /// Another computer of the person has it, with its name. Nothing: this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<(HostId, String)>,
    /// Only for `MadeSince`: when something about it changed last, and that nothing lies there any more.
    #[serde(default, skip_serializing_if = "never")]
    pub changed: Ms,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

fn never(at: &Ms) -> bool {
    *at == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub at: Ms,
    pub thing: ThingId,
    pub item: ItemId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// A file on that computer, by its address.
    File(String),
    /// It stands in the talk itself, with this name.
    Shown { shape: Shape, title: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub thing: ThingId,
    pub item: Option<ItemId>,
    /// The words around the match.
    pub around: String,
}

/// What the agents on a computer may do. The person says it once for all of them, and each program is told in its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rights {
    /// They ask nobody.
    #[default]
    All,
    /// They work by themselves, and the check of each one's own maker says what is asked about. Who has none asks.
    Auto,
    /// They change nothing.
    Reads,
    /// Before they run a command. Also what an older version makes of a word that it does not know: never more.
    #[serde(other)]
    Asks,
}

impl Rights {
    /// What one may that was started with it, in the middle of a line.
    pub fn says(self) -> &'static str {
        match self {
            Self::All => "runs without asking",
            Self::Auto => "decides when to ask",
            Self::Asks => "asks before commands",
            Self::Reads => "read only",
        }
    }

    fn less(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Auto => 1,
            Self::Asks => 2,
            Self::Reads => 3,
        }
    }
}

/// The greater, the less they may. Not by their places above: what an older version falls back to has to stand last there.
impl Ord for Rights {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.less().cmp(&other.less())
    }
}

impl PartialOrd for Rights {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[test]
fn a_computer_that_was_made_stricter_counts_for_a_session_with_its_own_choice() {
    use Rights::{All, Asks, Auto, Reads};
    assert!(All < Auto && Auto < Asks && Asks < Reads);
    let own = |rights, over, computer| JustHere { rights, over }.counts(computer);
    assert_eq!(own(All, Asks, Asks), All);
    assert_eq!(own(All, Asks, Reads), Reads);
    assert_eq!(own(Reads, All, Asks), Reads);
    assert_eq!(own(All, Auto, Asks), Asks);
    assert_eq!(own(Auto, Asks, All), Auto);
}

/// What the person chose for one session alone, or for one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JustHere {
    pub rights: Rights,
    /// What counted without it when they chose it: on its computer, or for its agent.
    pub over: Rights,
}

impl JustHere {
    /// A computer that was made stricter since then is meant for all its sessions. Made as it was, the choice counts again.
    pub fn counts(self, computer: Rights) -> Rights {
        if computer > self.over { self.rights.max(computer) } else { self.rights }
    }
}

/// What the person chose for one agent, where it differs from the others on its computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMay {
    /// `AgentInfo::name`: all its accounts.
    pub agent: String,
    pub may: JustHere,
}

/// What counts for this agent on a computer where the others may do that.
pub fn agent_may(all: &[AgentMay], agent: &str, computer: Rights) -> Rights {
    let agent = crate::of_account(agent).0;
    all.iter().find(|it| it.agent == agent).map_or(computer, |it| it.may.counts(computer))
}

/// An agent on the host's computer, as far as its own program says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentInfo {
    /// What `Pick::agent` holds.
    pub name: String,
    /// For the person.
    pub label: String,
    pub version: Option<String>,
    pub signed_in: Option<bool>,
    pub models: Vec<ModelInfo>,
    /// Whose list that is.
    #[serde(default, skip_serializing_if = "Listed::is_unknown")]
    pub listed: Listed,
    pub can: Can,
    /// The version that can be had in the place of this one. Empty: there is none, or nobody knows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub newer: String,
    /// Nova brings that one now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renewing: bool,
    /// The file that Nova starts, where several programs of this name lie on this computer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    /// The other ones of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    /// Its program has a way to say whether somebody is signed in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub says_who: bool,
    /// The program has offered usable models without confirming a sign-in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub works_without_sign_in: bool,
    /// The program answered, but it could not offer any of its models. A sign-in alone cannot fix that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub catalog_failed: bool,
    /// The program's own command to sign in. Empty: nobody knows one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sign_in: String,
    /// All else here is of the one that is in use. Nothing: it can have only one sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<crate::Accounts>,
    /// Who goes on by itself each time its plan is used up, as the person chose it. Nothing: nobody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Pick>,
    /// Since when it has the version that it has, where Nova saw it change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renewed: Option<Ms>,
    /// Why it cannot be brought up to date without the person. Empty: nothing is in the way.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stuck: String,
    /// What they run in a terminal to do it. Empty: it is tried again by itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub renew: String,
    /// Those that their maker retires on a day, also where they are no longer among `models`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retires: Vec<Retires>,
    /// Its program lies here, and Nova does not start it before the person adds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// The folder that its program keeps for the first sign-in. Empty: nobody knows it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kept: String,
    /// The person took it out of Nova there, and its program may still be there. So it has no version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub out: bool,
}

/// Why the newer version is not there yet while something works with the one before. The engine says it in `stuck`.
pub fn waits_for_idle(version: &str) -> String {
    format!("Version {version} installs when no session is using this one.")
}

/// Of whom the models are that an agent names, for the sign-in that is in use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Listed {
    /// An older engine did not say it, or they were heard where nobody works, or from another sign-in or version.
    #[default]
    Unknown,
    /// The program gave them without a talk.
    Program,
    /// A talk in this project named them. In another one it can name others.
    In(WorkspaceId),
}

impl Listed {
    pub fn is_unknown(&self) -> bool {
        *self == Self::Unknown
    }
}

/// What is known of the updates of one agent, as in its `AgentInfo`. An older window does not know this and asks later.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Renewal {
    pub agent: String,
    /// A talk opened after a refusal. Ask again, since that need not mean anybody signed in.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub check_sign_in: bool,
    pub version: String,
    /// Empty: as before.
    pub models: Vec<ModelInfo>,
    pub newer: String,
    pub renewing: bool,
    pub renewed: Option<Ms>,
    pub stuck: String,
    pub renew: String,
}

/// A model that its maker takes away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retires {
    /// Its id.
    pub model: String,
    pub label: String,
    pub at: Ms,
    /// The id of the one that its maker names for it. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub then: String,
}

/// Something that an agent's own program does when it stands in a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slash {
    /// As its program wants it written: `/compact`, or `$notes` for Codex.
    pub writes: String,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub efforts: Vec<String>,
    /// The effort its program takes when nobody chooses one, where it says that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usual: Option<String>,
    /// What its maker calls it, where `id` is only a short name for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<String>,
}

/// The word for "without a choice". It is always one, also where its program lists no such line.
pub const DEFAULT: &str = "default";

impl ModelInfo {
    /// The one with this id. Where the first is what the program takes by itself (`Can::own_first`), that is the default when
    /// it has no line of its own.
    pub fn listed<'a>(all: &'a [Self], own_first: bool, id: &str) -> Option<&'a Self> {
        let first = || all.first().filter(|_| own_first && id == DEFAULT);
        all.iter().find(|it| it.id == id).or_else(first)
    }

    /// The same pick with the id that its model has in the list of its agent. A default that nobody lists is no model at all:
    /// its program takes what it takes.
    pub fn as_listed(all: &[Self], own_first: bool, pick: crate::Pick) -> crate::Pick {
        let there = pick.model.as_ref().and_then(|id| Self::listed(all, own_first, id)).map(|it| it.id.clone());
        crate::Pick { model: there.or_else(|| pick.model.filter(|id| id != DEFAULT)), ..pick }
    }

    /// Which of these is meant. An agent writes a name otherwise, or with the effort at its end: "Gemini 4 Neon",
    /// "gemini-4-neon-high". An effort that this one does not have is the nearest it has. Nothing: there is none like it.
    pub fn meant(all: &[Self], pick: crate::Pick) -> Option<crate::Pick> {
        let bare =
            |name: &str| name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let Some(model) = &pick.model else { return Some(pick) };
        let (said, with) = (bare(model), bare(pick.effort.as_deref().unwrap_or_default()));
        let is = |it: &&Self, said: &str| !said.is_empty() && [&it.id, &it.label].iter().any(|name| bare(name) == said);
        let whole = all.iter().find(|it| it.id == *model);
        let whole = whole.or_else(|| all.iter().find(|it| is(it, &said) || is(it, &format!("{said}{with}"))));
        let (it, effort) = whole.map(|it| (it, pick.effort.clone())).or_else(|| {
            let ends = |it: &Self| {
                let mut all = it.efforts.iter().map(String::as_str).chain(EFFORTS.iter().rev().copied());
                all.find(|effort| said.strip_suffix(&bare(effort)).is_some_and(|said| is(&it, said))).map(str::to_owned)
            };
            all.iter().find_map(|it| Some((it, Some(ends(it)?))))
        })?;
        let effort = effort.map(|effort| it.nearest(effort));
        Some(crate::Pick { model: Some(it.id.clone()), effort, ..pick })
    }

    /// A choice can carry over to another model only if that model offers a matching effort. While nobody knows the list, it does.
    pub fn inherited_effort(all: &[Self], parent: &crate::Pick, next: &crate::Pick) -> Option<String> {
        let effort = parent.effort.clone()?;
        if parent.model == next.model || all.is_empty() {
            return Some(effort);
        }
        let named = |id: &String| all.iter().find(|it| &it.id == id);
        let id = next.model.as_ref()?;
        let it = named(id).or_else(|| all.iter().find(|it| it.is.as_ref() == Some(id)))?;
        let from = parent.model.as_ref().and_then(named).and_then(|m| m.is.as_ref()).or(parent.model.as_ref());
        if from == Some(it.is.as_ref().unwrap_or(&it.id)) {
            return Some(effort);
        }
        let near = it.nearest(effort);
        it.efforts.contains(&near).then_some(near)
    }

    fn nearest(&self, effort: String) -> String {
        let step = |name: &str| EFFORTS.iter().position(|it| *it == name);
        let Some(at) = step(&effort).filter(|_| !self.efforts.contains(&effort)) else { return effort };
        let near = self.efforts.iter().filter_map(|it| Some((step(it)?.abs_diff(at), it))).min();
        near.map_or(effort, |(_, it)| it.clone())
    }
}

/// From the least to the most, as the programs call them. "xhigh" ends in "high", so whoever looks at an end begins with the last.
pub const EFFORTS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];

/// What an agent's program can do. What it cannot is said, never pretended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Can {
    pub steer: bool,
    /// What went into its turn can be taken back until it has read it.
    #[serde(default)]
    pub take_back: bool,
    /// It cannot, and is told right behind them to leave them out.
    #[serde(default)]
    pub leaves_out: bool,
    /// It takes words into its turn, and nobody has seen yet when it reads them.
    #[serde(default)]
    pub unseen: bool,
    pub resume: bool,
    pub ask: bool,
    pub plan: bool,
    pub pictures: bool,
    /// It makes its memory shorter when it is asked to.
    #[serde(default)]
    pub shorten: bool,
    /// It can be told to ask before it acts, and to do nothing but read.
    #[serde(default)]
    pub holds_asks: bool,
    #[serde(default)]
    pub holds_reads: bool,
    /// Its maker has a check of its own for what it does by itself. Without one it asks first under `Rights::Auto`.
    #[serde(default)]
    pub holds_auto: bool,
    /// It works with nobody there: it asks before it goes beyond its folder.
    #[serde(default)]
    pub alone: bool,
    /// It works in a room with others too: nothing goes in that the person wrote for themselves.
    #[serde(default)]
    pub rooms: bool,
    /// It answers a small question with nothing to act with, beside every talk.
    #[serde(default)]
    pub thinks: bool,
    /// It says after a turn what one could say next.
    #[serde(default)]
    pub offers: bool,
    /// One helper of its own is ended by itself, and the turn goes on.
    #[serde(default)]
    pub ends_helper: bool,
    /// The person can say something to one helper of its own while that works, and its session does not have to pass it on.
    #[serde(default)]
    pub tells_helper: bool,
    /// It says which words behind `/` it knows.
    #[serde(default)]
    pub slashes: bool,
    /// It says what it would call a talk.
    #[serde(default)]
    pub names: bool,
    /// Several of the person can be signed in to it, each apart.
    #[serde(default)]
    pub accounts: bool,
    /// It has a command that signs out.
    #[serde(default)]
    pub signs_out: bool,
    /// It lets a call of a tool take minutes.
    #[serde(default)]
    pub patient: bool,
    /// The first model of its list is the one that it takes by itself.
    #[serde(default)]
    pub own_first: bool,
}
