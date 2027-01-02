use crate::{
    ActId, Answer, AskId, DecisionId, DoControl, DoDraft, ItemId, JobId, Kind, Memory, MemoryId, MomentId, Ms,
    SkillGoneId, ThingId, WorkspaceId, changes::DoChanges, plans::DoPlan, rooms::Chosen, rooms::DoRoom,
    routines::DoRoutine, servers::DoServer, waiting::DoWaiting,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Which agent, model and effort answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pick {
    /// `claude`, `codex`, or the name of an ACP agent.
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Act {
    /// The session that a press on Stop is for, and whether it is "End now": also as versions before 0.0.12 say it.
    pub fn halts(&self) -> Option<(ThingId, bool)> {
        match self {
            Act::Stop { thing } => Some((*thing, false)),
            Act::End { thing } => Some((*thing, true)),
            Act::Halt { thing, now, .. } => Some((*thing, *now)),
            _ => None,
        }
    }
}

/// For a Stop that comes when the step, the plan or the server that it meant was begun anew.
pub const BEGAN_SINCE: &str = "This has restarted since then, so it keeps running.";
/// For one that comes when the work that it meant is over. The second when something else is at work there by now.
pub const HAD_ENDED: &str = "It had already finished.";
pub const HAD_ENDED_GOES_ON: &str = "It had ended. What runs there now goes on.";

/// Something to do, once. The host keeps the id with the answer, so a repeat changes nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Do {
    pub id: ActId,
    pub act: Act,
}

/// So long after the press what ends or begins something still counts. A Stop names no turn: later it would end one that the
/// person never meant.
pub const STOP_WAITS: Ms = 30_000;

impl Do {
    /// Whether it must not go out any more. Its id says when it was pressed, by the clock of this computer.
    pub fn is_too_late(&self) -> bool {
        // Not `ActId::new()`: ids never go back, so after the clock was set back each Stop would seem to be old.
        self.is_too_late_at(uuid::Timestamp::now(uuid::NoContext))
    }

    fn is_too_late_at(&self, now: uuid::Timestamp) -> bool {
        (self.act.stops() || self.act.starts())
            && self.id.0.get_timestamp().is_some_and(|then| {
                let ((now, b), (then, a)) = (now.to_unix(), then.to_unix());
                (now as Ms - then as Ms) * 1_000 + (Ms::from(b) - Ms::from(a)) / 1_000_000 >= STOP_WAITS
            })
    }
}

impl Act {
    /// Ends what runs there when it arrives.
    pub fn stops(&self) -> bool {
        let others = matches!(
            self,
            Self::StopCall { .. }
                | Self::Job { on: false, .. }
                | Self::SendNow { .. }
                | Self::Plan(DoPlan::Stop { .. })
                | Self::Batch { does: crate::DoBatch::Stop, .. }
        );
        others || self.halts().is_some()
    }

    /// Somebody or something goes on there when it arrives.
    pub fn starts(&self) -> bool {
        matches!(
            self,
            Self::StartNow { .. }
                | Self::GoOn { .. }
                | Self::GoElsewhere { .. }
                | Self::Switch { .. }
                | Self::Job { on: true, .. }
        )
    }
}

/// Where another one begins in the place of one that waits. The window makes the id, as for `Make`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartAt {
    pub new: ThingId,
    pub on: crate::HostId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    MakeWorkspace {
        id: WorkspaceId,
        name: String,
        folder: Option<String>,
    },
    RenameWorkspace {
        id: WorkspaceId,
        name: String,
    },
    CloseWorkspace {
        id: WorkspaceId,
        closed: bool,
    },
    /// The window makes the id, so it can open the tab before the answer comes.
    Make {
        id: ThingId,
        workspace: WorkspaceId,
        kind: Kind,
        name: Option<String>,
    },
    Rename {
        id: ThingId,
        name: String,
    },
    Move {
        id: ThingId,
        workspace: WorkspaceId,
    },
    /// Into a group of the person's own, by its name. Nothing: into none.
    Group {
        id: ThingId,
        group: Option<String>,
    },
    /// On top of its group, or back among the others.
    Pin {
        id: ThingId,
        pinned: bool,
    },
    /// Who answers from the next message on, whoever writes it.
    Pick {
        id: ThingId,
        pick: Pick,
    },
    /// A page is somewhere else now. Its title is its name until somebody renames it.
    Went {
        id: ThingId,
        url: String,
        title: String,
    },
    Settle {
        id: ThingId,
        settled: bool,
        /// When it was pressed, by the one who pressed: see `Thing::pressed`. Without it that is when the engine hears of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Ms>,
    },
    /// For good, with everything in it.
    Delete {
        id: ThingId,
    },
    /// The person has it in front of them.
    Seen {
        id: ThingId,
    },
    /// It is to look new again, as before the person had seen it. Only older versions send it.
    Unseen {
        id: ThingId,
    },
    /// This page or terminal belongs to that session: it stands in its tab, goes with it and is in no list by itself.
    /// Itself: it stands alone. Nothing: it is with the one whose agent opened it, if there is one.
    With {
        id: ThingId,
        to: Option<ThingId>,
    },
    /// What this thread asks is put away until then, on every device. Nothing: it is back now.
    Later {
        thing: ThingId,
        until: Option<Ms>,
    },
    Say {
        thing: ThingId,
        item: ItemId,
        text: String,
        files: Vec<String>,
        pick: Option<Pick>,
        how: How,
        /// What of the words was taken from the list behind `@`. An older engine passes over it and has the words.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chosen: Vec<Chosen>,
        /// Which of the words the person typed by hand, from byte to byte. What was pasted, heard or put there is not in
        /// it, and an older window says nothing. Only in these words can they mean a session without `@`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        by_hand: Vec<(usize, usize)>,
    },
    /// Only while it waits.
    TakeBack {
        item: ItemId,
    },
    /// Send a message again that may not have started (`Unsure`) or did not (`NotSent`).
    SendAgain {
        item: ItemId,
    },
    /// A separate act so an older host refuses instead of ignoring the choice.
    SendAgainWith {
        item: ItemId,
        pick: Pick,
    },
    /// A message that waits for what runs goes into the running turn. When its agent cannot take it there, what runs is
    /// stopped first and then it is sent, before all others that wait.
    SendNow {
        item: ItemId,
    },
    /// What waits to be read: its words, its order, and that somebody changes it.
    Waiting {
        thing: ThingId,
        does: DoWaiting,
    },
    /// The one at work ends here, and this one goes on with the same task by itself. What waits is for this one, too.
    Switch {
        thing: ThingId,
        pick: Pick,
    },
    Stop {
        thing: ThingId,
    },
    /// Another helper of the same session goes on with the work of this one, which ends here. What is finished stays.
    GoOn {
        thing: ThingId,
        /// The window makes the id, as for `Make`.
        new: ThingId,
        /// The computer it goes on at. Nothing: the one that keeps its session.
        on: Option<crate::HostId>,
    },
    /// A session goes on at another computer of the person, with its talk, its folder and what waits in it. One that is at work
    /// goes when its turn is over, and what stops it makes it go at once.
    GoElsewhere {
        thing: ThingId,
        /// What it is called there. The window makes the id, as for `Make`.
        new: ThingId,
        /// Nothing: it stays here after all, as long as it is not there yet.
        on: Option<crate::HostId>,
    },
    /// Another session begins with all that was said in this one up to its last finished turn, and nothing ties the two
    /// together from then on. Nothing is sent, and this one hears nothing of it.
    Fork {
        /// The window makes the id, as for `Make`.
        id: ThingId,
        from: ThingId,
    },
    /// A fork in which nothing was said yet works in a copy of its project, or in the project itself.
    InCopy {
        thing: ThingId,
        on: bool,
    },
    /// One press for helpers of one batch, for exactly these. All of it is done in one write, or nothing.
    Batch {
        batch: crate::BatchId,
        things: Vec<ThingId>,
        does: crate::DoBatch,
        /// For `Stop`: the work of each of these that whoever pressed it saw, in their order, and what the press takes back. As in
        /// `Halt`. 0 or none: whatever runs there.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tasks: Vec<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<ItemId>,
        /// As in `Settle`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Ms>,
    },
    /// A helper that waits until there is room begins at once, before all others. There is no tool for it: only a person
    /// decides that.
    StartNow {
        thing: ThingId,
        /// Another one begins with the same order on this computer, and this one steps aside. Nothing: it begins itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<StartAt>,
    },
    /// Ends one command that runs, in a turn or behind it, and nothing else. The agent goes on.
    StopCall {
        thing: ThingId,
        call: ItemId,
    },
    /// Ends this server or command with everything it started, or starts it again in the same folder.
    Job {
        thing: ThingId,
        job: JobId,
        on: bool,
        /// Since when it ran for whoever pressed Stop: `Job::since`. One that began later is another one and goes on. Older
        /// windows do not say it, and older engines pass over it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<Ms>,
    },
    /// What `Job::idle` says of this one was read, and it goes on. It is not said of it again.
    KeepJob {
        thing: ThingId,
        job: JobId,
    },
    /// It was told to stop and does not: its program is ended. The talk stays and can go on.
    End {
        thing: ThingId,
    },
    /// `Stop`, or `End` when it is `now`, of the work that whoever pressed it saw: `Thing::task`. When that is over it ends
    /// nothing, however late it comes. An act of its own, because an older engine would not look at the number.
    Halt {
        thing: ThingId,
        task: u32,
        now: bool,
        /// The messages that the same press takes back. One of them can begin in that moment, and then the Stop is for it too.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<ItemId>,
    },
    Answer {
        ask: AskId,
        answer: Answer,
    },
    /// The answer by its words, and when the question was asked. What the person did not read is refused: the same place, or
    /// the same words, can mean something else by the time this arrives.
    Decide {
        decision: DecisionId,
        choice: String,
        asked: Ms,
    },
    Undo {
        decision: DecisionId,
    },
    /// The person writes a sentence down, or changes one.
    Remember {
        id: MemoryId,
        text: String,
        folder: Option<String>,
        /// When the person wrote it. Older windows left this to the host.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Ms>,
    },
    Forget {
        id: MemoryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Ms>,
    },
    /// What was done to what is remembered is as it was before: all of that moment, or its line with this number.
    /// Whatever changed since stays as it is, and its line says that it was not taken back. `again`: it is done once more.
    TakeBackMoment {
        moment: MomentId,
        line: Option<i64>,
        #[serde(default)]
        again: bool,
    },
    /// The person takes back that they forgot this one. It has a new id.
    Recall(Box<Memory>),
    /// What another computer of the person knows about them, or that it is forgotten there. Nobody pressed anything.
    Know(Box<Memory>),
    /// The person signs out of something on one of their computers, or takes that back. Or this one hears what they said at
    /// another one: nobody pressed anything then.
    SignOuts(Vec<crate::SignOut>),
    Changes(DoChanges),
    Control(DoControl),
    Room(DoRoom),
    Routine(DoRoutine),
    Server(DoServer),
    SwitchSkill {
        workspace: WorkspaceId,
        skill: crate::SkillId,
        on: bool,
    },
    AddSkill {
        workspace: WorkspaceId,
        source: crate::SkillSource,
    },
    /// Its folder is put aside whole, and comes back with `BringSkill` for so many days as the engine says.
    RemoveSkill {
        id: SkillGoneId,
        workspace: WorkspaceId,
        skill: crate::SkillId,
        /// Only as long as it is still this one, by the stamp with which it came from another computer. An older engine does
        /// not know it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<uuid::Uuid>,
    },
    /// Back to where it was. What stands there by now is not overwritten.
    BringSkill {
        id: SkillGoneId,
        workspace: WorkspaceId,
    },
    /// A session that another program began comes over as `id`, which `Get::Sessions` gave. The rest says which one the person
    /// saw there: when it is another one by now, nothing comes. The original is only read.
    Bring {
        id: ThingId,
        agent: String,
        session: String,
        folder: String,
        size: u64,
        /// The question of an agent that this answers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<AskId>,
    },
    Plan(DoPlan),
    Draft(DoDraft),
    /// The agent of this thread makes its memory of the talk shorter now. Only while it rests.
    Shorten {
        thing: ThingId,
    },
    /// What its helper changed in its own copy goes into the project, or away. When it is there already: out of it again.
    Copy {
        thing: ThingId,
        take: bool,
    },
    /// Begin, as the person changed what stood in that question.
    Goal {
        ask: AskId,
        command: String,
        turns: u32,
        share: u32,
    },
    /// What was allowed for always in this thread is asked again.
    Disallow {
        thing: ThingId,
    },
    /// Where the program of this agent is, shown by the person because Nova did not find it. Nothing: look for it again.
    Program {
        agent: String,
        /// Empty: Nova does not use this agent. Nothing: it is looked for again.
        file: Option<String>,
    },
    /// The short name of the computer of this Nova, at most `NICK` letters. Empty: the one that is made by itself.
    Nick {
        id: ThingId,
        nick: String,
    },
    /// How the face of this Nova looks. Nothing: as it came.
    Face {
        id: ThingId,
        face: Option<crate::Face>,
    },
    /// After how long what nobody used goes by itself: sessions on the computer of this Nova, and tabs in each window.
    Tidy {
        id: ThingId,
        tidy: crate::Tidy,
    },
    /// In which order the panels of what this Nova knows stand.
    Panels {
        id: ThingId,
        panels: crate::Sorted,
    },
    /// In which order the heads of the list of sessions stand.
    Heads {
        id: ThingId,
        heads: crate::Sorted,
    },
    /// Whether this Nova shows the helpers of each session as a board.
    Board {
        id: ThingId,
        board: crate::Board,
    },
    /// This session is to be named by its agent once more, whoever named it. When that gives none, after its first words.
    NameAnew {
        id: ThingId,
    },
    /// Whether the agents on the computer of this Nova name their sessions. If not they are called after their first words.
    Names {
        id: ThingId,
        on: bool,
    },
    /// Whether the Nova of this computer keeps the programs of its agents up to date.
    Renews {
        id: ThingId,
        on: bool,
    },
    /// Whether a session on the computer of this Nova goes on by itself once the limit that cut it off is over.
    Resumes {
        id: ThingId,
        on: bool,
    },
    /// Which browser the agents on the computer of this Nova use.
    Browses {
        id: ThingId,
        by: crate::Browser,
    },
    /// What agents on this computer may do from their next message on.
    Rights(crate::Rights),
    /// The same for one session alone. Nothing: as on its computer.
    RightsHere {
        thing: ThingId,
        rights: Option<crate::Rights>,
    },
    /// The same for one agent on the computer of this Nova. Nothing: as the others.
    AgentMay {
        id: ThingId,
        agent: String,
        rights: Option<crate::Rights>,
    },
    /// Takes back a yes that holds in every session. From then on it is asked again.
    DropLasting(crate::Lasting),
    /// One of several sign-ins at the same agent.
    Account(crate::DoAccount),
    /// Which other programs on this computer may start sessions.
    Door(crate::DoDoor),
    /// Takes off the disk what Nova makes again when it is needed. Nothing that somebody wrote, and no answer.
    Clear,
    /// Of a later version. It is refused, and says that this host needs an update.
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// After what is running and what waits.
    #[default]
    Next,
    /// Into the running turn, when the agent can take it; else next.
    Now,
    /// Like Next, but the message did not come from the box.
    KeepDraftNext,
    /// Like Now, but the message did not come from the box.
    KeepDraftNow,
}

