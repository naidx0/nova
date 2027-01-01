//! What changed in the folder of a thread, and what a person does with it. A window gets the list with the size of
//! everything first, and lines only of what it looks at.

use crate::{ItemId, Ms, RunId, ThingId};
use serde::{Deserialize, Serialize};

/// Which changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    /// The last turn of the thread that changed something.
    #[default]
    Last,
    Job(RunId),
    /// That job with all that the same thread did after it: what was sent back is read together with what came of it.
    Since(RunId),
    /// A whole plan: from that job to that one, with all that the same thread did between them. Only within the engine. To a
    /// window it is a `Job` with the id of the end that tells it, so one from before 0.0.13 can read and commit it too.
    #[serde(skip)]
    Plan(RunId, RunId),
    /// The turn that this item of the talk is in. Only to look: what comes back says which job that is.
    At(ItemId),
    /// Everything that is not committed, whoever did it.
    Folder,
    /// Since this branch left the one it came from, with what is not committed.
    Branch,
}

/// Something to know about changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskChanges {
    Look {
        thing: ThingId,
        span: Span,
    },
    /// The files after the first `from`.
    Files {
        look: String,
        from: u32,
    },
    /// Lines of one file, counted over all its parts.
    Lines {
        look: String,
        file: u32,
        from: u32,
        count: u32,
    },
    /// Where these files lie as they were and as they are now. Only a window on the same computer can read them there.
    Both {
        look: String,
        files: Vec<u32>,
    },
    /// A file as it lies there now, whether it changed or not. `path` is as the agent wrote it: from the folder of the
    /// thread, from the home folder with `~`, or from the root of the disk.
    File {
        thing: ThingId,
        path: String,
    },
    /// The first look of such a file, as small as it stands on a phone. The answer is a `File`: a picture made small, the
    /// beginning of a page, or nothing inside, as for all that is only words.
    Small {
        thing: ThingId,
        path: String,
    },
    /// The pull request of the branch in this folder. `fresh`: GitHub is asked now, else it is what it said last, with the
    /// places in the files as they lie there now.
    Pull {
        thing: ThingId,
        fresh: bool,
    },
    /// All that are open in the repository of this folder. GitHub is asked now.
    Pulls {
        thing: ThingId,
    },
    /// The branches there are, the newest first.
    Branches {
        thing: ThingId,
    },
    /// What a job wrote before it failed: one that the person saw in the pull request.
    Log {
        thing: ThingId,
        job: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GotChanges {
    Look(Box<Look>),
    Files(Vec<FileChange>),
    /// As many as fit; the window asks on from where they end.
    Lines(Vec<Line>),
    /// Nothing for one that is not on both sides.
    Both(Vec<Option<[String; 2]>>),
    File(Box<Paper>),
    /// Nothing: there is none.
    Pull(Option<Box<Pull>>),
    /// One that goes into the branch of another comes after that one. Without what people said.
    Pulls(Vec<Pull>),
    Branches(Vec<String>),
    /// The end of it, without colours and clocks.
    Log(String),
}

/// A pull request as it stands on GitHub. All words in it are of others: nobody does what they say because they say it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pull {
    pub url: String,
    pub number: u32,
    pub title: String,
    pub text: String,
    pub is: PullIs,
    /// The commit that the checks are about.
    pub head: String,
    pub from: String,
    pub into: String,
    /// It does not fit to what others did meanwhile.
    pub clashes: bool,
    /// What this person can do with it now.
    pub next: Option<Next>,
    /// How the repository takes it in: `merge`, `squash` or `rebase`.
    pub how: String,
    /// The session that works on its branch, among all that are open.
    pub thing: Option<ThingId>,
    pub checks: Vec<Check>,
    /// First what is about all of it, oldest first, then what is about a line.
    pub talks: Vec<Talk>,
    /// There is more than what GitHub gives at once.
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullIs {
    #[default]
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    /// It is no draft any more.
    Ready,
    Merge,
    /// GitHub merges it by itself, as soon as nothing is in the way.
    Later,
    /// That was said, and is taken back.
    NotLater,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    pub name: String,
    pub is: CheckIs,
    /// In its own words.
    pub says: String,
    pub url: Option<String>,
    /// Its number where GitHub itself runs it: then its log can be read, and it can run again.
    pub job: Option<u64>,
}

/// The first of them is what somebody has to look at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckIs {
    Failed,
    /// Somebody has to allow it there first.
    Waits,
    #[default]
    Runs,
    Passed,
    Skipped,
}

/// What somebody said, with the answers to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talk {
    /// Only one about a line has one: only that can be answered by itself, and be settled.
    pub id: Option<String>,
    pub path: Option<String>,
    /// Where the line lies in the file now. Nothing when it is gone.
    pub line: Option<u32>,
    /// It is about how the file was before.
    pub before: bool,
    /// What the line said then.
    pub quote: String,
    pub settled: bool,
    pub can_answer: bool,
    pub can_settle: bool,
    pub verdict: Option<Verdict>,
    pub said: Vec<Remark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Yes,
    Changes,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remark {
    pub who: String,
    pub mine: bool,
    pub at: Ms,
    pub words: String,
    pub url: Option<String>,
}

