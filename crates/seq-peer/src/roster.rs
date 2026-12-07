//! Members, roles and the rules for changing them.
//!
//! The chat runs on the owner's machine (the host), so the host is the one sequencer: it applies every membership
//! request in order and logs it. Members replay the same log against their copy, so every copy converges.
//!
//! Rules (the matrix is [`permitted`], tested cell by cell in `tests/roles_matrix.rs`):
//! - the owner cannot be removed, demoted, or leave; ownership moves only by [`MemberOp::Transfer`], and the owner's
//!   chat moves to another of their own computers only by [`MemberOp::MoveHost`];
//! - the owner and admins remove members and admins (an admin may remove another
//!   admin; before, only the owner could);
//! - anyone removes (leaves) themselves, and anyone removes an agent they pay for;
//! - only the owner deletes the chat, appoints or demotes admins, and transfers ownership;
//! - an agent always bills the person who adds it (or the person whose agent added it): an `AddAgent` whose
//!   origin would bill anyone else is refused, so cost can never be pushed onto another member;
//! - removing a person removes every agent that billed them;
//! - the owner and admins change what a person may see (`SetAccess`: history from before their join,
//!   on by default) and the chat's default for new people (`SetDefaults`);
//! - only the owner decides a person's permission mode (`Access::mode`, wave 18): the mode
//!   that person's prompts run with on the owner's agents, chosen when adding them (Auto or Skip in the app) and changed
//!   from the roster; nobody chooses their own, and without one it is `ask` (the owner approves every call).
//!
//! In a team chat (`team` set) people are added by roster entry, never by invite link: the host turns an `Add` into
//! an `Admit` of the key the team enrolled, and a team role's powers in other people's chats
//! ([`crate::team::chat_permitted`]) are logged by the host as `OnBehalf` entries, which only the chat owner's key
//! may sign.
use crate::id::{sha256_hex, KeyId};
use crate::transport::PeerAddr;
use crate::wire::CallAttribution;
use sequence_core::approval::Mode;
use sequence_core::group::{
    billing_owner, Attribution, BotGrant, ChatMember, Envelope, EnvelopeBody, MemberKind,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Owner, Role::Admin, Role::Member];
}

/// What one person may see and do in a chat: the history from before their join, and the permission mode their prompts
/// run with on the chat owner's agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// The chat's history from before this person joined (yes by default).
    pub history: bool,
    /// The permission mode this person's prompts run with on the owner's agents (wave 18),
    /// only ever set by the chat owner. `None`: not set, which reads as [`FALLBACK_MODE`]. In a request, `None` keeps
    /// what is there (an admin changing history leaves the mode alone); in an admission, the chat's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
}

impl Default for Access {
    fn default() -> Access {
        Access {
            history: true,
            mode: None,
        }
    }
}

/// A person's mode when the owner set none: `ask`, every tool call waits for the owner (fails closed).
pub const FALLBACK_MODE: Mode = Mode::Ask;

/// The stricter of two modes (`ask` is the strictest, `skip` the loosest).
pub fn stricter(a: Mode, b: Mode) -> Mode {
    if a.rank() <= b.rank() {
        a
    } else {
        b
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// The machine key that speaks for this person in this chat.
    pub key: KeyId,
    pub role: Role,
    pub joined_at: i64,
    #[serde(default)]
    pub access: Access,
    /// Keys that spoke for this person before their chat moved to another of their computers ([`MemberOp::MoveHost`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<EarlierKey>,
    /// The log entry from which `key` speaks for this person: the move that gave it to them (0 before any move).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub key_from: u64,
}

/// A machine key that spoke for a person until their chat moved to another of their computers: it speaks for them in
/// the log entries from `from` (the move that gave it to them, 0 for their first key) and before `until` (the move's
/// own entry), so their history from before the move still shows, and in none outside that range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlierKey {
    pub key: KeyId,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: u64,
    pub until: u64,
}

/// Ranges of earlier keys a person keeps ([`Roster::apply_at`]).
const EARLIER_KEPT: usize = 8;

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// One owner-changing entry in a chat's kept log, for [`Roster::rebuild_earlier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OwnerStep {
    Move { seq: u64, from: KeyId, to: KeyId },
    Transfer { seq: u64 },
}

impl OwnerStep {
    fn seq(&self) -> u64 {
        match *self {
            OwnerStep::Move { seq, .. } | OwnerStep::Transfer { seq } => seq,
        }
    }
}

