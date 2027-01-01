//! What two engines of the same person say to each other about helpers: a session here started one there. The one who works
//! says what came of it. The other one keeps a row and a copy of its talk, and never guesses.

use crate::{Act, Draft, Host, How, Item, ItemId, Ms, No, Outcome, Pick, Rev, Rights, Since, StartId, Thing, ThingId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// On a row: the session works on this other computer. What stands here of it is a copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct On {
    pub host: Host,
    /// The short name that the person gave to that computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nick: Option<String>,
    /// Since when nobody hears from that computer. Then the rest of the row is as it was last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<Ms>,
    /// The person took that computer away from here, so nothing more comes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
}

/// A repository by where it came from, without how one signs in there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// Host and path, as all ways to it have them.
    pub is: String,
    /// The whole address, where one can fetch from it.
    pub address: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit that lies there now. Nothing: it is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// The first word on a line about helpers that one of the person's computers has on another. An older Nova does not know it
/// and hangs up, and nothing of it is lost: whoever asked says that the other one is older.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Between {
    Helpers(Helps),
}

/// What it says of them. Each is one line's whole business.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Helps {
    /// What there is on that computer, and whether it has this repository.
    Look {
        #[serde(default)]
        repo: Option<Repo>,
        /// Also how it stands, which takes a moment to measure.
        #[serde(default)]
        stands: bool,
        /// Also whether a helper with this agent could begin there now, which takes a moment as well.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room_for: Option<String>,
        /// Also whether a whole session with this agent can come.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        takes: Option<String>,
        /// A step of a whole session that comes there. An older one passes over it, and then `There::came` is not set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arrives: Option<Arrives>,
    },
    /// The branch of a repository comes in pieces, each as `Piece`, so many bytes in all.
    Bring { repo: Repo, size: u64 },
    /// All that `host` has there, from `since` on. The line stays.
    Follow {
        host: Host,
        #[serde(default)]
        since: Option<Since>,
        /// Those that are known here and have begun there.
        things: Vec<ThingId>,
        /// The oldest order that still waits for its answer. What was done before it is asked for no more.
        #[serde(default)]
        open: Option<Uuid>,
        /// Messages that had come there, of which nothing came back yet. `true`: all counts that was done since. When one of
        /// the two goes back to an older copy, nothing else would say it.
        #[serde(default)]
        waits: Vec<(ItemId, bool)>,
        /// What whoever started each of them may do now. It counts before any order, whatever is known there.
        #[serde(default)]
        rights: Vec<(ThingId, Rights)>,
        /// These do a step of a plan that is at work here, and no words for them are on their way.
        #[serde(default)]
        steps: Vec<ThingId>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Looked {
    Is(Box<There>),
    /// The repository lies there now, with this branch.
    Brought(Option<String>),
    No(No),
}

/// How a whole session comes: all of it lies there where nobody sees it, then it is closed here, and then it is that computer's.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrives {
    Comes(Box<Comes>),
    /// The one here is closed for good. That one begins now, once, however often it hears this.
    Yours(ThingId),
    /// It stays here after all, so what lies there of it can go.
    Stays(ThingId),
}