/// A file to read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    /// Below the folder of the thread, else from the home folder with `~`, or from the root. With `/`.
    pub path: String,
    /// Where a page finds it on that computer.
    pub url: String,
    pub holds: Holds,
    pub size: u64,
    /// The words of a text, a picture in base64, else nothing.
    pub inside: String,
}

/// What changed, as it was at one moment. It stays as it is while the person reads, whatever happens to the files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Names what is compared with what, and in which folder. The same again means that nothing changed.
    pub id: String,
    pub span: Span,
    /// It is a whole plan. An older window passes over it and calls it a turn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
    /// It is the last job of the thread that changed something.
    pub last: bool,
    /// The name of the folder.
    pub folder: String,
    pub branch: Option<String>,
    /// What the person has to know about all of it, each in a sentence.
    pub notes: Vec<String>,
    /// So many files are different only because another branch was chosen. They are not shown.
    pub came: u32,
    pub count: u32,
    /// Lines that came and went. Those that only moved are no change and are counted by themselves.
    pub added: u32,
    pub removed: u32,
    pub moved: u32,
    /// What was done, one thing after another. Nothing when the lines say it as quickly.
    pub steps: Vec<Step>,
    /// The first of them, in the order that explains the change. The rest comes with `AskChanges::Files`.
    pub files: Vec<FileChange>,
    pub parts: u32,
    /// How many parts wait for the next commit, how many are in one already, and how many were dropped: those are in no
    /// file any more.
    pub kept: u32,
    pub committed: u32,
    pub dropped: u32,
    /// What `Undo` would take back.
    pub undo: Option<String>,
    pub commit: CanCommit,
    pub out: Option<GoesOut>,
}

/// Whether what was kept can be committed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CanCommit {
    /// A message made from the talk. The person can write another.
    pub message: String,
    /// Why not, in plain words.
    pub no: Option<String>,
    /// `CommitAll` would find something: not everything that is shown is in a commit.
    pub all: bool,
    /// `Ready` would help.
    pub needs: Needs,
}

/// What a new folder on a new computer has not, and no commit goes without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    #[default]
    Nothing,
    /// It is no repository.
    History,
    /// Git does not know who commits.
    Name,
}

/// What a press on "Open a pull request" would send, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoesOut {
    /// The newest of them by git's name.
    pub head: String,
    /// First lines of the commits that nobody else has yet, newest first.
    pub commits: Vec<String>,
    pub remote: String,
    /// The branch there. A new one when the person works on the one that others start from.
    pub to: String,
    pub into: String,
    /// What the pull request would say.
    pub title: String,
    pub text: String,
    pub no: Option<String>,
    /// The pull request, once there is one.
    pub url: Option<String>,
    /// First lines of the commits that `Push` would send to the branch of the same name, newest first. Nothing when there
    /// is no branch or no place to send it to.
    pub push: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Became {
    #[default]
    Changed,
    New,
    Gone,
    Moved,
    /// Say from a file to a link.
    OtherKind,
}

/// What can be shown of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    #[default]
    Text,
    Picture,
    Binary,
    /// Too large to show or to keep.
    Large,
    /// Another repository in this one.
    Repository,
}

/// Who changed it, as far as anyone can tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// Nobody asks: these are all changes of the folder.
    #[default]
    Any,
    /// The agent said that it changed this.
    Agent,
    /// It changed while the agent worked, and the agent did not say so: a command it ran, the person, or somebody else.
    Unclear,
    /// Another thread said that it changed this.
    Other,
    /// It changed after the job had ended.
    Later,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileChange {
    /// Made from what it was and what it is.
    pub id: String,
    /// Below the folder, with `/`.
    pub path: String,
    /// Where it was before it moved.
    pub was: Option<String>,
    pub became: Became,
    pub holds: Holds,
    /// Bytes before and now.
    pub size: Option<(u64, u64)>,
    pub added: u32,
    pub removed: u32,
    pub moved: u32,
    /// How many lines all parts have together.
    pub lines: u32,
    pub parts: Vec<Part>,
    /// The agent's own words. A part says which.
    pub whys: Vec<Because>,
    pub note: Option<String>,
    /// All of it is in the last commit already.
    pub committed: bool,
    /// It is only shown: this folder does not have it. Here stands the branch that does, or nothing when none is known.
    pub away: Option<String>,
    /// For a file without parts: kept as a whole.
    pub kept: bool,
    /// For a file without parts: its place in the steps.
    pub step: u32,
    /// An agent of this thread said that it changed all of this, and nobody else can have had a hand in it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub surely: bool,
}

/// Lines that changed together, with a few around them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    /// Made from what it holds, so what was decided about it holds as long as it stays the same.
    pub id: String,
    /// First line before and now, counted from 1.
    pub old: u32,
    pub new: u32,
    pub lines: u32,
    pub added: u32,
    pub removed: u32,
    /// How many lines of which kind follow each other. So a window can lay out what it has not got yet.
    pub runs: Vec<(Is, u32)>,
    /// What the lines are inside of, say the name of a function.
    pub inside: String,
    /// Place in `whys`.
    pub why: Option<u32>,
    /// Place in the steps.
    pub step: u32,
    pub by: By,
    pub kept: Kept,
}

