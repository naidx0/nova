//! Team workspaces.
//!
//! A team is the set of machines that may be put into each other's chats without an invite link. Each person's
//! machine is authorized once: it enrolls with a single-use invite code made by the team's owner or an admin. From
//! then on a chat in the team adds it by a roster entry signed by the chat's owner or an admin (or by someone whose
//! team role lets them add people to other people's chats). The machine key is the stable identity
//! ([`crate::id::MACHINE_KEY_LABEL`]); there is no authorization per chat.
//!
//! Team roles sit on top of the chat roles of [`crate::roster`]:
//! - Owner: everything (exactly one; moves only by transfer);
//! - Admin: manages members (invite, remove, roles; an admin may remove another admin), adds people to any chat and
//!   removes people and agents from any chat, renames the team and sets its defaults;
//! - Technical staff: adds people to other people's chats and sees the list of chats, nothing more;
//! - Member: creates chats and fully controls their own chats (there they are the chat owner), invites team members
//!   into them, and sees what they are given.
//!
//! In every chat the chat owner still cannot be removed, anyone else can leave, and only the chat owner deletes the
//! chat or transfers it. The team matrix is [`team_permitted`]; [`chat_permitted`] combines it with the chat matrix.
//!
//! The team's state is a chain of entries. Each request is signed by the person who makes it; the team owner's
//! machine (the team host) checks it, orders it and countersigns it together with the hash of the entry before.
//! Every machine replays the chain from its first entry and reaches the same state, re-checking every request against
//! the roles at that point, so the team host can order and refuse requests but never forge one. A person's place moves
//! to another of their own computers by [`TeamOp::MoveHost`]; the owner's takes the team host with it.
use crate::consent::{Consent, ConsentError};
use crate::id::{hex, sha256_hex, unhex, verify, Identity, KeyId};
use crate::roster::{invite_hash, permitted, Action, Denied, Role};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamRole {
    Owner,
    Admin,
    /// "TS": adds people to other people's chats; fewer powers than an admin.
    TechnicalStaff,
    Member,
}

impl TeamRole {
    pub const ALL: [TeamRole; 4] = [
        TeamRole::Owner,
        TeamRole::Admin,
        TeamRole::TechnicalStaff,
        TeamRole::Member,
    ];
}

/// What an actor wants to do at team level, for the matrix. Targets are named by their role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TeamAction {
    /// Make an enrollment invite that grants this role.
    Invite(TeamRole),
    /// Remove a person with this role from the team.
    Remove(TeamRole),
    /// Change the role of a person who has this role.
    SetRole(TeamRole),
    Leave,
    Transfer,
    Rename,
    /// The team's defaults for new chats (history for new members).
    SetDefaults,
    Delete,
    /// Start a chat in the team (its owner is the person who starts it).
    CreateChat,
    /// Add a team member to a chat someone else owns.
    AddToOthersChat,
    /// Remove a person (never the chat owner) from a chat someone else owns.
    RemoveFromOthersChat,
    /// Remove someone else's agent from, or change a person's access in, a chat someone else owns.
    ManageOthersChat,
    /// See the list of the team's chats (titles and owners, not their contents).
    SeeAllChats,
}

impl TeamAction {
    /// Every action, each role target included, so a test can walk the whole matrix.
    pub fn all() -> Vec<TeamAction> {
        let mut v: Vec<TeamAction> = TeamRole::ALL.map(TeamAction::Invite).to_vec();
        v.extend(TeamRole::ALL.map(TeamAction::Remove));
        v.extend(TeamRole::ALL.map(TeamAction::SetRole));
        v.extend([
            TeamAction::Leave,
            TeamAction::Transfer,
            TeamAction::Rename,
            TeamAction::SetDefaults,
            TeamAction::Delete,
            TeamAction::CreateChat,
            TeamAction::AddToOthersChat,
            TeamAction::RemoveFromOthersChat,
            TeamAction::ManageOthersChat,
            TeamAction::SeeAllChats,
        ]);
        v
    }
}

/// The team roles matrix. `Ok` means the actor's team role may do it; the reason otherwise.
pub fn team_permitted(actor: TeamRole, action: TeamAction) -> Result<(), Denied> {
    use TeamAction::*;
    use TeamRole::*;
    let ok = match action {
        // Ownership moves only by transfer.
        Invite(Owner) => return Err(Denied::BadRequest),
        Remove(Owner) | SetRole(Owner) => return Err(Denied::OwnerIsPermanent),
        Leave if actor == Owner => return Err(Denied::OwnerIsPermanent),
        Leave | CreateChat => true,
        Invite(_) | Remove(_) | SetRole(_) | Rename | SetDefaults => matches!(actor, Owner | Admin),
        RemoveFromOthersChat | ManageOthersChat => matches!(actor, Owner | Admin),
        AddToOthersChat | SeeAllChats => matches!(actor, Owner | Admin | TechnicalStaff),
        Transfer | Delete => actor == Owner,
    };
    if ok {
        Ok(())
    } else {
        Err(Denied::Forbidden)
    }
}