/// The first words of a session that comes. Behind them come its parts in this order, each as `Piece`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Comes {
    /// What it is called there.
    pub thing: ThingId,
    pub from: Host,
    pub agent: String,
    pub parts: Vec<(Load, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Load {
    /// `Moved`, as JSON.
    Talk,
    /// See `Packed`.
    Folder,
    /// A picture that an agent saw, by the name of its file.
    Seen(String),
    /// A file that the person gave it, by its path below the folder for that.
    Given(String),
}

/// A whole session but for its files. All ids in it are those that it has there.
#[derive(Debug, Serialize, Deserialize)]
pub struct Moved {
    pub thing: Thing,
    pub items: Vec<Item>,
    pub drafts: Vec<Draft>,
    /// The person gave it its name.
    pub renamed: bool,
    /// What it might do here at most.
    pub rights: Rights,
    /// What from outside was in the talk.
    #[serde(default)]
    pub outside: Option<String>,
    /// The pages that its agent read, by the numbers in the talk.
    #[serde(default)]
    pub sources: Option<crate::sources::Kept>,
    /// What its project is called, also when that has no folder.
    pub space: String,
    /// The project it works in, and how its folder was packed. Nothing: it has none.
    #[serde(default)]
    pub project: Option<Project>,
    /// What did not go along and lies in no project.
    #[serde(default)]
    pub stays: Vec<String>,
    /// It has a plan that is not done, and that did not go along.
    #[serde(default)]
    pub plan: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    #[serde(default)]
    pub repo: Option<Repo>,
    pub packed: Packed,
    /// Where the folder lies here, so that what was said of it is found there.
    pub folder: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct There {
    pub host: Host,
    #[serde(default)]
    pub nick: Option<String>,
    /// How it stands, for an agent, on one line. Empty: nobody asked.
    #[serde(default)]
    pub says: String,
    /// The branch that lies there of the repository that was asked for. Nothing: it is not there. An empty one: no branch.
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    /// Nothing: nobody asked, or it is older than the question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<HasRoom>,
    /// The same of a whole session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes: Option<Takes>,
    /// The step of `Arrives` is done: all of it lies there, or it is that computer's own now, or it is thrown away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub came: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Takes {
    pub agent: HasAgent,
    /// So many bytes can still be put on its disk.
    pub free: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HasAgent {
    /// Also when nobody knows whether it is signed in there: then its first turn says so.
    Yes,
    SignedOut,
    #[serde(other)]
    NotThere,
}

/// Whether a helper could begin on a computer now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HasRoom {
    Yes,
    /// It would stand in line there, too.
    Busy,
    /// Its agent is not signed in there, or its plan is used up.
    #[serde(other)]
    NoAgent,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Piece {
    /// In base 64.
    pub part: String,
}

/// What lies in the one file that a folder goes in. With it the other computer makes the same folder again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packed {
    /// The branch it is on. Nothing: it is no repository, so none is made of it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit that has to lie there already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// Its names have 64 letters.
    #[serde(default, skip_serializing_if = "is_false")]
    pub long: bool,
    /// The project is only this folder of the repository.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub below: String,
    /// Folders in which nothing lies. Git does not know such.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub empty: Vec<String>,
    /// What did not go along, by name, what a person misses first in front.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
}

/// One thing to do there. Its id is noted where it is done, in the same write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub id: Uuid,
    pub is: ToDo,
}

fn is_false(it: &bool) -> bool {
    !it
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToDo {
    Start(Box<Start>),
    Say(Box<Says>),
    /// Something the person did with it here.
    Act(Box<Act>),
    /// It goes out before all others. `instead`: these waited when it was stopped, and are not done after it.
    Stop {
        thing: ThingId,
        #[serde(default)]
        instead: Vec<Uuid>,
        /// Also all that it started there. An older Nova stops it alone.
        #[serde(default, skip_serializing_if = "is_false")]
        all: bool,
        /// Only a turn: a guest pressed it, and what the session left running is of its owner.
        #[serde(default, skip_serializing_if = "is_false")]
        turn: bool,
        /// The work that stood here when it was pressed: `Thing::task`. When something else is at work there by then, that goes
        /// on. An older Nova says none and looks at none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<u32>,
        /// As in `Act::Halt`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<ItemId>,
    },
    /// What whoever started it may do now.
    Rights {
        thing: ThingId,
        rights: Rights,
    },
    /// What this version has no word for. Nobody does it.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub thing: ThingId,
    pub name: String,
    /// Whoever starts it, by id and by name.
    pub by: ThingId,
    pub by_name: String,
    /// Where it works. Nothing: in no project.
    #[serde(default)]
    pub repo: Option<Repo>,
    pub pick: Pick,
    /// The agent was named, and the model is not one of another agent.
    #[serde(default)]
    pub named: bool,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<crate::BatchId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    #[serde(default)]
    pub copy: bool,
    pub rights: Rights,
    pub depth: u32,
    /// Another program on that computer is behind it, so it is none of the person's here either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<crate::CallerId>,
}

/// Words of an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Says {
    pub thing: ThingId,
    pub item: ItemId,
    pub text: String,
    pub by: ThingId,
    pub by_name: String,
    pub how: How,
    /// In place of `text` for its agent, when that is told more than what stands there.
    #[serde(default)]
    pub tells: Option<String>,
    /// These words are in the name of the person.
    #[serde(default)]
    pub mine: bool,
    /// Nova wrote them all the same, as `tools::by_nova` has it. Nothing also from before 0.0.13.
    #[serde(default)]
    pub by_nova: Option<u32>,
    /// Somebody waits for what comes of it.
    #[serde(default)]
    pub waits: bool,
    /// Then all that it did since counts, and not this turn alone.
    #[serde(default)]
    pub sums: bool,
    #[serde(default)]
    pub hops: u32,
    /// What from outside was in the talk of whoever says it.
    #[serde(default)]
    pub outside: Option<String>,
}

/// From the one who wants to the one who works.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToWorker {
    Do(Order),
    /// These came, and are kept.
    Took(Vec<ItemId>),
}