impl How {
    /// For the end of the turn, whatever the agent could take before.
    pub fn is_next(self) -> bool {
        matches!(self, Self::Next | Self::KeepDraftNext)
    }

    pub fn uses_draft(self) -> bool {
        matches!(self, Self::Next | Self::Now)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ok,
    No(No),
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct No {
    pub code: NoCode,
    /// For the person: what happened, and what to do.
    pub words: String,
}

/// A window that hears this can offer to bring it.
pub const NO_GIT: &str = "Git isn't installed on this computer, so Nova can't show changes.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoCode {
    /// It is not there (any more).
    Missing,
    /// It does not fit what is there now.
    Late,
    /// The same act id came with other content, or an id is taken.
    Clash,
    /// This window may not.
    Forbidden,
    Invalid,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This computer's clock was ahead, one pressed something, and the clock was put right. Ids go on from the highest one
    /// that there was: by them each Stop from then on was old at once, and the agent worked on.
    #[test]
    fn a_stop_counts_its_age_by_the_clock_also_after_that_was_set_back() {
        let at = |s: u64| uuid::Timestamp::from_unix(uuid::NoContext, s, 0);
        let id = |s| ActId(uuid::Uuid::new_v7(at(s)));
        let stop = |s| Do { id: id(s), act: Act::Stop { thing: ThingId::new() } };
        let pressed = 1_790_000_000;
        assert!(!stop(pressed).is_too_late_at(at(pressed + 29)));
        assert!(stop(pressed).is_too_late_at(at(pressed + 30)));
        assert!(!stop(pressed).is_too_late_at(at(pressed - 3_600)), "it was pressed before the clock was set back");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        // Other ids of this program are an hour ahead.
        let _ahead = id(now + 3_600);
        assert!(!stop(now).is_too_late());
        assert!(stop(now - 40).is_too_late());
    }
}