/// May someone with chat role `chat` (`None`: not in the chat) and team role `team` (`None`: not in the chat's team,
/// or a chat outside any team) do `action` in a chat? A team role only adds powers in other people's chats, and only
/// these: adding a person (owner, admin, technical staff), removing a person other than the chat owner, removing
/// someone else's agent and changing someone's access (owner, admin). The chat owner stays, whoever asks.
pub fn chat_permitted(
    chat: Option<Role>,
    team: Option<TeamRole>,
    action: Action,
) -> Result<(), Denied> {
    if matches!(
        action,
        Action::RemovePerson(Role::Owner) | Action::SetRole(Role::Owner)
    ) {
        return Err(Denied::OwnerIsPermanent);
    }
    let by_chat = match chat {
        Some(r) => permitted(r, action),
        None => Err(Denied::NotAMember),
    };
    if by_chat.is_ok() || by_chat == Err(Denied::OwnerIsPermanent) {
        return by_chat;
    }
    let need = match action {
        Action::Admit => Some(TeamAction::AddToOthersChat),
        Action::RemovePerson(_) => Some(TeamAction::RemoveFromOthersChat),
        Action::RemoveOthersAgent | Action::SetAccess => Some(TeamAction::ManageOthersChat),
        _ => None,
    };
    match (team, need) {
        (Some(t), Some(n)) if team_permitted(t, n).is_ok() => Ok(()),
        _ => by_chat,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPerson {
    pub id: String,
    pub name: String,
    /// The machine key enrolled for this person: the one authorization, valid in every chat of the team.
    pub key: KeyId,
    pub role: TeamRole,
    pub enrolled_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamBot {
    pub id: String,
    pub owner_id: String,
    pub assigned: bool,
}

/// What a new chat in the team starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamDefaults {
    /// New members of a chat see its history from before they joined (yes by default).
    pub history: bool,
}

impl Default for TeamDefaults {
    fn default() -> TeamDefaults {
        TeamDefaults { history: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TeamInvite {
    hash: String,
    by: String,
    role: TeamRole,
    expires_at: i64,
    used: bool,
}

/// Most people in a team, and open enrollment invites.
pub const MAX_TEAM: usize = 256;
pub const MAX_TEAM_INVITES: usize = 64;
/// How long after someone's place moves to another of their computers the team still keeps the key it left
/// ([`Team::moved`]): the hand-over, by the chain's clock.
pub const HAND_OVER_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Most keys [`Team::moved`] keeps, the newest.
pub const MAX_MOVED: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub people: Vec<TeamPerson>,
    pub epoch: u64,
    pub deleted: bool,
    /// Keys that left or were removed: they come back only with a new invite.
    #[serde(default)]
    pub removed: Vec<KeyId>,
    #[serde(default)]
    pub defaults: TeamDefaults,
    /// Bots on the team. Empty on chains written before this field existed.
    #[serde(default)]
    pub bots: Vec<TeamBot>,
    /// Hashes of open enrollment invites (rebuilt by replaying the chain; not part of the shown state).
    #[serde(skip)]
    invites: Vec<TeamInvite>,
    /// When the team host last moved to another of the owner's computers ([`TeamOp::MoveHost`] by the owner), by the
    /// chain's clock (rebuilt by replaying the chain; not part of the shown state).
    #[serde(skip)]
    pub host_moved_at: Option<i64>,
    /// The keys people's places moved from ([`TeamOp::MoveHost`]), each with its person's id and when, by the chain's
    /// clock: those of the [`HAND_OVER_MS`] before the newest move, at most [`MAX_MOVED`] (rebuilt by replaying the
    /// chain; not part of the shown state).
    #[serde(skip)]
    pub moved: Vec<(KeyId, String, i64)>,
}

/// A request to change the team. The actor is always the person whose machine key signed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TeamOp {
    /// Only the chain's first entry: the team and its owner.
    Create {
        name: String,
        owner_id: String,
        owner_name: String,
    },
    /// A single-use enrollment invite granting `role`; only the hash of the code is kept.
    Invite {
        code_hash: String,
        expires_at: i64,
        role: TeamRole,
    },
    /// Enroll this machine with an invite code: the one authorization of this machine for the team.
    Enroll {
        id: String,
        name: String,
        code: String,
    },
    Remove {
        member_id: String,
    },
    Leave,
    /// `owner` is refused: use `Transfer`.
    SetRole {
        member_id: String,
        role: TeamRole,
    },
    Transfer {
        to: String,
    },
    /// The signer's place moves to another of their own computers (the host they picked): `key` speaks for them in the
    /// team from now on, and the old key for nobody. When the owner moves, the team host moves with them: the entries
    /// after this one are countersigned by `key`. Never onto a key someone in the team has, nor one removed from it.
    MoveHost {
        key: KeyId,
    },
    Rename {
        name: String,
    },
    SetDefaults {
        defaults: TeamDefaults,
    },
    Delete,
    /// The actor becomes this bot's owner.
    AddBot {
        bot_id: String,
    },
    /// Team owner only; `to` must be a team member. Sets assigned and owner.
    ReassignBot {
        bot_id: String,
        to: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum TeamChange {
    Created {
        owner: String,
    },
    Invited {
        by: String,
        role: TeamRole,
    },
    Enrolled {
        id: String,
        role: TeamRole,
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
        role: TeamRole,
    },
    OwnerTransferred {
        from: String,
        to: String,
    },
    /// Person `id`'s place moved to their computer `key` ([`TeamOp::MoveHost`]).
    HostMoved {
        id: String,
        key: KeyId,
    },
    Renamed {
        name: String,
    },
    DefaultsSet {
        defaults: TeamDefaults,
    },
    Deleted,
    BotsOrphaned {
        from: String,
        to: String,
        bots: Vec<String>,
    },
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
}

/// The rule replay holds every stored name to. It stays as it was, so a chain an older build wrote still loads.
fn valid_name(name: &str) -> bool {
    let t = name.trim();
    !t.is_empty() && t.len() <= 80 && !t.chars().any(char::is_control)
}

/// A name written today: the chat roster's plain line as well (no invisible or direction character, 932), so a
/// team member's name is never refused later when it is copied into a chat invitation.
fn new_name(name: &str) -> bool {
    valid_name(name) && crate::social::plain_line(name, 80)
}

/// Every name `op` would write passes [`new_name`]. Asked where an entry is made (`create`, `append`), never on replay.
fn new_names(op: &TeamOp) -> bool {
    match op {
        TeamOp::Create {
            name, owner_name, ..
        } => new_name(name) && new_name(owner_name),
        TeamOp::Enroll { name, .. } | TeamOp::Rename { name } => new_name(name),
        _ => true,
    }
}

impl Team {
    pub fn new(
        id: &str,
        name: &str,
        owner_id: &str,
        owner_name: &str,
        key: KeyId,
        now: i64,
    ) -> Team {
        Team {
            id: id.into(),
            name: name.trim().into(),
            people: vec![TeamPerson {
                id: owner_id.into(),
                name: owner_name.trim().into(),
                key,
                role: TeamRole::Owner,
                enrolled_at: now,
            }],
            epoch: 0,
            deleted: false,
            removed: vec![],
            defaults: TeamDefaults::default(),
            bots: vec![],
            invites: vec![],
            host_moved_at: None,
            moved: vec![],
        }
    }

    pub fn owner(&self) -> Option<&TeamPerson> {
        self.people.iter().find(|p| p.role == TeamRole::Owner)
    }

    pub fn person(&self, id: &str) -> Option<&TeamPerson> {
        self.people.iter().find(|p| p.id == id)
    }

    pub fn person_by_key(&self, key: &KeyId) -> Option<&TeamPerson> {
        self.people.iter().find(|p| &p.key == key)
    }

    /// The team role of `key`, if that machine is enrolled.
    pub fn role_of(&self, key: &KeyId) -> Option<TeamRole> {
        self.person_by_key(key).map(|p| p.role)
    }

    pub fn open_invites(&self) -> usize {
        self.invites.iter().filter(|i| !i.used).count()
    }

    /// Whether `code_hash` (`invite_hash(&code.team_secret())`) was already recorded on this team's chain.
    pub fn has_invite_hash(&self, code_hash: &str) -> bool {
        self.invites.iter().any(|i| i.hash == code_hash)
    }

    fn person_mut(&mut self, id: &str) -> &mut TeamPerson {
        self.people
            .iter_mut()
            .find(|p| p.id == id)
            .expect("caller checked the person exists")
    }

    /// Apply one request signed by `actor`. Nothing changes on `Err`.
    pub fn apply(
        &mut self,
        actor: &KeyId,
        op: &TeamOp,
        now: i64,
    ) -> Result<Vec<TeamChange>, Denied> {
        if self.deleted {
            return Err(Denied::TeamDeleted);
        }
        if let TeamOp::Enroll { id, name, code } = op {
            return self.enroll(actor, id, name, code, now);
        }
        let me = self
            .person_by_key(actor)
            .ok_or(Denied::NotATeamMember)?
            .clone();
        let changes = match op {
            TeamOp::Create { .. } => return Err(Denied::BadRequest),
            TeamOp::Enroll { .. } => unreachable!("handled above"),
            TeamOp::Invite {
                code_hash,
                expires_at,
                role,
            } => {
                team_permitted(me.role, TeamAction::Invite(*role))?;
                let hex_ok = code_hash.len() == 64
                    && code_hash
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
                if !hex_ok
                    || *expires_at <= now
                    || self.open_invites() >= MAX_TEAM_INVITES
                    || self.invites.iter().any(|i| &i.hash == code_hash)
                {
                    return Err(Denied::BadRequest);
                }
                self.invites.push(TeamInvite {
                    hash: code_hash.clone(),
                    by: me.id.clone(),
                    role: *role,
                    expires_at: *expires_at,
                    used: false,
                });
                vec![TeamChange::Invited {
                    by: me.id,
                    role: *role,
                }]
            }
            TeamOp::Remove { member_id } | TeamOp::SetRole { member_id, .. }
                if self.person(member_id).is_none() =>
            {
                return Err(Denied::UnknownMember)
            }
            TeamOp::Remove { member_id } if *member_id == me.id => self.leave(&me)?,
            TeamOp::Leave => self.leave(&me)?,
            TeamOp::Remove { member_id } => {
                let target = self.person(member_id).cloned().expect("checked above");
                team_permitted(me.role, TeamAction::Remove(target.role))?;
                self.people.retain(|p| p.id != target.id);
                self.removed.push(target.key);
                let mut out = vec![TeamChange::Removed {
                    id: target.id.clone(),
                    by: me.id,
                }];
                out.extend(self.orphan_bots(&target.id));
                out
            }
            TeamOp::SetRole { member_id, role } => {
                if *role == TeamRole::Owner {
                    return Err(Denied::BadRequest);
                }
                let target = self.person(member_id).cloned().expect("checked above");
                team_permitted(me.role, TeamAction::SetRole(target.role))?;
                self.person_mut(member_id).role = *role;
                vec![TeamChange::RoleSet {
                    id: member_id.clone(),
                    role: *role,
                }]
            }
            TeamOp::Transfer { to } => {
                team_permitted(me.role, TeamAction::Transfer)?;
                if to == &me.id {
                    return Err(Denied::BadRequest);
                }
                if self.person(to).is_none() {
                    return Err(Denied::UnknownMember);
                }
                self.person_mut(&me.id).role = TeamRole::Admin;
                self.person_mut(to).role = TeamRole::Owner;
                vec![TeamChange::OwnerTransferred {
                    from: me.id,
                    to: to.clone(),
                }]
            }
            TeamOp::MoveHost { key } => {
                if *key == me.key || self.removed.contains(key) {
                    return Err(Denied::BadRequest);
                }
                if self.person_by_key(key).is_some() {
                    return Err(Denied::AlreadyMember);
                }
                // Not a removal: the person stays, so the old key does not join `removed`.
                self.person_mut(&me.id).key = *key;
                if me.role == TeamRole::Owner {
                    self.host_moved_at = Some(now);
                }
                self.moved
                    .retain(|(_, _, at)| now < at.saturating_add(HAND_OVER_MS));
                if self.moved.len() >= MAX_MOVED {
                    self.moved.remove(0);
                }
                self.moved.push((me.key, me.id.clone(), now));
                vec![TeamChange::HostMoved {
                    id: me.id,
                    key: *key,
                }]
            }
            TeamOp::Rename { name } => {
                team_permitted(me.role, TeamAction::Rename)?;
                if !valid_name(name) {
                    return Err(Denied::BadRequest);
                }
                self.name = name.trim().into();
                vec![TeamChange::Renamed {
                    name: self.name.clone(),
                }]
            }
            TeamOp::SetDefaults { defaults } => {
                team_permitted(me.role, TeamAction::SetDefaults)?;
                self.defaults = *defaults;
                vec![TeamChange::DefaultsSet {
                    defaults: *defaults,
                }]
            }
            TeamOp::Delete => {
                team_permitted(me.role, TeamAction::Delete)?;
                self.deleted = true;
                self.invites.clear();
                vec![TeamChange::Deleted]
            }
            TeamOp::AddBot { bot_id } => {
                if !valid_id(bot_id) || self.bots.iter().any(|b| &b.id == bot_id) {
                    return Err(Denied::BadRequest);
                }
                self.bots.push(TeamBot {
                    id: bot_id.clone(),
                    owner_id: me.id.clone(),
                    assigned: true,
                });
                vec![]
            }
            TeamOp::ReassignBot { bot_id, to } => {
                if me.role != TeamRole::Owner {
                    return Err(Denied::Forbidden);
                }
                if self.person(to).is_none() {
                    return Err(Denied::UnknownMember);
                }
                let bot = self
                    .bots
                    .iter_mut()
                    .find(|b| &b.id == bot_id)
                    .ok_or(Denied::UnknownMember)?;
                bot.owner_id = to.clone();
                bot.assigned = true;
                vec![]
            }
        };
        if !matches!(op, TeamOp::Invite { .. }) {
            self.epoch += 1;
        }
        Ok(changes)
    }

    fn leave(&mut self, me: &TeamPerson) -> Result<Vec<TeamChange>, Denied> {
        team_permitted(me.role, TeamAction::Leave)?;
        self.people.retain(|p| p.id != me.id);
        self.removed.push(me.key);
        let mut out = vec![TeamChange::Left { id: me.id.clone() }];
        out.extend(self.orphan_bots(&me.id));
        Ok(out)
    }

    fn orphan_bots(&mut self, from: &str) -> Vec<TeamChange> {
        let Some(to) = self.owner().map(|o| o.id.clone()) else {
            return vec![];
        };
        let bots: Vec<String> = self
            .bots
            .iter()
            .filter(|b| b.owner_id == from)
            .map(|b| b.id.clone())
            .collect();
        if bots.is_empty() {
            return vec![];
        }
        for b in &mut self.bots {
            if b.owner_id == from {
                b.owner_id = to.clone();
                b.assigned = false;
            }
        }
        vec![TeamChange::BotsOrphaned {
            from: from.into(),
            to,
            bots,
        }]
    }

    fn enroll(
        &mut self,
        actor: &KeyId,
        id: &str,
        name: &str,
        code: &str,
        now: i64,
    ) -> Result<Vec<TeamChange>, Denied> {
        let hash = invite_hash(code);
        let pos = self
            .invites
            .iter()
            .position(|i| i.hash == hash)
            .ok_or(Denied::BadInvite)?;
        let inv = self.invites[pos].clone();
        if inv.used {
            return Err(Denied::InviteUsed);
        }
        if now >= inv.expires_at {
            return Err(Denied::InviteExpired);
        }
        // An invite dies with its maker's authority to grant that role.
        match self.person(&inv.by) {
            Some(p) if team_permitted(p.role, TeamAction::Invite(inv.role)).is_ok() => {}
            _ => return Err(Denied::BadInvite),
        }
        if !valid_id(id) || !valid_name(name) || self.people.len() >= MAX_TEAM {
            return Err(Denied::BadRequest);
        }
        if self.person(id).is_some() || self.person_by_key(actor).is_some() {
            return Err(Denied::AlreadyMember);
        }
        self.invites[pos].used = true;
        self.removed.retain(|k| k != actor);
        self.people.push(TeamPerson {
            id: id.into(),
            name: name.trim().into(),
            key: *actor,
            role: inv.role,
            enrolled_at: now,
        });
        self.epoch += 1;
        Ok(vec![TeamChange::Enrolled {
            id: id.into(),
            role: inv.role,
        }])
    }
}

pub(crate) const REQUEST_DOMAIN: &[u8] = b"seq-peer/v1/team-request\n";
const ENTRY_DOMAIN: &[u8] = b"seq-peer/v1/team-entry\n";

/// A signed blob: ed25519 by `key` over a domain string and the exact bytes of `body`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    pub key: KeyId,
    pub sig: String,
    pub body: String,
}

impl Signed {
    /// Sign `body` behind `domain` (each kind of record has its own domain string, so a signature never verifies as
    /// another kind).
    pub fn make(id: &Identity, domain: &[u8], body: String) -> Signed {
        let sig = hex(&id.sign(&[domain, body.as_bytes()].concat()));
        Signed {
            key: id.key(),
            sig,
            body,
        }
    }

    /// The signature by `key` over `domain` and `body` verifies.
    pub fn check(&self, domain: &[u8]) -> bool {
        let Some(sig) = unhex(&self.sig).and_then(|v| <[u8; 64]>::try_from(v).ok()) else {
            return false;
        };
        verify(&self.key, &[domain, self.body.as_bytes()].concat(), &sig)
    }
}

/// What a person signs to change the team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRequest {
    pub team: String,
    pub at: i64,
    pub op: TeamOp,
}

impl TeamRequest {
    /// The request `req` signs, when its signature verifies.
    pub fn open(req: &Signed) -> Option<TeamRequest> {
        req.check(REQUEST_DOMAIN)
            .then(|| crate::json_from_str(&req.body).ok())
            .flatten()
    }
}

/// What the team host countersigns: the request in its place in the chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamEntry {
    pub team: String,
    pub index: u64,
    /// Hash of the entry before (empty for the first).
    pub prev: String,
    /// The team host's clock when it appended the entry; replay uses it, so every machine decides the same.
    pub at: i64,
    pub request: Signed,
}

/// How old a team change request the team host still applies (a retry after a lost frame from an admin's machine).
pub const REQUEST_MAX_AGE_MS: i64 = 10 * 60_000;
/// How far ahead of the team host's clock a request may be.
pub const REQUEST_SKEW_MS: i64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamError {
    /// A request or entry whose signature does not verify.
    BadSignature,
    Malformed(String),
    WrongTeam,
    /// The entry is not the next one; `expected` is the next index.
    OutOfOrder {
        expected: u64,
    },
    /// The entry does not follow the entry before (wrong `prev`).
    BrokenChain,
    /// Only the team owner's machine appends to the chain.
    NotTheHost,
    /// A request older than [`REQUEST_MAX_AGE_MS`] (or ahead of the host's clock), or one already in the chain: a
    /// late retry must not undo a newer change.
    Stale,
    Denied(Denied),
    Consent(ConsentError),
}

fn entry_hash(body: &str) -> String {
    sha256_hex(&[b"seq-peer/v1/team-hash\n", body.as_bytes()])
}

/// A team's chain and the state it leads to.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamLog {
    team: Team,
    entries: Vec<Signed>,
    head: String,
}

impl TeamLog {
    /// Start a team on this machine (its person becomes the owner). Needs the risk notice acknowledged here.
    pub fn create(
        owner: &Identity,
        consent: &Consent,
        team_id: &str,
        name: &str,
        owner_id: &str,
        owner_name: &str,
        now: i64,
    ) -> Result<TeamLog, TeamError> {
        consent.check(&owner.key()).map_err(TeamError::Consent)?;
        let op = TeamOp::Create {
            name: name.into(),
            owner_id: owner_id.into(),
            owner_name: owner_name.into(),
        };
        if !valid_id(team_id) || !valid_id(owner_id) || !new_names(&op) {
            return Err(TeamError::Denied(Denied::BadRequest));
        }
        let request = TeamLog::request(owner, team_id, op, now);
        let entry = TeamEntry {
            team: team_id.into(),
            index: 0,
            prev: String::new(),
            at: now,
            request,
        };
        let body =
            crate::json_to_string(&entry).map_err(|e| TeamError::Malformed(e.to_string()))?;
        let signed = Signed::make(owner, ENTRY_DOMAIN, body);
        TeamLog::from_entries(&[signed])
    }

    /// A request signed by `author` (send it to the team host).
    pub fn request(author: &Identity, team_id: &str, op: TeamOp, now: i64) -> Signed {
        let r = TeamRequest {
            team: team_id.into(),
            at: now,
            op,
        };
        Signed::make(
            author,
            REQUEST_DOMAIN,
            crate::json_to_string(&r).unwrap_or_default(),
        )
    }

    /// The one authorization of this machine for the team: an enrollment with the invite code. Needs the risk
    /// notice acknowledged on this machine (joining a team means people there can use this person's agents).
    pub fn enroll_request(
        joiner: &Identity,
        consent: &Consent,
        team_id: &str,
        id: &str,
        name: &str,
        code: &str,
        now: i64,
    ) -> Result<Signed, TeamError> {
        consent.check(&joiner.key()).map_err(TeamError::Consent)?;
        let op = TeamOp::Enroll {
            id: id.into(),
            // The name the joiner's card carries, which the maker checks this against.
            name: crate::codes::card_name(name),
            code: code.into(),
        };
        Ok(TeamLog::request(joiner, team_id, op, now))
    }

    pub fn team(&self) -> &Team {
        &self.team
    }

    pub fn entries(&self) -> &[Signed] {
        &self.entries
    }

    /// Hash of the newest entry.
    pub fn head(&self) -> &str {
        &self.head
    }

    fn open_request(&self, req: &Signed) -> Result<TeamRequest, TeamError> {
        if !req.check(REQUEST_DOMAIN) {
            return Err(TeamError::BadSignature);
        }
        let r: TeamRequest =
            crate::json_from_str(&req.body).map_err(|e| TeamError::Malformed(e.to_string()))?;
        if r.team != self.team.id {
            return Err(TeamError::WrongTeam);
        }
        if matches!(r.op, TeamOp::Create { .. }) {
            return Err(TeamError::Denied(Denied::BadRequest));
        }
        Ok(r)
    }

    /// On the team host (the team owner's machine): check a request, append it and countersign it.
    pub fn append(
        &mut self,
        host: &Identity,
        req: &Signed,
        now: i64,
    ) -> Result<(Signed, Vec<TeamChange>), TeamError> {
        if self.team.owner().map(|o| o.key) != Some(host.key()) {
            return Err(TeamError::NotTheHost);
        }
        let r = self.open_request(req)?;
        if !new_names(&r.op) {
            return Err(TeamError::Denied(Denied::BadRequest));
        }
        // An enrollment waits for the owner's yes, so only other changes are held to the request's age.
        let enroll = matches!(r.op, TeamOp::Enroll { .. });
        if !enroll && (r.at < now - REQUEST_MAX_AGE_MS || r.at > now + REQUEST_SKEW_MS) {
            return Err(TeamError::Stale);
        }
        let seen = self.entries.iter().any(|e| {
            crate::json_from_str::<TeamEntry>(&e.body).is_ok_and(|x| x.request.sig == req.sig)
        });
        if seen {
            return Err(TeamError::Stale);
        }
        let mut next = self.team.clone();
        let changes = next
            .apply(&req.key, &r.op, now)
            .map_err(TeamError::Denied)?;
        let entry = TeamEntry {
            team: self.team.id.clone(),
            index: self.entries.len() as u64,
            prev: self.head.clone(),
            at: now,
            request: req.clone(),
        };
        let body =
            crate::json_to_string(&entry).map_err(|e| TeamError::Malformed(e.to_string()))?;
        let signed = Signed::make(host, ENTRY_DOMAIN, body);
        self.head = entry_hash(&signed.body);
        self.entries.push(signed.clone());
        self.team = next;
        Ok((signed, changes))
    }

    /// On any machine: verify the next entry of the chain and apply it. Nothing changes on `Err`.
    pub fn accept(&mut self, e: &Signed) -> Result<Vec<TeamChange>, TeamError> {
        if !e.check(ENTRY_DOMAIN) {
            return Err(TeamError::BadSignature);
        }
        let entry: TeamEntry =
            crate::json_from_str(&e.body).map_err(|x| TeamError::Malformed(x.to_string()))?;
        if entry.team != self.team.id {
            return Err(TeamError::WrongTeam);
        }
        let expected = self.entries.len() as u64;
        if entry.index != expected {
            return Err(TeamError::OutOfOrder { expected });
        }
        if entry.prev != self.head {
            return Err(TeamError::BrokenChain);
        }
        // Only the owner of the team as it stands before this entry orders it.
        if self.team.owner().map(|o| o.key) != Some(e.key) {
            return Err(TeamError::NotTheHost);
        }
        let r = self.open_request(&entry.request)?;
        let mut next = self.team.clone();
        let changes = next
            .apply(&entry.request.key, &r.op, entry.at)
            .map_err(TeamError::Denied)?;
        self.head = entry_hash(&e.body);
        self.entries.push(e.clone());
        self.team = next;
        Ok(changes)
    }

    /// Rebuild a team from its whole chain, checking every entry.
    pub fn from_entries(entries: &[Signed]) -> Result<TeamLog, TeamError> {
        let first = entries
            .first()
            .ok_or_else(|| TeamError::Malformed("empty chain".into()))?;
        if !first.check(ENTRY_DOMAIN) {
            return Err(TeamError::BadSignature);
        }
        let entry: TeamEntry =
            crate::json_from_str(&first.body).map_err(|x| TeamError::Malformed(x.to_string()))?;
        if entry.index != 0 || !entry.prev.is_empty() {
            return Err(TeamError::OutOfOrder { expected: 0 });
        }
        if !entry.request.check(REQUEST_DOMAIN) || entry.request.key != first.key {
            return Err(TeamError::BadSignature);
        }
        let r: TeamRequest = crate::json_from_str(&entry.request.body)
            .map_err(|x| TeamError::Malformed(x.to_string()))?;
        let TeamOp::Create {
            name,
            owner_id,
            owner_name,
        } = r.op
        else {
            return Err(TeamError::Malformed(
                "the first entry creates the team".into(),
            ));
        };
        if r.team != entry.team || !valid_id(&entry.team) || !valid_id(&owner_id) {
            return Err(TeamError::WrongTeam);
        }
        let team = Team::new(
            &entry.team,
            &name,
            &owner_id,
            &owner_name,
            first.key,
            entry.at,
        );
        let mut log = TeamLog {
            team,
            entries: vec![first.clone()],
            head: entry_hash(&first.body),
        };
        for e in &entries[1..] {
            log.accept(e)?;
        }
        Ok(log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_host_appends_and_a_replica_replays_to_the_same_state() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        let inv = TeamLog::request(
            &alex,
            "acme",
            TeamOp::Invite {
                code_hash: invite_hash("code-1"),
                expires_at: 100,
                role: TeamRole::Member,
            },
            2,
        );
        log.append(&alex, &inv, 2).unwrap();
        let enroll = TeamLog::enroll_request(
            &ana,
            &Consent::acknowledge(&ana, 3),
            "acme",
            "ana",
            "Ana",
            "code-1",
            3,
        )
        .unwrap();
        let (_, ch) = log.append(&alex, &enroll, 3).unwrap();
        assert_eq!(
            ch,
            vec![TeamChange::Enrolled {
                id: "ana".into(),
                role: TeamRole::Member
            }]
        );
        let copy = TeamLog::from_entries(log.entries()).unwrap();
        assert_eq!(copy.team(), log.team());
        assert_eq!(copy.head(), log.head());
        assert_eq!(copy.team().role_of(&ana.key()), Some(TeamRole::Member));
        // Only the team owner's machine appends.
        let r = TeamLog::request(&ana, "acme", TeamOp::Leave, 4);
        assert_eq!(
            log.clone().append(&ana, &r, 4).err(),
            Some(TeamError::NotTheHost)
        );
    }

    #[test]
    fn an_admins_request_is_applied_once_and_never_late() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        let inv = TeamOp::Invite {
            code_hash: invite_hash("code-1"),
            expires_at: 100,
            role: TeamRole::Admin,
        };
        log.append(&alex, &TeamLog::request(&alex, "acme", inv, 2), 2)
            .unwrap();
        let enroll = TeamLog::enroll_request(
            &ana,
            &Consent::acknowledge(&ana, 3),
            "acme",
            "ana",
            "Ana",
            "code-1",
            3,
        )
        .unwrap();
        log.append(&alex, &enroll, 3).unwrap();
        // Ana, an admin, renames the team from her machine; the owner's machine appends her signed request.
        let now = 10 * 60_000;
        let rename = |name: &str, at: i64| {
            TeamLog::request(&ana, "acme", TeamOp::Rename { name: name.into() }, at)
        };
        let r = rename("Acme Inc", now);
        log.append(&alex, &r, now).unwrap();
        assert_eq!(log.team().name, "Acme Inc");
        // The same request again (a retry after a lost frame) changes nothing.
        assert_eq!(
            log.clone().append(&alex, &r, now + 1).err(),
            Some(TeamError::Stale)
        );
        // A request older than the window, or from ahead of the host's clock, is refused.
        let old = rename("Old", now - REQUEST_MAX_AGE_MS - 1);
        assert_eq!(
            log.clone().append(&alex, &old, now).err(),
            Some(TeamError::Stale)
        );
        let ahead = rename("Ahead", now + REQUEST_SKEW_MS + 1);
        assert_eq!(
            log.clone().append(&alex, &ahead, now).err(),
            Some(TeamError::Stale)
        );
        // Inside the window it applies.
        let late = rename("Late", now - REQUEST_MAX_AGE_MS);
        log.append(&alex, &late, now).unwrap();
        assert_eq!(log.team().name, "Late");
    }

    #[test]
    fn a_chain_that_was_changed_reordered_or_forged_is_refused() {
        let alex = Identity::from_seed(&[1; 32]);
        let eve = Identity::from_seed(&[9; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        for (i, code) in ["a", "b"].iter().enumerate() {
            let r = TeamLog::request(
                &alex,
                "acme",
                TeamOp::Invite {
                    code_hash: invite_hash(code),
                    expires_at: 100,
                    role: TeamRole::Member,
                },
                2 + i as i64,
            );
            log.append(&alex, &r, 2 + i as i64).unwrap();
        }
        let e = log.entries().to_vec();
        assert!(TeamLog::from_entries(&e).is_ok(), "positive control");
        let swapped = vec![e[0].clone(), e[2].clone(), e[1].clone()];
        assert_eq!(
            TeamLog::from_entries(&swapped).err(),
            Some(TeamError::OutOfOrder { expected: 1 })
        );
        let mut changed = e.clone();
        changed[1].body = changed[1].body.replace("\"at\":2", "\"at\":3");
        assert_eq!(
            TeamLog::from_entries(&changed).err(),
            Some(TeamError::BadSignature)
        );
        // Eve signs an entry of her own at the right place: she is not the team host.
        let mut copy = TeamLog::from_entries(&e[..2]).unwrap();
        let body: TeamEntry = crate::json_from_str(&e[2].body).unwrap();
        let forged = Signed::make(&eve, ENTRY_DOMAIN, crate::json_to_string(&body).unwrap());
        assert_eq!(copy.accept(&forged).err(), Some(TeamError::NotTheHost));
        // A request Eve signed, ordered by the real host, is still checked against the roles: she is not a member.
        let r = TeamLog::request(
            &eve,
            "acme",
            TeamOp::Rename {
                name: "Mine".into(),
            },
            5,
        );
        assert_eq!(
            log.append(&alex, &r, 5).err(),
            Some(TeamError::Denied(Denied::NotATeamMember))
        );
        let other = TeamLog::request(&alex, "other", TeamOp::Leave, 5);
        assert_eq!(
            log.append(&alex, &other, 5).err(),
            Some(TeamError::WrongTeam)
        );
    }

    #[test]
    fn a_fork_of_the_chain_is_refused() {
        let alex = Identity::from_seed(&[1; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let base = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        let rename =
            |n: &str, at| TeamLog::request(&alex, "acme", TeamOp::Rename { name: n.into() }, at);
        // The host signs two different entries at index 1 (a fork), then builds on the second.
        let mut a = base.clone();
        a.append(&alex, &rename("A", 2), 2).unwrap();
        let mut b = base.clone();
        b.append(&alex, &rename("B", 2), 2).unwrap();
        b.append(&alex, &rename("B2", 3), 3).unwrap();
        // A replica that has A cannot take B's next entry: it does not follow A.
        let mut replica = TeamLog::from_entries(a.entries()).unwrap();
        assert_eq!(
            replica.accept(&b.entries()[2]).err(),
            Some(TeamError::BrokenChain)
        );
        assert_eq!(replica.team().name, "A");
        // Positive control: B's own replica takes it.
        let mut on_b = TeamLog::from_entries(&b.entries()[..2]).unwrap();
        assert!(on_b.accept(&b.entries()[2]).is_ok());
    }

    #[test]
    fn creating_or_enrolling_needs_the_risk_notice_on_that_machine() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let not_mine = Consent::acknowledge(&ana, 1);
        assert_eq!(
            TeamLog::create(&alex, &not_mine, "acme", "Acme", "alex", "Alex", 1).err(),
            Some(TeamError::Consent(ConsentError::OtherMachine))
        );
        assert_eq!(
            TeamLog::enroll_request(
                &ana,
                &Consent::acknowledge(&alex, 1),
                "acme",
                "ana",
                "Ana",
                "c",
                1
            )
            .err(),
            Some(TeamError::Consent(ConsentError::OtherMachine))
        );
    }

    fn enroll_member(
        log: &mut TeamLog,
        host: &Identity,
        joiner: &Identity,
        id: &str,
        name: &str,
        code: &str,
        at: i64,
    ) {
        let inv = TeamLog::request(
            host,
            "acme",
            TeamOp::Invite {
                code_hash: invite_hash(code),
                expires_at: at + 100,
                role: TeamRole::Member,
            },
            at,
        );
        log.append(host, &inv, at).unwrap();
        let enroll = TeamLog::enroll_request(
            joiner,
            &Consent::acknowledge(joiner, at + 1),
            "acme",
            id,
            name,
            code,
            at + 1,
        )
        .unwrap();
        log.append(host, &enroll, at + 1).unwrap();
    }

    fn invite(log: &mut TeamLog, host: &Identity, code: &str, at: i64) {
        let inv = TeamLog::request(
            host,
            "acme",
            TeamOp::Invite {
                code_hash: invite_hash(code),
                expires_at: at + 100,
                role: TeamRole::Member,
            },
            at,
        );
        log.append(host, &inv, at).unwrap();
    }

    fn enroll_req(joiner: &Identity, id: &str, name: &str, code: &str, at: i64) -> Signed {
        let c = Consent::acknowledge(joiner, at);
        TeamLog::enroll_request(joiner, &c, "acme", id, name, code, at).unwrap()
    }

    #[test]
    fn a_new_name_with_a_direction_or_invisible_character_is_refused_at_the_team_roster() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        invite(&mut log, &alex, "code-1", 2);
        let before = log.clone();
        for bad in ["x\u{202E}gnp.exe", "A\u{200B}na", "An\u{2066}a"] {
            let req = enroll_req(&ana, "ana", bad, "code-1", 3);
            assert_eq!(
                log.append(&alex, &req, 3).err(),
                Some(TeamError::Denied(Denied::BadRequest)),
                "{bad:?}"
            );
            let rename = TeamLog::request(&alex, "acme", TeamOp::Rename { name: bad.into() }, 3);
            assert_eq!(
                log.append(&alex, &rename, 3).err(),
                Some(TeamError::Denied(Denied::BadRequest)),
                "{bad:?}"
            );
            for (team, owner) in [(bad, "Alex"), ("Acme", bad)] {
                assert_eq!(
                    TeamLog::create(&alex, &c, "acme", team, "alex", owner, 1).err(),
                    Some(TeamError::Denied(Denied::BadRequest)),
                    "{bad:?}"
                );
            }
        }
        // Nothing was appended and the invite is still unused.
        assert_eq!(log, before);
    }

    #[test]
    fn a_name_with_an_accented_letter_and_an_emoji_joins_the_team() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        invite(&mut log, &alex, "code-1", 2);
        let req = enroll_req(&ana, "ana", "Zo\u{e9} \u{1F600}", "code-1", 3);
        log.append(&alex, &req, 3).unwrap();
        assert_eq!(log.team().person("ana").unwrap().name, "Zo\u{e9} \u{1F600}");
        assert_eq!(TeamLog::from_entries(log.entries()).unwrap(), log);
    }

    #[test]
    fn a_stored_chain_with_an_older_now_refused_name_still_loads() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        invite(&mut log, &alex, "code-1", 2);
        // What an older build's host countersigned: the entry is built by hand, past today's `append`.
        let old = "x\u{202E}gnp.exe";
        let entry = TeamEntry {
            team: "acme".into(),
            index: log.entries().len() as u64,
            prev: log.head().into(),
            at: 3,
            request: enroll_req(&ana, "ana", old, "code-1", 3),
        };
        let signed = Signed::make(&alex, ENTRY_DOMAIN, crate::json_to_string(&entry).unwrap());
        let mut chain = log.entries().to_vec();
        chain.push(signed.clone());
        log.accept(&signed).unwrap();
        let loaded = TeamLog::from_entries(&chain).unwrap();
        assert_eq!(loaded, log);
        assert_eq!(loaded.team().person("ana").unwrap().name, old);
        // The loaded team goes on working: its host still appends.
        let leave = TeamLog::request(&ana, "acme", TeamOp::Leave, 4);
        let mut loaded = loaded;
        loaded.append(&alex, &leave, 4).unwrap();
    }

    #[test]
    fn a_departing_members_bots_go_to_the_owner_unassigned_and_replay_the_same() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        for (bot, at) in [("bot-a", 4), ("bot-b", 5)] {
            let r = TeamLog::request(&ana, "acme", TeamOp::AddBot { bot_id: bot.into() }, at);
            log.append(&alex, &r, at).unwrap();
        }
        let leave = TeamLog::request(&ana, "acme", TeamOp::Leave, 6);
        let (_, ch) = log.append(&alex, &leave, 6).unwrap();
        assert_eq!(
            ch,
            vec![
                TeamChange::Left { id: "ana".into() },
                TeamChange::BotsOrphaned {
                    from: "ana".into(),
                    to: "alex".into(),
                    bots: vec!["bot-a".into(), "bot-b".into()],
                },
            ]
        );
        assert_eq!(
            log.team().bots,
            vec![
                TeamBot {
                    id: "bot-a".into(),
                    owner_id: "alex".into(),
                    assigned: false,
                },
                TeamBot {
                    id: "bot-b".into(),
                    owner_id: "alex".into(),
                    assigned: false,
                },
            ]
        );
        let a = TeamLog::from_entries(log.entries()).unwrap();
        let b = TeamLog::from_entries(log.entries()).unwrap();
        assert_eq!(a.team(), b.team());
        assert_eq!(a.team(), log.team());
        assert_eq!(a.head(), b.head());
    }

    #[test]
    fn only_the_owner_reassigns_an_orphaned_bot() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let rae = Identity::from_seed(&[3; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        enroll_member(&mut log, &alex, &rae, "rae", "Rae", "code-2", 4);
        let add = TeamLog::request(
            &ana,
            "acme",
            TeamOp::AddBot {
                bot_id: "bot-a".into(),
            },
            6,
        );
        log.append(&alex, &add, 6).unwrap();
        let as_owner = TeamLog::request(
            &ana,
            "acme",
            TeamOp::ReassignBot {
                bot_id: "bot-a".into(),
                to: "rae".into(),
            },
            7,
        );
        assert_eq!(
            log.append(&alex, &as_owner, 7).err(),
            Some(TeamError::Denied(Denied::Forbidden))
        );
        let leave = TeamLog::request(&ana, "acme", TeamOp::Leave, 8);
        log.append(&alex, &leave, 8).unwrap();
        let steal = TeamLog::request(
            &rae,
            "acme",
            TeamOp::ReassignBot {
                bot_id: "bot-a".into(),
                to: "rae".into(),
            },
            9,
        );
        assert_eq!(
            log.append(&alex, &steal, 9).err(),
            Some(TeamError::Denied(Denied::Forbidden))
        );
        let give = TeamLog::request(
            &alex,
            "acme",
            TeamOp::ReassignBot {
                bot_id: "bot-a".into(),
                to: "rae".into(),
            },
            9,
        );
        log.append(&alex, &give, 9).unwrap();
        assert_eq!(
            log.team().bots,
            vec![TeamBot {
                id: "bot-a".into(),
                owner_id: "rae".into(),
                assigned: true,
            }]
        );
        let outsider = TeamLog::request(
            &alex,
            "acme",
            TeamOp::ReassignBot {
                bot_id: "bot-a".into(),
                to: "eve".into(),
            },
            9,
        );
        assert_eq!(
            log.append(&alex, &outsider, 9).err(),
            Some(TeamError::Denied(Denied::UnknownMember))
        );
        let missing = TeamLog::request(
            &alex,
            "acme",
            TeamOp::ReassignBot {
                bot_id: "no-such".into(),
                to: "rae".into(),
            },
            10,
        );
        assert_eq!(
            log.append(&alex, &missing, 10).err(),
            Some(TeamError::Denied(Denied::UnknownMember))
        );
    }

    #[test]
    fn a_removed_members_bots_orphan_the_same_way() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        let add = TeamLog::request(
            &ana,
            "acme",
            TeamOp::AddBot {
                bot_id: "bot-a".into(),
            },
            4,
        );
        log.append(&alex, &add, 4).unwrap();
        let rm = TeamLog::request(
            &alex,
            "acme",
            TeamOp::Remove {
                member_id: "ana".into(),
            },
            5,
        );
        let (_, ch) = log.append(&alex, &rm, 5).unwrap();
        assert_eq!(
            ch,
            vec![
                TeamChange::Removed {
                    id: "ana".into(),
                    by: "alex".into(),
                },
                TeamChange::BotsOrphaned {
                    from: "ana".into(),
                    to: "alex".into(),
                    bots: vec!["bot-a".into()],
                },
            ]
        );
        assert_eq!(
            log.team().bots,
            vec![TeamBot {
                id: "bot-a".into(),
                owner_id: "alex".into(),
                assigned: false,
            }]
        );
        let copy = TeamLog::from_entries(log.entries()).unwrap();
        assert_eq!(copy.team(), log.team());
    }

    #[test]
    fn a_place_moves_to_another_computer_and_the_team_host_moves_with_the_owner() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let rae = Identity::from_seed(&[3; 32]);
        let (alex2, ana2) = (
            Identity::from_seed(&[11; 32]),
            Identity::from_seed(&[12; 32]),
        );
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        enroll_member(&mut log, &alex, &rae, "rae", "Rae", "code-2", 4);
        let rm = TeamOp::Remove {
            member_id: "rae".into(),
        };
        log.append(&alex, &TeamLog::request(&alex, "acme", rm, 6), 6)
            .unwrap();
        let move_to = |by: &Identity, to: &Identity, at| {
            TeamLog::request(by, "acme", TeamOp::MoveHost { key: to.key() }, at)
        };
        // Never onto a key someone in the team has, the key it has, or a key removed from the team.
        for (to, why) in [
            (&alex, Denied::AlreadyMember),
            (&ana, Denied::BadRequest),
            (&rae, Denied::BadRequest),
        ] {
            assert_eq!(
                log.clone().append(&alex, &move_to(&ana, to, 7), 7).err(),
                Some(TeamError::Denied(why))
            );
        }
        // A member's place moves: her new key is her, with her role, and her old key changes nothing.
        let (_, ch) = log.append(&alex, &move_to(&ana, &ana2, 7), 7).unwrap();
        assert_eq!(
            ch,
            vec![TeamChange::HostMoved {
                id: "ana".into(),
                key: ana2.key()
            }]
        );
        assert_eq!(log.team().role_of(&ana2.key()), Some(TeamRole::Member));
        assert_eq!(log.team().removed, vec![rae.key()], "nobody left the team");
        assert_eq!(log.team().host_moved_at, None, "the team host stays");
        let leave = |by: &Identity| TeamLog::request(by, "acme", TeamOp::Leave, 8);
        assert_eq!(
            log.clone().append(&alex, &leave(&ana), 8).err(),
            Some(TeamError::Denied(Denied::NotATeamMember))
        );
        // The owner moves: the move is the old host's last entry, the next ones are the new key's.
        log.append(&alex, &move_to(&alex, &alex2, 8), 8).unwrap();
        assert_eq!(log.team().host_moved_at, Some(8));
        assert_eq!(
            log.clone().append(&alex, &leave(&ana2), 9).err(),
            Some(TeamError::NotTheHost)
        );
        let mut replica = TeamLog::from_entries(log.entries()).unwrap();
        let entry = TeamEntry {
            team: "acme".into(),
            index: log.entries().len() as u64,
            prev: log.head().into(),
            at: 9,
            request: leave(&ana2),
        };
        let body = crate::json_to_string(&entry).unwrap();
        let by_old = Signed::make(&alex, ENTRY_DOMAIN, body.clone());
        assert_eq!(replica.accept(&by_old).err(), Some(TeamError::NotTheHost));
        replica
            .accept(&Signed::make(&alex2, ENTRY_DOMAIN, body))
            .unwrap();
        log.append(&alex2, &leave(&ana2), 9).unwrap();
        assert_eq!(replica.team(), log.team());
        assert_eq!(TeamLog::from_entries(log.entries()).unwrap(), log);
    }

    /// Every move of someone's place leaves the key it left in `moved` for the hand-over: a move after the hand-over
    /// forgets the ones before it, and however often a place moves the list stays bounded.
    #[test]
    fn the_keys_places_moved_from_are_kept_for_the_hand_over_and_bounded() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        let mut from = ana;
        for i in 0..40u8 {
            let to = Identity::from_seed(&[100 + i; 32]);
            let at = 10 + i64::from(i);
            let mv = TeamLog::request(&from, "acme", TeamOp::MoveHost { key: to.key() }, at);
            log.append(&alex, &mv, at).unwrap();
            from = to;
        }
        assert!(
            log.team().moved.len() <= MAX_MOVED,
            "{}",
            log.team().moved.len()
        );
        let last = log.team().moved.last().map(|(k, id, _)| (*k, id.clone()));
        assert_eq!(
            last,
            Some((Identity::from_seed(&[138; 32]).key(), "ana".into()))
        );
        let at = 50 + HAND_OVER_MS;
        let to = Identity::from_seed(&[200; 32]);
        let mv = TeamLog::request(&from, "acme", TeamOp::MoveHost { key: to.key() }, at);
        log.append(&alex, &mv, at).unwrap();
        assert_eq!(log.team().moved, vec![(from.key(), "ana".into(), at)]);
        assert_eq!(TeamLog::from_entries(log.entries()).unwrap(), log);
    }

    #[test]
    fn an_old_chain_without_bots_still_verifies() {
        let alex = Identity::from_seed(&[1; 32]);
        let ana = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&alex, 1);
        let mut log = TeamLog::create(&alex, &c, "acme", "Acme", "alex", "Alex", 1).unwrap();
        enroll_member(&mut log, &alex, &ana, "ana", "Ana", "code-1", 2);
        let copy = TeamLog::from_entries(log.entries()).unwrap();
        assert_eq!(copy.team(), log.team());
        assert!(copy.team().bots.is_empty());
        let mut snap = serde_json::to_value(log.team()).unwrap();
        snap.as_object_mut().unwrap().remove("bots");
        let old: Team = serde_json::from_value(snap).unwrap();
        assert!(old.bots.is_empty());
        assert_eq!(old.people, log.team().people);
    }
}