impl Person {
    /// Whether `key` spoke for this person in log entry `host_seq`.
    pub fn spoke_with(&self, key: &KeyId, host_seq: u64) -> bool {
        (self.key == *key && host_seq >= self.key_from)
            || self
                .earlier
                .iter()
                .any(|e| e.key == *key && e.from <= host_seq && host_seq < e.until)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Invite {
    hash: String,
    by: String,
    expires_at: i64,
    used: bool,
    /// Let the redeemer in without the owner's or an admin's yes (one approval unless the
    /// maker marked the invite auto-accept).
    auto_accept: bool,
    /// The key that presented the secret and waits for a yes: the invite is spent on it, nobody else can use it.
    reserved_by: Option<KeyId>,
}

/// Most invites open at once.
pub const MAX_OPEN_INVITES: usize = 32;
/// Most people in one chat (the host fans out to each).
pub const MAX_PEOPLE: usize = 32;
/// Most agents in one chat.
pub const MAX_AGENTS: usize = 64;
/// Most distinct keys one chat ever has: its people now plus everyone removed from it (ticket 820). A chat holds
/// [`MAX_PEOPLE`] at once, so 256 is the whole chat replaced eight times over: far above a real one. It is far below
/// the signers a machine keeps marks for ([`crate::host::LOG_KEEP`], 4096), so the marks of a chat's people, now or
/// once, never fill them and a new person's entries are never dropped as replays. And it bounds what grows with
/// `removed`: a Welcome's roster (under 32 KiB of the 384 KiB a frame may be) and the host's save, which keeps one
/// roster per kept membership entry (a few MiB when the cap is first reached, under 96 MiB at the very worst;
/// `tests/key_cap.rs` measures both).
pub const MAX_KEYS_EVER: usize = 256;
const _: () = assert!(MAX_PEOPLE < MAX_KEYS_EVER && MAX_KEYS_EVER < crate::host::LOG_KEEP);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Roster {
    pub chat_id: String,
    pub title: String,
    pub people: Vec<Person>,
    /// Agent members (`kind: agent`, origin set). People are in `people`.
    pub agents: Vec<ChatMember>,
    /// Bumped on every change, so a stale copy is easy to spot.
    pub epoch: u64,
    pub deleted: bool,
    /// Keys removed from the chat: they come back only with a new invite, never as a join request.
    #[serde(default)]
    pub removed: Vec<KeyId>,
    /// The team this chat belongs to (people are added by roster entry), or `None` for a chat of invite links.
    #[serde(default)]
    pub team: Option<String>,
    /// What a new person may see unless the one adding them says otherwise (from the team's defaults).
    #[serde(default)]
    pub defaults: Access,
    /// Where the computer the chat last moved to ([`MemberOp::MoveHost`]) said it can be reached then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_addr: Option<PeerAddr>,
    /// Hashes of open invite secrets. Never sent to members.
    #[serde(skip)]
    invites: Vec<Invite>,
}

/// A membership request. The actor is always the person whose key signed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MemberOp {
    /// A single-use invite. `code_hash` is [`invite_hash`] of the secret; the secret itself travels only in the link.
    /// Whoever presents it waits for the owner's or an admin's yes unless `auto_accept` (off when absent).
    Invite {
        code_hash: String,
        expires_at: i64,
        #[serde(default)]
        auto_accept: bool,
    },
    /// Join with an invite secret. The joiner's key is the signer.
    Join {
        id: String,
        name: String,
        code: String,
    },
    /// Let a held peer in directly (in a team chat: the key the team enrolled for `id`). `access` defaults to the
    /// chat's defaults.
    Admit {
        id: String,
        name: String,
        key: KeyId,
        #[serde(default)]
        access: Option<Access>,
    },
    /// Invite a friend or teammate (a key this person already trusts): the host keeps the invitation, and the moment
    /// that machine accepts (connects with a Hello) it is in, with no second screening. Handled by the host only.
    AddKnown {
        id: String,
        name: String,
        key: KeyId,
        #[serde(default)]
        access: Option<Access>,
    },
    /// A team admin or technical staff asks the chat's owner to let them in (nobody adds
    /// themselves). The owner accepts or declines with one click. Handled by the host only.
    RequestAccess,
    /// Team chats: invite the team member `member_id`. A request only: the host turns it into an invitation of the key
    /// the team enrolled (in on acceptance, logged as an admission), so members never need the team to replay it.
    Add {
        member_id: String,
        #[serde(default)]
        access: Option<Access>,
    },
    /// Change what a person may see ("change permissions").
    SetAccess {
        member_id: String,
        access: Access,
    },
    /// What new people may see by default.
    SetDefaults {
        access: Access,
    },
    /// Logged by the host only: `op` (an admission, a removal or an access change) that `by` asked for with a team
    /// role's power in a chat they do not run, or that the host turned from an `Add`. Only the chat owner's key signs it.
    OnBehalf {
        by: String,
        request: Box<MemberOp>,
    },
    AddAgent {
        member: ChatMember,
        /// The join's billing tuple, signed by the adder (ticket 367): caller is the adder, agent
        /// and account the member's, owner the billing every machine recomputes, chat this chat's,
        /// root_run always "". Refused when it lies. Boxed to keep the enum small; the wire shape
        /// is identical.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attribution: Option<Box<CallAttribution>>,
    },
    /// Grant or take back who may call an agent (ticket 368): the person it bills, and nobody else.
    /// `grant` `None` takes the grant back to the default (members of this chat).
    SetGrant {
        member_id: String,
        grant: Option<BotGrant>,
    },
    Remove {
        member_id: String,
    },
    Leave,
    /// Appoint (`admin`) or demote (`member`). `owner` is refused: use `Transfer`.
    SetRole {
        member_id: String,
        role: Role,
    },
    Transfer {
        to: String,
    },
    /// The owner's chat moves to another of the owner's own computers: `key` speaks for the owner from now on, and
    /// the computer that holds it hosts the chat. Owner only; never onto a key someone in the chat has. A team chat's
    /// owner key is the one the team enrolled, so the team names `key` first (`TeamOp::MoveHost`).
    MoveHost {
        key: KeyId,
        /// Where the computer that holds `key` said it can be reached when the chat moved: members that never met it
        /// dial it there ([`Roster::host_addr`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        addr: Option<PeerAddr>,
    },
    Rename {
        title: String,
    },
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Denied {
    /// The signing key is not a member.
    NotAMember,
    ChatDeleted,
    /// The role matrix says no.
    Forbidden,
    /// The owner cannot be removed or demoted and cannot leave.
    OwnerIsPermanent,
    /// No member has that id.
    UnknownMember,
    /// The target must be a person.
    NotAPerson,
    /// The id or key is already in the chat.
    AlreadyMember,
    BadInvite,
    InviteExpired,
    InviteUsed,
    /// The agent would bill someone other than the person adding it.
    WrongPayer,
    /// Empty or oversized fields, self transfer, `SetRole` to owner, a full chat.
    BadRequest,
    /// Not enrolled in the chat's team (or not with this key).
    NotATeamMember,
    TeamDeleted,
    /// Nobody adds themselves to a chat: ask the owner (`RequestAccess`).
    SelfAdd,
    /// A join's signed attribution does not match what the roster recomputes (ticket 367).
    BadAttribution,
    /// The chat has had [`MAX_KEYS_EVER`] different keys: no new one gets in (ticket 820). Between machines it
    /// travels as `bad_request`, which every build reads (an unknown word would make an older one drop the frame),
    /// so only the machine that refuses names it.
    #[serde(rename = "bad_request", skip_deserializing)]
    TooManyKeys,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Invited {
        by: String,
    },
    Joined {
        id: String,
    },
    /// A friend or teammate was invited (host only; they are in when they accept).
    InvitedPerson {
        id: String,
        by: String,
    },
    AgentAdded {
        id: String,
        billed_to: String,
    },
    Removed {
        id: String,
        by: String,
    },
    Left {
        id: String,
    },
    RoleSet {
        id: String,
        role: Role,
    },
    OwnerTransferred {
        from: String,
        to: String,
    },
    /// The owner `id`'s chat moved to their computer `key` ([`MemberOp::MoveHost`]).
    HostMoved {
        id: String,
        key: KeyId,
    },
    Renamed {
        title: String,
    },
    Deleted,
    AccessSet {
        id: String,
        access: Access,
        by: String,
    },
    DefaultsSet {
        access: Access,
    },
    GrantSet {
        id: String,
        grant: Option<BotGrant>,
    },
}

/// What an actor wants to do, for the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Invite,
    Admit,
    /// Add an agent that bills the actor.
    AddOwnAgent,
    /// Remove a person with this role.
    RemovePerson(Role),
    /// Remove an agent that bills the actor.
    RemoveOwnAgent,
    /// Remove an agent that bills someone else.
    RemoveOthersAgent,
    Leave,
    /// Appoint or demote a person with this role.
    SetRole(Role),
    Transfer,
    Rename,
    Delete,
    /// Change what another person may see.
    SetAccess,
    /// Change what new people may see.
    SetDefaults,
    /// Decide a person's permission mode, or the mode new people get (wave 18: the chat
    /// owner only, since it decides how the owner's agents run on the owner's plan).
    SetMode,
}

impl Action {
    /// Every action, each role target included, so a test can walk the whole matrix.
    pub fn all() -> Vec<Action> {
        let mut v = vec![Action::Invite, Action::Admit, Action::AddOwnAgent];
        v.extend(Role::ALL.map(Action::RemovePerson));
        v.extend([
            Action::RemoveOwnAgent,
            Action::RemoveOthersAgent,
            Action::Leave,
        ]);
        v.extend(Role::ALL.map(Action::SetRole));
        v.extend([
            Action::Transfer,
            Action::Rename,
            Action::Delete,
            Action::SetAccess,
            Action::SetDefaults,
            Action::SetMode,
        ]);
        v
    }
}

/// The roles matrix. `Ok` means the actor's role may do it; the reason otherwise.
pub fn permitted(actor: Role, action: Action) -> Result<(), Denied> {
    use Action::*;
    use Role::*;
    let ok = match action {
        Invite | Admit | Rename | SetAccess | SetDefaults => matches!(actor, Owner | Admin),
        AddOwnAgent | RemoveOwnAgent => true,
        RemovePerson(Owner) | SetRole(Owner) => return Err(Denied::OwnerIsPermanent),
        RemovePerson(Admin | Member) => matches!(actor, Owner | Admin),
        RemoveOthersAgent => matches!(actor, Owner | Admin),
        Leave if actor == Owner => return Err(Denied::OwnerIsPermanent),
        Leave => true,
        SetRole(_) | Transfer | Delete | SetMode => actor == Owner,
    };
    if ok {
        Ok(())
    } else {
        Err(Denied::Forbidden)
    }
}

/// The hash a roster keeps for an invite secret.
pub fn invite_hash(code: &str) -> String {
    sha256_hex(&[b"seq-peer/v1/invite\n", code.as_bytes()])
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
}

/// A person's or agent's name: a profile's plain-line rule (no control, zero-width or bidi characters, 915), at most
/// 80 bytes.
fn valid_name(name: &str) -> bool {
    name.trim().len() <= 80 && crate::social::plain_line(name, 80)
}

/// A Pilot's card: an id, a role of one plain line (or none) and a colour `#RRGGBB` (or none).
fn valid_pilot(p: &sequence_core::group::PilotCard) -> bool {
    let hex = |c: &str| {
        c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
    };
    valid_id(&p.id)
        && (p.role.is_empty() || crate::social::plain_line(&p.role, 120))
        && (p.color.is_empty() || hex(&p.color))
}

impl Roster {
    pub fn new(
        chat_id: &str,
        title: &str,
        owner_id: &str,
        owner_name: &str,
        owner_key: KeyId,
        now: i64,
    ) -> Roster {
        Roster {
            chat_id: chat_id.into(),
            title: title.into(),
            people: vec![Person {
                id: owner_id.into(),
                name: owner_name.into(),
                key: owner_key,
                role: Role::Owner,
                joined_at: now,
                access: Access::default(),
                earlier: vec![],
                key_from: 0,
            }],
            agents: vec![],
            epoch: 0,
            deleted: false,
            removed: vec![],
            team: None,
            defaults: Access::default(),
            host_addr: None,
            invites: vec![],
        }
    }

