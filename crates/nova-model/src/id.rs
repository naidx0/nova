use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};
use uuid::Uuid;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// A new one. They sort by the time they were made.
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
        impl FromStr for $name {
            type Err = uuid::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.parse().map(Self)
            }
        }
    )*};
}

ids! {
    /// A computer's engine, for life.
    HostId
    /// One start of a host. A new one means everything that was running has ended.
    StartId
    WorkspaceId
    ThingId
    /// A window of another program, from the yes to the end of the lend.
    LentId
    ItemId
    /// One turn of an agent.
    RunId
    /// A server or a command that goes on for a session.
    JobId
    /// Made by the host for each question and never used again, so an old answer fits nothing new.
    AskId
    /// Made by the window for each thing it asks to be done. A repeat gets the first answer.
    ActId
    DecisionId
    MemoryId
    /// Something came into what is remembered, or changed there.
    MomentId
    RuleId
    RoutineId
    ErrandId
    /// The helpers that one session started for one message.
    BatchId
    ServerId
    PlanId
    /// Made by the window for each skill that it takes away, and brought back by it.
    SkillGoneId
    /// Something that was made for the person, however often.
    PieceId
    StepId
    /// What one device has in the box of one thread.
    DraftId
    RoomId
    /// One invitation into a room, and who came in with it.
    PersonId
    /// A program that the person let start sessions.
    CallerId
}