/// The other way.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromWorker {
    Hello {
        host: Host,
        #[serde(default)]
        nick: Option<String>,
        start: StartId,
    },
    Done {
        id: Uuid,
        outcome: Outcome,
    },
    News(Box<FarNews>),
}

/// What is new since the last one. Several can belong together: only the last of them has `rev`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FarNews {
    pub items: Vec<Item>,
    pub things: Vec<Thing>,
    /// These were deleted there.
    pub gone: Vec<ThingId>,
    /// Of these, and of these messages, nothing is known there, as after it went back to an older copy.
    pub unknown: Vec<ThingId>,
    pub unheard: Vec<ItemId>,
    pub came: Vec<FarCame>,
    pub said: Vec<Says>,
    pub steps: Vec<FarStep>,
    /// What from outside is in these talks. It counts before the items that stand here.
    pub outside: Vec<(ThingId, String)>,
    /// All that these ever said comes anew. What is known of it is from a past that is not theirs any more.
    pub anew: Vec<ThingId>,
    pub nick: Option<String>,
    pub rev: Option<Rev>,
}

/// What came of a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FarCame {
    pub item: ItemId,
    pub thing: ThingId,
    pub text: String,
    /// It still waits for something there, so one more answer to this message comes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// Nothing is still to come to whoever asked for an older message of theirs. This answers those, too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    /// Its own id, when it is not the first answer to this message, and the turn that gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub later: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<crate::RunId>,
    /// The message that went on in its place, when its agent broke in the middle.
    #[serde(default)]
    pub now: Option<ItemId>,
    #[serde(default)]
    pub outside: Option<String>,
    /// Where on that computer its files are, when there are some to look for.
    #[serde(default)]
    pub lies: Option<Files>,
}

/// Its own copy, or the project of all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Files {
    pub folder: String,
    pub copy: bool,
}

/// Its agent says how the step of a plan went that it does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FarStep {
    pub item: ItemId,
    pub thing: ThingId,
    pub done: bool,
    pub came: String,
}

/// Before the names of what did not go along with a session.
pub const STAYED: &str = "Not moved";

/// The first of these names, and how many more there are. `more`: so many are not even in the list.
pub fn some_of(names: &[String], more: u32, most: usize) -> String {
    let names: Vec<_> = names.iter().map(|it| crate::plain_line(it)).collect();
    let left = names.len().saturating_sub(most) + more as usize;
    let shown = names[..names.len().min(most)].join(", ");
    match left {
        0 => names
            .split_last()
            .filter(|it| !it.1.is_empty())
            .map_or(shown, |(last, all)| format!("{} and {last}", all.join(", "))),
        _ => format!("{shown} and {left} more"),
    }
}