    /// The matrix action `op` asks for when `actor` (a person id, or `None` for someone outside the chat) sends it,
    /// for the ops a team role can matter for. `None` for everything else.
    pub fn action_for(&self, actor: Option<&str>, op: &MemberOp) -> Option<Action> {
        if self.sets_mode(op) {
            // No team role decides how the chat owner's agents run: only the owner does.
            return Some(Action::SetMode);
        }
        match op {
            MemberOp::Admit { .. } | MemberOp::Add { .. } | MemberOp::AddKnown { .. } => {
                Some(Action::Admit)
            }
            MemberOp::SetAccess { .. } => Some(Action::SetAccess),
            MemberOp::Remove { member_id } if Some(member_id.as_str()) == actor => {
                Some(Action::Leave)
            }
            MemberOp::Remove { member_id } => {
                if let Some(p) = self.person(member_id) {
                    return Some(Action::RemovePerson(p.role));
                }
                self.agent(member_id)?;
                let own = actor.is_some() && self.billing(member_id).person() == actor;
                Some(if own {
                    Action::RemoveOwnAgent
                } else {
                    Action::RemoveOthersAgent
                })
            }
            _ => None,
        }
    }

    pub fn owner(&self) -> Option<&Person> {
        self.people.iter().find(|p| p.role == Role::Owner)
    }

    /// The permission mode `person_id`'s prompts run with on the chat owner's agents: what the owner set, else
    /// [`FALLBACK_MODE`] (also for an id that is not a person here).
    pub fn mode_of(&self, person_id: &str) -> Mode {
        self.person(person_id)
            .and_then(|p| p.access.mode)
            .unwrap_or(FALLBACK_MODE)
    }

    /// Does `op` decide someone's permission mode (an admission that names one, a change of a person's mode, a new
    /// default)? Only the chat owner may (`Action::SetMode`).
    pub fn sets_mode(&self, op: &MemberOp) -> bool {
        match op {
            MemberOp::Admit { access, .. }
            | MemberOp::AddKnown { access, .. }
            | MemberOp::Add { access, .. } => access.is_some_and(|a| a.mode.is_some()),
            MemberOp::SetAccess { member_id, access } => access
                .mode
                .is_some_and(|m| Some(m) != self.person(member_id).and_then(|p| p.access.mode)),
            MemberOp::SetDefaults { access } => {
                access.mode.is_some_and(|m| Some(m) != self.defaults.mode)
            }
            MemberOp::OnBehalf { request, .. } => self.sets_mode(request),
            _ => false,
        }
    }

    /// Who owns agent `agent_id`: the person it bills (its machine runs it). `None` for an unknown or unattributed agent.
    pub fn agent_owner(&self, agent_id: &str) -> Option<&Person> {
        self.agent(agent_id)?;
        self.person(self.billing(agent_id).person()?)
    }

    /// Whether the chat should show who owns agent `agent_id` (wave 18): when its owner is
    /// not the chat's owner (the host), or when another agent of the chat runs the same provider. Otherwise the provider's
    /// logo and the agent's name already say which agent it is.
    pub fn shows_owner(&self, agent_id: &str) -> bool {
        let Some(a) = self.agent(agent_id) else {
            return false;
        };
        let Some(owner) = self.agent_owner(agent_id) else {
            return false;
        };
        let host = self.owner().map(|o| o.id.as_str());
        let twin = self
            .agents
            .iter()
            .any(|b| b.id != a.id && b.agent.is_some() && b.agent == a.agent);
        host != Some(owner.id.as_str()) || twin
    }

