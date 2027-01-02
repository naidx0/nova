//! Every word the window and the host say to each other. Plain types, no I/O. See ARCHITECTURE.md.

mod accounts;
mod act;
pub mod afar;
mod along;
pub mod batches;
pub mod brain;
pub mod carry;
pub mod changes;
pub mod computer;
mod counted;
mod decisions;
pub mod does;
pub mod door;
pub mod drafts;
pub mod errands;
pub mod far_page;
pub mod files;
pub mod goals;
pub mod harmless;
pub mod health;
mod hides;
mod id;
mod inert;
mod item;
mod jobs;
mod link;
pub mod listed;
pub mod marks;
mod moments;
mod name;
mod newest;
mod page;
pub mod parts;
pub mod passwords;
pub mod plans;
pub mod plugs;
pub mod prices;
pub mod proof;
mod reason;
pub mod rooms;
pub mod routines;
mod runs;
pub mod servers;
mod service;
mod sessions;
pub mod signals;
pub mod signed;
mod site;
mod skills;
pub mod sources;
pub mod sums;
pub mod terminal;
mod thing;
pub mod times;
pub mod tools;
pub mod used;
pub mod waiting;
mod windows;
pub mod wrote;

pub use accounts::*;
pub use act::*;
pub use along::{ALONG, Along, LETTER, Letter, SHAPES};
pub use batches::{Batch, DoBatch, StartedBy};
pub use counted::{ServerUses, SkillFacts, TimesUsed};
pub use decisions::*;
pub use door::{Caller, DoDoor};
pub use drafts::{DoDraft, Draft, begins};
pub use errands::{Errand, Stands};
pub use goals::{Aim, Goal, Stage};
pub use hides::{shown_command, shown_line, shown_lines};
pub use id::*;
pub use inert::{FROM_INBOX, explained, inert, inert_but};
pub use item::*;
pub use jobs::*;
pub use link::*;
pub use moments::*;
pub use name::*;
pub use newest::*;
pub use page::*;
pub use reason::{Reason, is_short, plainly};
pub use rooms::Person;
pub use routines::Routine;
pub use runs::only_reads;
pub use servers::Server;
pub use service::{BY_KEY, WORKS_WITH, has_sign_in, plan_of, service, services, signed_in_to, works_with};
pub use sessions::*;
pub use signed::{OutOf, SignOut, Signed, SignedSite};
pub use site::*;
pub use skills::{
    OwnSkill, OwnSkills, Skill, SkillGoes, SkillGone, SkillId, SkillLink, SkillNotice, SkillSource, SkillWays,
};
pub use thing::*;
pub use times::Times;
pub use tools::{
    Came, Did, Given, GivenDay, Memory, ROLE, ROLE_LETTERS, Sending, Use, WANTS, WANTS_LETTERS, Want, What,
};
pub use waiting::{DoWaiting, Held, Waiting};
pub use windows::*;

/// Taken from one counter per host that only goes up. Every write gives the rows it touched the next one.
pub type Rev = u64;
/// Milliseconds since 1970, by the host's clock.
pub type Ms = i64;
/// Raised when an older window or host would get something wrong with the new words. Not for what is only new: a window
/// passes over what it does not know, and a host refuses it.
pub const PROTOCOL: u32 = 1;

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_zero(n: &u32) -> bool {
    *n == 0
}