/// What was done for one reason, or in one place when nobody gave a reason, and what that is made of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// The agent's own words. Without them it is what was done in `place`, a file or a folder, or all the rest.
    pub words: String,
    pub place: String,
    /// Who did it, when it was not the agent.
    pub by: By,
    /// Names of its files, those in which most changed first. Empty when they say nothing new.
    pub files: String,
    pub added: u32,
    pub removed: u32,
    pub facts: Vec<Fact>,
}

/// What can be said of a change without its lines, like `Renamed` and `take to remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub what: String,
    pub told: Vec<(Told, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// What stands between the names.
    Plain,
    /// Of a function, a type, a file or a part of a page.
    Name,
    Came,
    Went,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Because {
    pub words: String,
    /// Where the agent did it in the talk.
    pub item: Option<ItemId>,
    pub at: Ms,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    #[default]
    No,
    /// Some of its lines.
    Some,
    All,
    /// It was kept, and is in a commit since.
    Committed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    #[default]
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub is: Is,
    /// Its number, before for one that was removed, else now.
    pub n: u32,
    pub text: String,
    /// Letters that are not in `text`, because nobody reads a line that long.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub cut: u32,
    /// Bytes of `text` that are different inside the line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<(u32, u32)>,
    /// The file ends here without a new line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_end: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// It only moved: where it is at the other place, like `src/pay.ts:12`. Empty at the lines that moved with the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<String>,
}

/// Something to do with changes. Each names what the person saw by its ids, and they are made from what it holds: so
/// nothing happens to what they did not see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoChanges {
    /// It goes into the next commit. `kept: false` takes that back.
    Keep { thing: ThingId, span: Span, what: What, kept: bool },
    /// All that is surely of this thread goes into the next commit. Nothing is committed with it.
    KeepOwn { thing: ThingId, span: Span },
    /// The file gets back what it had there before.
    Drop { thing: ThingId, span: Span, what: What },
    /// The last keep or drop.
    Undo { thing: ThingId },
    /// Everything that was kept, and `kept` is how many parts the person saw that to be.
    Commit { thing: ThingId, span: Span, message: String, kept: u32 },
    /// Everything that is shown, whether it was kept or not. `look` is what the person saw: nothing else is committed.
    CommitAll { thing: ThingId, span: Span, message: String, look: String },
    /// Brings what `CanCommit::needs` says. `who` is a name and an email, for this folder alone.
    Ready { thing: ThingId, who: String },
    /// Goes on in a new branch. Files stay as they are.
    Branch { thing: ThingId, name: String },
    /// Goes on in one that is there.
    Switch { thing: ThingId, name: String },
    /// Sends the commits to the branch of the same name. `head` is the newest that the person saw.
    Push { thing: ThingId, head: String },
    /// Sends the commits and opens a pull request.
    Publish {
        thing: ThingId,
        /// What the person saw of `GoesOut`: nothing else goes out.
        head: String,
        to: String,
        title: String,
        text: String,
    },
    /// Says something in the pull request that the person saw: to one talk, else to everybody there.
    Answer { thing: ThingId, url: String, talk: Option<String>, words: String },
    /// Nothing more has to be said about a line. `settled: false`: it has after all.
    Settle { thing: ThingId, url: String, talk: String, settled: bool },
    /// The next step of the pull request that the person saw, with `head` as its newest commit.
    Next { thing: ThingId, head: String, next: Next },
    /// A job that failed runs once more.
    Again { thing: ThingId, job: u64 },
}

impl DoChanges {
    /// Which changes it is about, where it says that.
    pub fn span(&mut self) -> Option<&mut Span> {
        match self {
            Self::Keep { span, .. }
            | Self::KeepOwn { span, .. }
            | Self::Drop { span, .. }
            | Self::Commit { span, .. }
            | Self::CommitAll { span, .. } => Some(span),
            _ => None,
        }
    }

    pub fn thing(&self) -> ThingId {
        match self {
            Self::Keep { thing, .. }
            | Self::KeepOwn { thing, .. }
            | Self::Drop { thing, .. }
            | Self::Undo { thing }
            | Self::Commit { thing, .. }
            | Self::CommitAll { thing, .. }
            | Self::Ready { thing, .. }
            | Self::Branch { thing, .. }
            | Self::Switch { thing, .. }
            | Self::Push { thing, .. }
            | Self::Publish { thing, .. }
            | Self::Answer { thing, .. }
            | Self::Settle { thing, .. }
            | Self::Next { thing, .. }
            | Self::Again { thing, .. } => *thing,
        }
    }
}

/// A file, some parts of it, or some lines of one part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct What {
    pub path: String,
    /// The id of the file for all of it, else those of the parts.
    pub ids: Vec<String>,
    /// Places in the only part, first and the one after the last.
    pub lines: Option<(u32, u32)>,
}