    /// The agents grouped by owner: the chat owner's first, then each person's in the order people joined; within an
    /// owner, in the order they were added. Agents with no owner come last.
    pub fn agents_by_owner(&self) -> Vec<&ChatMember> {
        let mut order: Vec<&str> = vec![];
        if let Some(o) = self.owner() {
            order.push(&o.id);
        }
        order.extend(
            self.people
                .iter()
                .filter(|p| p.role != Role::Owner)
                .map(|p| p.id.as_str()),
        );
        let rank = |a: &ChatMember| {
            let owner = self.billing(&a.id);
            owner
                .person()
                .and_then(|p| order.iter().position(|o| *o == p))
                .unwrap_or(order.len())
        };
        let mut out: Vec<&ChatMember> = self.agents.iter().collect();
        out.sort_by_key(|a| rank(a));
        out
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    pub fn person_by_key(&self, key: &KeyId) -> Option<&Person> {
        self.people.iter().find(|p| &p.key == key)
    }

    pub fn agent(&self, id: &str) -> Option<&ChatMember> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn is_member_id(&self, id: &str) -> bool {
        self.person(id).is_some() || self.agent(id).is_some()
    }

    /// Everyone as core `ChatMember`s: people first (join order), then agents. The input of `billing_owner`.
    pub fn members(&self) -> Vec<ChatMember> {
        self.people
            .iter()
            .map(|p| ChatMember::person(&p.id, &p.name))
            .chain(self.agents.iter().cloned())
            .collect()
    }

    /// Who pays for `member_id`. Recomputed by every machine from its own roster: never read from the wire.
    pub fn billing(&self, member_id: &str) -> Attribution {
        billing_owner(&self.members(), member_id)
    }

    /// The billing record a call `caller -> agent` in `chat` must sign (ticket 367): the person
    /// `agent` bills and its account pin, recomputed here — `root_run` is set by the caller, not
    /// here. `None` when `agent` is not an agent of this chat or pays nobody.
    pub fn call_attribution(
        &self,
        agent: &str,
        caller: &str,
        chat: &str,
    ) -> Option<CallAttribution> {
        let m = self.agent(agent)?;
        let owner = self.billing(agent).person()?.to_string();
        Some(CallAttribution {
            caller: caller.into(),
            agent: agent.into(),
            owner,
            account: m.account.clone().unwrap_or_default(),
            chat: chat.into(),
            root_run: String::new(),
        })
    }

    /// The call records a person's prompt of `env` signs (ticket 367): one per agent of the chat it
    /// names that pays someone, in mention order, each naming its own run as the root. An agent's
    /// prompt (a delegated call) signs `root`, the root of the prompt it answers: with none it
    /// signs nothing, since `""` would claim it is the root. Empty when the prompt calls no agent.
    pub fn call_records(&self, env: &Envelope, root: &str) -> Vec<CallAttribution> {
        let by_person = self.person(&env.from).is_some();
        if !by_person && root.is_empty() {
            return vec![];
        }
        let EnvelopeBody::Text { mentions, .. } = &env.body else {
            return vec![];
        };
        let mut out: Vec<CallAttribution> = vec![];
        for m in mentions {
            if out.iter().any(|a| &a.agent == m) {
                continue;
            }
            let Some(mut a) = self.call_attribution(m, &env.from, &env.chat_id) else {
                continue;
            };
            a.root_run = if by_person {
                crate::wire::run_id(&env.id, m)
            } else {
                root.to_string()
            };
            out.push(a);
        }
        out
    }

    /// Compute never moves: an agent runs only on the machine of the person it bills.
    pub fn may_run_here(&self, agent_id: &str, local_person: &str) -> bool {
        self.agent(agent_id).is_some() && self.billing(agent_id).person() == Some(local_person)
    }

    /// A key speaks for its own person and for the agents that bill that person (they run on its machine).
    pub fn speaks_for(&self, key: &KeyId, member_id: &str) -> bool {
        let Some(p) = self.person_by_key(key) else {
            return false;
        };
        p.id == member_id || self.may_run_here(member_id, &p.id)
    }

    /// The person `key` spoke for in log entry `host_seq`: one it was the key of for a range of entries before a move,
    /// else the one it is the key of now, from the move that gave it to them (or an earlier range of theirs if the chat
    /// moved back to this key).
    pub fn person_at(&self, key: &KeyId, host_seq: u64) -> Option<&Person> {
        (self.people.iter())
            .find(|p| p.key != *key && p.spoke_with(key, host_seq))
            .or_else(|| (self.person_by_key(key)).filter(|p| p.spoke_with(key, host_seq)))
    }

    /// [`Roster::speaks_for`] in log entry `host_seq` ([`Roster::person_at`]).
    pub fn spoke_for(&self, key: &KeyId, member_id: &str, host_seq: u64) -> bool {
        let Some(p) = self.person_at(key, host_seq) else {
            return false;
        };
        p.id == member_id || self.may_run_here(member_id, &p.id)
    }

    /// [`Roster::apply`] as log entry `host_seq`: a move keeps the range of entries the key it lets go held, so a key
    /// the chat came back to never speaks for the entries another of the person's computers held. The 8 newest ranges
    /// are kept: an entry older than those reads as a stranger's, never as the person's.
    pub fn apply_at(
        &mut self,
        actor: &KeyId,
        op: &MemberOp,
        now: i64,
        host_seq: u64,
    ) -> Result<Vec<Change>, Denied> {
        let changes = self.apply(actor, op, now)?;
        for c in &changes {
            if let Change::HostMoved { id, .. } = c {
                let p = self.person_mut(id);
                p.earlier.push(EarlierKey {
                    key: *actor,
                    from: p.key_from,
                    until: host_seq,
                });
                p.earlier.sort_by_key(|e| (e.from, e.until));
                if p.earlier.len() > EARLIER_KEPT {
                    p.earlier.remove(0);
                }
                p.key_from = host_seq;
            }
        }
        Ok(changes)
    }

    /// Rebuild the owner's missing `earlier` ranges and `key_from` as of entry `at` from `steps` (verified owner moves
    /// and transfers in ascending order from the kept log starting at `first_seq`). Never widens a range beyond what
    /// the kept log proves, stops at an ownership transfer, and narrows an over-wide existing range when an earlier
    /// move or transfer in the log bounds it.
    pub(crate) fn rebuild_earlier(&mut self, at: u64, first_seq: Option<u64>, steps: &[OwnerStep]) {
        let Some(first) = first_seq else {
            return;
        };
        let Some(owner) = self.people.iter_mut().find(|p| p.role == Role::Owner) else {
            return;
        };
        let mut cur_key = owner.key;
        let mut cur_until: Option<u64> = None;
        let mut newest_move: Option<u64> = None;
        let mut proven: Vec<(EarlierKey, bool)> = Vec::new();
        let mut hit_transfer: Option<u64> = None;
        let mut broken = false;
        for step in steps.iter().rev().filter(|s| s.seq() <= at) {
            match *step {
                OwnerStep::Transfer { seq } => {
                    hit_transfer = Some(seq);
                    break;
                }
                OwnerStep::Move { seq, from, to } => {
                    if to != cur_key {
                        broken = true;
                        break;
                    }
                    if newest_move.is_none() {
                        newest_move = Some(seq);
                    }
                    if let Some(until) = cur_until {
                        if seq < until {
                            proven.push((
                                EarlierKey {
                                    key: cur_key,
                                    from: seq,
                                    until,
                                },
                                true,
                            ));
                        }
                    }
                    cur_key = from;
                    cur_until = Some(seq);
                }
            }
        }
        if !broken {
            if let Some(until) = cur_until {
                let (from, bound_by_op) = match hit_transfer {
                    Some(t) => (t, true),
                    None if first == 1 => (0, false),
                    None => (first, false),
                };
                if from < until {
                    proven.push((
                        EarlierKey {
                            key: cur_key,
                            from,
                            until,
                        },
                        bound_by_op,
                    ));
                }
            }
        }
        if let Some(m) = newest_move {
            owner.key_from = owner.key_from.max(m);
        }
        for (range, bound_by_op) in proven {
            if let Some(ex) = owner
                .earlier
                .iter_mut()
                .find(|e| e.key == range.key && e.until == range.until)
            {
                if bound_by_op {
                    ex.from = ex.from.max(range.from);
                }
            } else {
                owner.earlier.push(range);
            }
        }
        owner.earlier.sort_by_key(|e| (e.from, e.until));
        while owner.earlier.len() > EARLIER_KEPT {
            owner.earlier.remove(0);
        }
    }

    pub fn open_invites(&self) -> usize {
        self.invites.iter().filter(|i| !i.used).count()
    }

    /// Apply one request signed by `actor`. Nothing changes on `Err`.
    pub fn apply(&mut self, actor: &KeyId, op: &MemberOp, now: i64) -> Result<Vec<Change>, Denied> {
        if self.deleted {
            return Err(Denied::ChatDeleted);
        }
        if let MemberOp::Join { id, name, code } = op {
            return self.join(actor, id, name, code, now);
        }
        let me = self.person_by_key(actor).ok_or(Denied::NotAMember)?.clone();
        if self.sets_mode(op) {
            // A person's permission mode is the chat owner's decision, whoever else may admit or change access.
            permitted(me.role, Action::SetMode)?;
        }
        let changes = match op {
            MemberOp::Join { .. } => unreachable!("handled above"),
            MemberOp::Invite {
                code_hash,
                expires_at,
                auto_accept,
            } => {
                permitted(me.role, Action::Invite)?;
                if self.team.is_some() {
                    // A team chat adds people by roster entry: its members were authorized once, by the team.
                    return Err(Denied::BadRequest);
                }
                let hex_ok = code_hash.len() == 64
                    && code_hash
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
                if !hex_ok || *expires_at <= now || self.open_invites() >= MAX_OPEN_INVITES {
                    return Err(Denied::BadRequest);
                }
                if self.invites.iter().any(|i| &i.hash == code_hash) {
                    return Err(Denied::BadRequest);
                }
                self.invites.push(Invite {
                    hash: code_hash.clone(),
                    by: me.id.clone(),
                    expires_at: *expires_at,
                    used: false,
                    auto_accept: *auto_accept,
                    reserved_by: None,
                });
                vec![Change::Invited { by: me.id }]
            }
            MemberOp::Admit {
                id,
                name,
                key,
                access,
            } => {
                permitted(me.role, Action::Admit)?;
                self.check_new_person(id, name, key)?;
                let access = self.admission_access(*access);
                self.add_person(id, name, *key, access, now);
                vec![Change::Joined { id: id.clone() }]
            }
            // Only the host turns these into an invitation, a request or an admission; never applied as such.
            MemberOp::Add { .. } | MemberOp::AddKnown { .. } | MemberOp::RequestAccess => {
                return Err(Denied::BadRequest)
            }
            MemberOp::SetAccess { member_id, access } => {
                permitted(me.role, Action::SetAccess)?;
                let Some(target) = self.person(member_id).cloned() else {
                    return Err(if self.agent(member_id).is_some() {
                        Denied::NotAPerson
                    } else {
                        Denied::UnknownMember
                    });
                };
                // A request without a mode keeps the one there (an admin's history change leaves it alone).
                let next = Access {
                    history: access.history,
                    mode: access.mode.or(target.access.mode),
                };
                if target.role == Role::Owner && next.mode != target.access.mode {
                    // The owner's own prompts run with the owner's own settings: a mode for them would mean nothing.
                    return Err(Denied::BadRequest);
                }
                self.person_mut(member_id).access = next;
                vec![Change::AccessSet {
                    id: member_id.clone(),
                    access: next,
                    by: me.id,
                }]
            }
            MemberOp::SetDefaults { access } => {
                permitted(me.role, Action::SetDefaults)?;
                let next = Access {
                    history: access.history,
                    mode: access.mode.or(self.defaults.mode),
                };
                self.defaults = next;
                vec![Change::DefaultsSet { access: next }]
            }
            MemberOp::OnBehalf { by, request } => {
                if me.role != Role::Owner {
                    return Err(Denied::Forbidden);
                }
                let allowed = matches!(
                    **request,
                    MemberOp::Admit { .. } | MemberOp::Remove { .. } | MemberOp::SetAccess { .. }
                );
                if !allowed || !valid_id(by) {
                    return Err(Denied::BadRequest);
                }
                let mut changes = self.apply(actor, request, now)?;
                for c in changes.iter_mut() {
                    match c {
                        Change::Removed { by: b, .. } | Change::AccessSet { by: b, .. } => {
                            *b = by.clone()
                        }
                        _ => {}
                    }
                }
                // The inner apply counted the change already.
                return Ok(changes);
            }
            MemberOp::AddAgent {
                member,
                attribution,
            } => {
                permitted(me.role, Action::AddOwnAgent)?;
                if let Some(a) = attribution {
                    // The join's billing record is a claim on what this roster recomputes.
                    let mut with = self.members();
                    with.push(member.clone());
                    let ok = a.caller == me.id
                        && a.agent == member.id
                        && a.chat == self.chat_id
                        && a.root_run.is_empty()
                        && a.account == member.account.as_deref().unwrap_or("")
                        && billing_owner(&with, &member.id).person() == Some(a.owner.as_str());
                    if !ok {
                        return Err(Denied::BadAttribution);
                    }
                }
                self.add_agent(&me, member)?
            }
            MemberOp::SetGrant { member_id, grant } => {
                // Only the person the agent bills grants its access: never a chat role.
                if self.person(member_id).is_some() {
                    return Err(Denied::NotAPerson);
                }
                let Some(agent) = self.agents.iter().position(|a| a.id == *member_id) else {
                    return Err(Denied::UnknownMember);
                };
                if self.billing(member_id).person() != Some(me.id.as_str()) {
                    return Err(Denied::WrongPayer);
                }
                if let Some(BotGrant::Team { team }) = grant {
                    if !valid_id(team) {
                        return Err(Denied::BadRequest);
                    }
                }
                self.agents[agent].grant = grant.clone();
                vec![Change::GrantSet {
                    id: member_id.clone(),
                    grant: grant.clone(),
                }]
            }
            MemberOp::Remove { member_id } if member_id == &me.id => self.leave(&me)?,
            MemberOp::Remove { member_id } => self.remove(&me, member_id)?,
            MemberOp::Leave => self.leave(&me)?,
            MemberOp::SetRole { member_id, role } => {
                if *role == Role::Owner {
                    return Err(Denied::BadRequest);
                }
                let target = self.person(member_id).cloned();
                let target = match target {
                    Some(t) => t,
                    None if self.agent(member_id).is_some() => return Err(Denied::NotAPerson),
                    None => return Err(Denied::UnknownMember),
                };
                permitted(me.role, Action::SetRole(target.role))?;
                self.person_mut(member_id).role = *role;
                vec![Change::RoleSet {
                    id: member_id.clone(),
                    role: *role,
                }]
            }
            MemberOp::Transfer { to } => {
                permitted(me.role, Action::Transfer)?;
                if to == &me.id {
                    return Err(Denied::BadRequest);
                }
                if self.person(to).is_none() {
                    return Err(if self.agent(to).is_some() {
                        Denied::NotAPerson
                    } else {
                        Denied::UnknownMember
                    });
                }
                self.person_mut(&me.id).role = Role::Admin;
                self.person_mut(to).role = Role::Owner;
                vec![Change::OwnerTransferred {
                    from: me.id,
                    to: to.clone(),
                }]
            }
            MemberOp::MoveHost { key, addr } => {
                permitted(me.role, Action::Transfer)?;
                if *key == me.key {
                    return Err(Denied::BadRequest);
                }
                if self.person_by_key(key).is_some() {
                    return Err(Denied::AlreadyMember);
                }
                if !self.removed.contains(key)
                    && self.people.len() + self.removed.len() >= MAX_KEYS_EVER
                {
                    return Err(Denied::TooManyKeys);
                }
                // The old key speaks for nobody here any more: like a removed one, its marks are kept everywhere.
                self.removed.retain(|k| k != key);
                self.removed.push(me.key);
                self.person_mut(&me.id).key = *key;
                self.host_addr = addr.clone().filter(PeerAddr::valid);
                vec![Change::HostMoved {
                    id: me.id,
                    key: *key,
                }]
            }
            MemberOp::Rename { title } => {
                permitted(me.role, Action::Rename)?;
                let t = title.trim();
                if t.is_empty() || t.len() > 200 || t.chars().any(char::is_control) {
                    return Err(Denied::BadRequest);
                }
                self.title = t.to_string();
                vec![Change::Renamed { title: t.into() }]
            }
            MemberOp::Delete => {
                permitted(me.role, Action::Delete)?;
                self.deleted = true;
                self.invites.clear();
                vec![Change::Deleted]
            }
        };
        // Invites are the host's own business (members never check a join), so they do not change the shared state.
        if !matches!(op, MemberOp::Invite { .. }) {
            self.epoch += 1;
        }
        Ok(changes)
    }

    fn person_mut(&mut self, id: &str) -> &mut Person {
        self.people
            .iter_mut()
            .find(|p| p.id == id)
            .expect("caller checked the person exists")
    }

    /// What a new person gets: the access the admission names, its gaps (and no access at all) filled from the chat's
    /// defaults.
    pub fn admission_access(&self, access: Option<Access>) -> Access {
        match access {
            Some(a) => Access {
                history: a.history,
                mode: a.mode.or(self.defaults.mode),
            },
            None => self.defaults,
        }
    }

    pub(crate) fn check_new_person(&self, id: &str, name: &str, key: &KeyId) -> Result<(), Denied> {
        if !valid_id(id) || !valid_name(name) || self.people.len() >= MAX_PEOPLE {
            return Err(Denied::BadRequest);
        }
        if self.is_member_id(id) || self.person_by_key(key).is_some() {
            return Err(Denied::AlreadyMember);
        }
        // A key that was here before comes back without counting twice; a chat saved over the cap keeps its people.
        if !self.removed.contains(key) && self.people.len() + self.removed.len() >= MAX_KEYS_EVER {
            return Err(Denied::TooManyKeys);
        }
        Ok(())
    }

    fn add_person(&mut self, id: &str, name: &str, key: KeyId, access: Access, now: i64) {
        self.removed.retain(|k| k != &key);
        self.people.push(Person {
            id: id.into(),
            name: name.trim().into(),
            key,
            role: Role::Member,
            joined_at: now,
            access,
            earlier: vec![],
            key_from: 0,
        });
    }

    /// A key presents an invite secret on the host: the invite is spent on that key (single use), and the answer says
    /// whether it lets them in at once (`true`: auto-accept) or waits for the owner's or an admin's yes (`false`).
    pub fn reserve_invite(&mut self, actor: &KeyId, code: &str, now: i64) -> Result<bool, Denied> {
        if self.deleted {
            return Err(Denied::ChatDeleted);
        }
        let pos = self.check_invite(actor, code, now)?;
        if self.person_by_key(actor).is_some() {
            return Err(Denied::AlreadyMember);
        }
        self.invites[pos].reserved_by = Some(*actor);
        Ok(self.invites[pos].auto_accept)
    }

    /// The open invite for `code` that `actor` may use: not used, not spent on another key, not expired, and its
    /// maker still may invite.
    fn check_invite(&self, actor: &KeyId, code: &str, now: i64) -> Result<usize, Denied> {
        let hash = invite_hash(code);
        let pos = self
            .invites
            .iter()
            .position(|i| i.hash == hash)
            .ok_or(Denied::BadInvite)?;
        let inv = &self.invites[pos];
        if inv.used || inv.reserved_by.is_some_and(|k| k != *actor) {
            return Err(Denied::InviteUsed);
        }
        if now >= inv.expires_at && inv.reserved_by.is_none() {
            return Err(Denied::InviteExpired);
        }
        match self.person(&inv.by) {
            Some(p) if permitted(p.role, Action::Invite).is_ok() => Ok(pos),
            _ => Err(Denied::BadInvite),
        }
    }

    /// The invite spent on `actor` while it waits for a yes is now used (it was let in).
    pub fn settle_invite(&mut self, actor: &KeyId) {
        for i in self.invites.iter_mut() {
            if i.reserved_by == Some(*actor) {
                i.used = true;
            }
        }
    }

    fn join(
        &mut self,
        actor: &KeyId,
        id: &str,
        name: &str,
        code: &str,
        now: i64,
    ) -> Result<Vec<Change>, Denied> {
        let hash = invite_hash(code);
        let pos = self
            .invites
            .iter()
            .position(|i| i.hash == hash)
            .ok_or(Denied::BadInvite)?;
        let inv = self.invites[pos].clone();
        if inv.used || inv.reserved_by.is_some_and(|k| k != *actor) {
            return Err(Denied::InviteUsed);
        }
        if now >= inv.expires_at {
            return Err(Denied::InviteExpired);
        }
        // An invite dies with its maker's authority.
        match self.person(&inv.by) {
            Some(p) if permitted(p.role, Action::Invite).is_ok() => {}
            _ => return Err(Denied::BadInvite),
        }
        self.check_new_person(id, name, actor)?;
        self.invites[pos].used = true;
        let access = self.defaults;
        self.add_person(id, name, *actor, access, now);
        self.epoch += 1;
        Ok(vec![Change::Joined { id: id.into() }])
    }

    fn add_agent(&mut self, me: &Person, member: &ChatMember) -> Result<Vec<Change>, Denied> {
        if member.kind != MemberKind::Agent
            || member.origin.is_none()
            || !valid_id(&member.id)
            || !valid_name(&member.name)
            || member
                .account
                .as_deref()
                .is_some_and(|a| !sequence_core::group::valid_account_scope(a))
            || member.pilot.as_ref().is_some_and(|p| !valid_pilot(p))
            || self.agents.len() >= MAX_AGENTS
        {
            return Err(Denied::BadRequest);
        }
        if self.is_member_id(&member.id) {
            return Err(Denied::AlreadyMember);
        }
        let mut with = self.members();
        with.push(member.clone());
        match billing_owner(&with, &member.id) {
            Attribution::Person { id } if id == me.id => {}
            _ => return Err(Denied::WrongPayer),
        }
        self.agents.push(member.clone());
        Ok(vec![Change::AgentAdded {
            id: member.id.clone(),
            billed_to: me.id.clone(),
        }])
    }

    fn remove(&mut self, me: &Person, member_id: &str) -> Result<Vec<Change>, Denied> {
        if let Some(target) = self.person(member_id).cloned() {
            permitted(me.role, Action::RemovePerson(target.role))?;
            self.people.retain(|p| p.id != member_id);
            self.removed.push(target.key);
            let mut out = vec![Change::Removed {
                id: member_id.into(),
                by: me.id.clone(),
            }];
            out.extend(self.drop_orphans(&me.id));
            return Ok(out);
        }
        if self.agent(member_id).is_some() {
            let own = self.billing(member_id).person() == Some(me.id.as_str());
            permitted(
                me.role,
                if own {
                    Action::RemoveOwnAgent
                } else {
                    Action::RemoveOthersAgent
                },
            )?;
            self.agents.retain(|a| a.id != member_id);
            let mut out = vec![Change::Removed {
                id: member_id.into(),
                by: me.id.clone(),
            }];
            out.extend(self.drop_orphans(&me.id));
            return Ok(out);
        }
        Err(Denied::UnknownMember)
    }

    fn leave(&mut self, me: &Person) -> Result<Vec<Change>, Denied> {
        permitted(me.role, Action::Leave)?;
        self.people.retain(|p| p.id != me.id);
        self.removed.push(me.key);
        let mut out = vec![Change::Left { id: me.id.clone() }];
        out.extend(self.drop_orphans(&me.id));
        Ok(out)
    }

    /// Agents that no longer bill a member leave with whoever they billed.
    fn drop_orphans(&mut self, by: &str) -> Vec<Change> {
        let mut out = vec![];
        loop {
            let members = self.members();
            let orphan = self
                .agents
                .iter()
                .find(|a| billing_owner(&members, &a.id).person().is_none())
                .map(|a| a.id.clone());
            match orphan {
                Some(id) => {
                    self.agents.retain(|a| a.id != id);
                    out.push(Change::Removed { id, by: by.into() });
                }
                None => return out,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;
    use sequence_core::group::AgentOrigin;

    #[test]
    fn invite_hashes_are_domain_separated_hex() {
        let h = invite_hash("abc");
        assert_eq!(h.len(), 64);
        assert_ne!(h, sha256_hex(&[b"abc"]));
    }

    #[test]
    fn a_new_roster_has_one_owner_and_epoch_zero() {
        let k = Identity::from_seed(&[1; 32]).key();
        let r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        assert_eq!(r.owner().unwrap().id, "alex");
        assert_eq!(r.epoch, 0);
        assert!(r.speaks_for(&k, "alex"));
        assert!(!r.speaks_for(&k, "ana"));
    }

    /// 915: a joiner named with a bidi override (`x` U+202E `gnp.exe` shows as `xexe.png`) is refused at the roster,
    /// by an invite or by an admission, under the same plain-line rule as a profile; the plain name gets in.
    #[test]
    fn a_name_with_a_bidi_override_is_refused() {
        let k = Identity::from_seed(&[1; 32]).key();
        let bo = Identity::from_seed(&[2; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        let invite = MemberOp::Invite {
            code_hash: invite_hash("s"),
            expires_at: 100,
            auto_accept: false,
        };
        r.apply(&k, &invite, 2).unwrap();
        let join = |name: &str| MemberOp::Join {
            id: "bo".into(),
            name: name.into(),
            code: "s".into(),
        };
        let admit = |name: &str| MemberOp::Admit {
            id: "bo".into(),
            name: name.into(),
            key: bo,
            access: None,
        };
        let raw = "x\u{202E}gnp.exe";
        assert_eq!(r.apply(&bo, &join(raw), 3), Err(Denied::BadRequest));
        assert_eq!(r.apply(&k, &admit(raw), 3), Err(Denied::BadRequest));
        assert!(r.people.iter().all(|p| p.name != raw));
        r.apply(&bo, &join("xgnp.exe"), 3).unwrap();
        assert_eq!(r.person("bo").unwrap().name, "xgnp.exe");
    }

    #[test]
    fn invites_are_not_serialized() {
        let k = Identity::from_seed(&[1; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        r.apply(
            &k,
            &MemberOp::Invite {
                code_hash: invite_hash("s"),
                expires_at: 100,
                auto_accept: false,
            },
            2,
        )
        .unwrap();
        let j = crate::json_to_string(&r).unwrap();
        assert!(!j.contains(&invite_hash("s")), "{j}");
        let back: Roster = crate::json_from_str(&j).unwrap();
        assert_eq!(back.open_invites(), 0);
        assert_eq!(r.open_invites(), 1);
    }

    /// A key the owner's chat moved away from speaks for them in the entries it held only: after moves to b at 5, back
    /// to a at 9 and to b at 12, a speaks for entries 4 and 10 but not 8, which b held, and b not for 3.
    #[test]
    fn a_moved_key_speaks_for_its_owner_only_before_the_move() {
        let (a, b) = (made_up(1), made_up(2));
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", a, 1);
        let to = |key| MemberOp::MoveHost { key, addr: None };
        r.apply_at(&a, &to(b), 2, 5).unwrap();
        assert!(r.spoke_for(&a, "alex", 4) && !r.spoke_for(&a, "alex", 5));
        assert!(r.spoke_for(&b, "alex", 6));
        assert!(r.person_at(&a, 6).is_none() && !r.speaks_for(&a, "alex"));
        r.apply_at(&b, &to(a), 3, 9).unwrap();
        r.apply_at(&a, &to(b), 4, 12).unwrap();
        let owner = r.owner().unwrap();
        assert_eq!(owner.key, b);
        assert_eq!(
            owner.earlier,
            [
                EarlierKey {
                    key: a,
                    from: 0,
                    until: 5
                },
                EarlierKey {
                    key: b,
                    from: 5,
                    until: 9
                },
                EarlierKey {
                    key: a,
                    from: 9,
                    until: 12
                }
            ]
        );
        assert!(r.spoke_for(&a, "alex", 4));
        assert!(!r.spoke_for(&a, "alex", 8));
        assert!(r.spoke_for(&a, "alex", 10));
        assert!(r.spoke_for(&b, "alex", 6));
        assert!(!r.spoke_for(&b, "alex", 3));
        assert!(!r.spoke_for(&b, "alex", 10));
        assert!(!r.spoke_for(&a, "alex", 12));
        let back: Roster = crate::json_from_str(&crate::json_to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }

    /// A roster saved before ranges (no `from`, no `key_from`) reads as it did: each key from entry 0.
    #[test]
    fn a_roster_saved_before_ranges_reads_as_before() {
        let (a, b) = (made_up(1), made_up(2));
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", a, 1);
        r.apply_at(&a, &MemberOp::MoveHost { key: b, addr: None }, 2, 5)
            .unwrap();
        let j = crate::json_to_string(&r).unwrap();
        assert!(
            j.contains(r#""key_from":5"#) && !j.contains(r#""from":"#),
            "{j}"
        );
        let old: Roster = crate::json_from_str(&j.replace(r#","key_from":5"#, "")).unwrap();
        let owner = old.owner().unwrap();
        assert!(owner.spoke_with(&a, 4) && !owner.spoke_with(&a, 5));
        assert!(owner.spoke_with(&b, 3) && !r.owner().unwrap().spoke_with(&b, 3));
    }

    fn made_up(n: u16) -> KeyId {
        let mut b = [7; 32];
        b[..2].copy_from_slice(&n.to_be_bytes());
        Identity::from_seed(&b).key()
    }

    fn admit(n: u16) -> MemberOp {
        MemberOp::Admit {
            id: format!("p{n}"),
            name: "P".into(),
            key: made_up(n),
            access: None,
        }
    }

    /// 820: a chat takes distinct keys up to the cap; the next new key is refused, by admission, by invite and on the
    /// host's check before an invitation, and nothing changes; a key that was in the chat before still gets in, by
    /// admission and by the invite the refusal did not spend, and is counted once.
    #[test]
    fn a_chat_takes_distinct_keys_up_to_the_cap_and_then_only_keys_it_knew() {
        let k = Identity::from_seed(&[1; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        for n in 1..MAX_KEYS_EVER as u16 {
            r.apply(&k, &admit(n), 2).unwrap();
            let member_id = format!("p{n}");
            r.apply(&k, &MemberOp::Remove { member_id }, 2).unwrap();
        }
        assert_eq!(r.people.len() + r.removed.len(), MAX_KEYS_EVER);
        let invite = MemberOp::Invite {
            code_hash: invite_hash("s"),
            expires_at: 100,
            auto_accept: true,
        };
        r.apply(&k, &invite, 3).unwrap();
        let join = |id: &str| MemberOp::Join {
            id: id.into(),
            name: "P".into(),
            code: "s".into(),
        };
        let before = r.clone();
        assert_eq!(r.apply(&k, &admit(9000), 4), Err(Denied::TooManyKeys));
        assert_eq!(
            r.apply(&made_up(9001), &join("new"), 4),
            Err(Denied::TooManyKeys)
        );
        assert_eq!(
            r.check_new_person("new", "New", &made_up(9002)),
            Err(Denied::TooManyKeys)
        );
        assert_eq!(r, before);
        r.apply(&k, &admit(5), 5).unwrap();
        r.apply(&made_up(6), &join("p6"), 5).unwrap();
        assert_eq!(r.people.len(), 3);
        assert_eq!(r.people.len() + r.removed.len(), MAX_KEYS_EVER);
    }

    /// 820: a chat saved with more keys than the cap (before there was one) loads and works for its people: roles,
    /// a rename, a removal, and a key it knew let in again by an admin. Only a new key is refused.
    #[test]
    fn a_roster_saved_over_the_cap_loads_and_works_for_its_people() {
        let k = Identity::from_seed(&[1; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        r.apply(&k, &admit(1), 2).unwrap();
        r.removed = (100..110 + MAX_KEYS_EVER as u16).map(made_up).collect();
        let mut r: Roster = crate::json_from_str(&crate::json_to_string(&r).unwrap()).unwrap();
        assert_eq!(r.people.len() + r.removed.len(), MAX_KEYS_EVER + 12);
        let admin = MemberOp::SetRole {
            member_id: "p1".into(),
            role: Role::Admin,
        };
        r.apply(&k, &admin, 3).unwrap();
        let title = "Still here".to_string();
        r.apply(&made_up(1), &MemberOp::Rename { title }, 3)
            .unwrap();
        r.apply(&made_up(1), &admit(100), 4).unwrap();
        assert_eq!(
            r.apply(&made_up(1), &admit(9000), 4),
            Err(Denied::TooManyKeys)
        );
        let member_id = "p100".to_string();
        r.apply(&k, &MemberOp::Remove { member_id }, 5).unwrap();
        assert_eq!(r.people.len() + r.removed.len(), MAX_KEYS_EVER + 12);
    }

    /// 820: between machines the cap's refusal is `bad_request`, the word a build from before it reads as a refusal
    /// (a word it does not know would make it drop the whole frame).
    #[test]
    fn the_key_cap_refusal_travels_as_a_reason_every_build_reads() {
        let j = crate::json_to_string(&Denied::TooManyKeys).unwrap();
        assert_eq!(j, "\"bad_request\"");
        assert_eq!(
            crate::json_from_str::<Denied>(&j).ok(),
            Some(Denied::BadRequest)
        );
        assert!(crate::json_from_str::<Denied>("\"too_many_keys\"").is_err());
    }

    /// A shared Pilot's card rides its agent member onto every copy; a card that is not an id, a plain role and a
    /// colour is refused with the member (control: the same member with a good card is let in).
    #[test]
    fn a_pilot_card_is_kept_with_its_agent_and_a_bad_card_is_refused() {
        use sequence_core::group::PilotCard;
        let k = Identity::from_seed(&[1; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        let card = |id: &str, role: &str, color: &str| PilotCard {
            id: id.into(),
            role: role.into(),
            color: color.into(),
        };
        let add = |r: &mut Roster, id: &str, pilot: PilotCard| {
            let member = ChatMember {
                pilot: Some(pilot),
                ..ChatMember::agent(
                    id,
                    "Juniper",
                    "claude",
                    AgentOrigin::AddedBy { by: "alex".into() },
                )
            };
            let attribution = None;
            r.apply(
                &k,
                &MemberOp::AddAgent {
                    member,
                    attribution,
                },
                2,
            )
        };
        for (n, bad) in [
            card("no spaces", "Reviewer", "#3366FF"),
            card("juniper", "two\nlines", "#3366FF"),
            card("juniper", "hidden\u{202E}", "#3366FF"),
            card("juniper", "Reviewer", "blue"),
            card("juniper", &"r".repeat(121), ""),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                add(&mut r, &format!("j{n}"), bad),
                Err(Denied::BadRequest),
                "{n}"
            );
        }
        let good = card("juniper", "Reviewer", "#3366FF");
        add(&mut r, "juniper-alex", good.clone()).unwrap();
        add(&mut r, "bare", card("juniper", "", "")).unwrap();
        let copy: Roster = crate::json_from_str(&crate::json_to_string(&r).unwrap()).unwrap();
        assert_eq!(copy.agent("juniper-alex").unwrap().pilot, Some(good));
        let plain = ChatMember::agent(
            "c",
            "Claude",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        );
        assert!(
            !crate::json_to_string(&plain).unwrap().contains("pilot"),
            "an agent that is no Pilot is unchanged on the wire"
        );
    }

    #[test]
    fn agent_ids_and_people_ids_share_one_namespace() {
        let k = Identity::from_seed(&[1; 32]).key();
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", k, 1);
        let clash = ChatMember::agent(
            "alex",
            "Alex bot",
            "claude",
            AgentOrigin::AddedBy { by: "alex".into() },
        );
        assert_eq!(
            r.apply(
                &k,
                &MemberOp::AddAgent {
                    member: clash,
                    attribution: None,
                },
                2
            ),
            Err(Denied::AlreadyMember)
        );
    }
}
