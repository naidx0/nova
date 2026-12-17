//! What happens when someone uses a code: the code book on the machine that made it.
//!
//! Two kinds of code ([`crate::code`]): a **friend code** makes two people friends (their machine keys trust each
//! other for chat invitations); an **invitation code** brings a person who is not yet a friend or teammate into one
//! chat or one team. Rules, each tested with a case that trips it and one that passes:
//! - single use: a code goes to the first machine key that redeems it with the right token, and to no other key
//!   afterwards (the same key asking again gets the same answer, so a lost reply is harmless);
//! - it expires (24 hours by default, 5 minutes to 7 days), and the maker can revoke it;
//! - the token is compared in constant time with the hash kept; after 5 wrong tokens the code locks, and after 20
//!   wrong tokens on this machine in 10 minutes every code waits (brute force gets nowhere);
//! - approval: the request waits for the maker (`approve` or `decline`, one click) unless the maker marked the code
//!   auto-accept; a machine that was removed or blocked here is never let in automatically, whatever the code says;
//! - nobody adds themselves: the code book only ever *answers* a joiner; what lets them in is the maker's admission
//!   ([`Admission`]), which the app turns into a roster entry signed by the maker (a chat's `Admit`) or the joiner's
//!   own signed enrollment appended by the maker (a team), checked again by the chat's or team's host;
//! - privacy: a wrong token learns nothing (not even whether the code was used), the joiner sees what it is joining
//!   (`Peek`) before it says who it is, and the joiner's card (name, key, address) goes only to the code's maker.
//!
//! The steps travel over the code's rendezvous connection (iroh, ALPN `seq-peer/join/1`), which only holders of the
//! code can open, as one JSON frame each way.
use crate::code::{code_id, ct_eq, token_hash, Code, CodeKind};
use crate::id::{hex, unhex, Identity, KeyId};
use crate::social::DeviceKind;
use crate::team::{Signed, TeamOp, TeamRequest, TeamRole};
use crate::transport::PeerAddr;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const DEFAULT_TTL_MS: i64 = 24 * 3600 * 1000;
pub const MIN_TTL_MS: i64 = 5 * 60 * 1000;
pub const MAX_TTL_MS: i64 = 7 * 24 * 3600 * 1000;
/// A device code (linking the person's own computers, docs/PEER-CHATS-PLAN.md 17d) lives 10 minutes, never longer.
pub const DEVICE_TTL_MS: i64 = 10 * 60 * 1000;
/// Codes open on one machine at once.
pub const MAX_OPEN_CODES: usize = 16;
/// Most people one friend code may let in.
pub const MAX_USES: u8 = 100;
/// Wrong tokens before a code locks.
pub const MAX_FAILURES: u32 = 5;
/// Wrong tokens on this machine, across all codes, before every code waits.
pub const GLOBAL_FAILURES: usize = 20;
pub const GLOBAL_WINDOW_MS: i64 = 10 * 60 * 1000;
/// Wrong tokens from one machine key, inside the window, before that key alone waits. Below [`MAX_FAILURES`], so one
/// key can never lock a code by itself and a stranger's guessing does not stop a friend's right code.
pub const SRC_FAILURES: usize = 4;
/// Requests waiting for the maker.
pub const MAX_PENDING: usize = 32;
/// A request nobody answered is dropped after this long.
pub const PENDING_KEEP_MS: i64 = 7 * 24 * 3600 * 1000;
const CARD_DOMAIN: &[u8] = b"seq-peer/v1/card\n";

/// Where an invitation code leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "into", rename_all = "snake_case")]
pub enum Target {
    /// One chat; `host` is the machine it runs on.
    Chat {
        chat_id: String,
        title: String,
        host: KeyId,
        #[serde(default)]
        host_addr: Option<PeerAddr>,
    },
    /// A team, with the role the code grants.
    Team {
        team_id: String,
        name: String,
        role: TeamRole,
    },
    /// Another computer of the same person (17d): the code's maker is the always-on computer, `name` what it calls
    /// itself. Never auto-accepted, 10 minutes, single use. `kind` is the link asked for: `computer` (default, so a
    /// stored code reads as today) joins the circle; `remote` never does (544).
    Device {
        name: String,
        #[serde(default)]
        kind: DeviceKind,
    },
}

impl Target {
    pub fn is_shared_room(&self) -> bool {
        matches!(self, Self::Chat { chat_id, .. } if chat_id.starts_with("r:"))
    }
}

/// What the maker asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpec {
    pub kind: CodeKind,
    /// `None` for a friend code; the chat or team for an invitation code.
    pub target: Option<Target>,
    /// Let the first redeemer in without asking (never a machine that was removed or blocked here).
    pub auto_accept: bool,
    /// Clamped to 5 minutes .. 7 days.
    pub ttl_ms: i64,
    /// How many people one code lets in (1 .. [`MAX_USES`]); only a friend code takes more than one.
    pub uses: u8,
}

impl CodeSpec {
    pub fn friend() -> CodeSpec {
        CodeSpec {
            kind: CodeKind::Friend,
            target: None,
            auto_accept: false,
            ttl_ms: DEFAULT_TTL_MS,
            uses: 1,
        }
    }

    pub fn invitation(target: Target) -> CodeSpec {
        // A computer's name goes on cards: the most of it a card carries.
        let target = match target {
            Target::Device { name, kind } => Target::Device {
                name: card_name(&name),
                kind,
            },
            other => other,
        };
        CodeSpec {
            kind: CodeKind::Invitation,
            target: Some(target),
            auto_accept: false,
            ttl_ms: DEFAULT_TTL_MS,
            uses: 1,
        }
    }

    /// A device code: an invitation whose target is this computer (the kind bit stays "invitation").
    pub fn device(name: &str) -> CodeSpec {
        CodeSpec::device_as(name, DeviceKind::Computer)
    }

    /// The same pairing for a remote (a client whose code is served): the link it makes is `remote`, never a circle
    /// member.
    pub fn remote(name: &str) -> CodeSpec {
        CodeSpec::device_as(name, DeviceKind::Remote)
    }

    fn device_as(name: &str, kind: DeviceKind) -> CodeSpec {
        CodeSpec {
            kind: CodeKind::Invitation,
            target: Some(Target::Device {
                name: card_name(name),
                kind,
            }),
            auto_accept: false,
            ttl_ms: DEVICE_TTL_MS,
            uses: 1,
        }
    }

    pub fn auto_accept(mut self, yes: bool) -> CodeSpec {
        self.auto_accept = yes;
        self
    }

    pub fn ttl(mut self, ms: i64) -> CodeSpec {
        self.ttl_ms = ms;
        self
    }

    /// Let `n` people in with one code (a friend code only; any other kind keeps one).
    pub fn uses(mut self, n: u8) -> CodeSpec {
        self.uses = n;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CodeState {
    Open,
    /// Redeemed by `by`; waiting for the maker's yes.
    Pending {
        request: String,
        by: KeyId,
    },
    /// `by` is in.
    Used {
        by: KeyId,
    },
    /// The maker said no to `by`.
    Declined {
        by: KeyId,
    },
    /// Too many wrong tokens.
    Locked,
    Expired,
    Revoked,
}

/// A code as its maker sees it in the list. The token's hash stays inside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenCode {
    pub id: String,
    pub kind: CodeKind,
    pub target: Option<Target>,
    pub auto_accept: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub state: CodeState,
    pub failures: u32,
    /// The endpoint the maker's app waits on while the code is open.
    pub rendezvous: KeyId,
    /// How many people the code lets in, and how many have asked so far (a code for one person keeps its answer in
    /// `state`, a code for several in `taken`).
    pub uses: u8,
    pub taken: Vec<Taken>,
    #[serde(skip)]
    token_hash: [u8; 32],
}

/// One person a code for several people has answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub by: KeyId,
    pub slot: Slot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "slot", rename_all = "snake_case")]
pub enum Slot {
    /// Waiting for the maker's yes (the request's id).
    Pending {
        request: String,
    },
    In,
    Declined,
}

impl OpenCode {
    fn expires_on_timer(&self) -> bool {
        self.state == CodeState::Open
            || (matches!(self.state, CodeState::Pending { .. } | CodeState::Revoked)
                && self.target.as_ref().is_some_and(Target::is_shared_room))
    }

    fn set_slot(&mut self, by: &KeyId, slot: Slot) {
        if let Some(t) = self.taken.iter_mut().find(|t| t.by == *by) {
            t.slot = slot;
        }
    }
}

/// Who a machine says it is, signed by its machine key and bound to one code (its rendezvous key), so it cannot be
/// replayed at another code. The joiner's card goes only to the maker; the maker's card only to holders of the code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The rendezvous key of the code.
    pub code: KeyId,
    pub person_id: String,
    pub name: String,
    #[serde(default)]
    pub addr: Option<PeerAddr>,
    pub at: i64,
    /// Team codes: the joiner's own signed `TeamOp::Enroll` with [`Code::team_secret`] (the maker appends it once
    /// approved; it is useless before, because the team's chain has no matching invite until then).
    #[serde(default)]
    pub enroll: Option<Signed>,
}

impl Card {
    pub fn sign(&self, id: &Identity) -> Signed {
        Signed::make(
            id,
            CARD_DOMAIN,
            crate::json_to_string(self).unwrap_or_default(),
        )
    }

    /// Open a signed card: signature, size, fields. The signer is `Signed::key`.
    pub fn open(s: &Signed) -> Option<Card> {
        if s.body.len() > 16 * 1024 || !s.check(CARD_DOMAIN) {
            return None;
        }
        let c: Card = crate::json_from_str(&s.body).ok()?;
        let ok = valid_id(&c.person_id)
            && valid_name(&c.name)
            && c.addr.as_ref().is_none_or(PeerAddr::valid);
        ok.then_some(c)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
}

fn valid_name(name: &str) -> bool {
    let t = name.trim();
    !t.is_empty() && t.len() <= 80 && !t.chars().any(char::is_control)
}

/// A name as a card carries it: trimmed, and cut on a character boundary to the 80 bytes [`Card::open`] takes, since
/// a profile name may be longer in bytes (64 characters of a script whose characters take three bytes each).
pub fn card_name(name: &str) -> String {
    let t = name.trim();
    let mut end = t.len().min(80);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].trim_end().into()
}

/// One step from the joiner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum RedeemStep {
    /// What is this code? Shows only the token: the joiner says nothing about itself yet.
    Peek { token: String },
    /// Join, as the machine whose signed card this is.
    Join { token: String, card: Signed },
}

impl RedeemStep {
    pub fn peek(code: &Code) -> RedeemStep {
        RedeemStep::Peek {
            token: hex(&code.token()),
        }
    }

    pub fn join(code: &Code, card: Signed) -> RedeemStep {
        RedeemStep::Join {
            token: hex(&code.token()),
            card,
        }
    }

    fn token(&self) -> &str {
        match self {
            RedeemStep::Peek { token } | RedeemStep::Join { token, .. } => token,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedeemRefusal {
    /// A wrong token, or no such code: the same answer, so a guesser learns nothing.
    WrongCode,
    /// Someone else redeemed it.
    Used,
    Expired,
    /// Too many wrong tokens: ask for a new code.
    Locked,
    /// Too many wrong tokens on that machine lately; try again later.
    RateLimited,
    /// The maker said no.
    Declined,
    /// A card or step that does not check out.
    Malformed,
}

/// The maker's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum RedeemReply {
    /// What the code is: shown to the joiner before it decides to join.
    Offer {
        maker: Signed,
        kind: CodeKind,
        target: Option<Target>,
        expires_at: i64,
        auto_accept: bool,
    },
    /// The joiner is in (a friend now, or admitted).
    Accepted {
        maker: Signed,
        kind: CodeKind,
        target: Option<Target>,
    },
    /// Waiting for the maker's yes; ask again later with the same code.
    Pending {
        request: String,
        maker: Signed,
    },
    Refused {
        why: RedeemRefusal,
    },
}

/// A joiner waiting for the maker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JoinRequest {
    pub id: String,
    pub code: String,
    pub kind: CodeKind,
    pub target: Option<Target>,
    pub key: KeyId,
    pub person_id: String,
    pub name: String,
    pub fingerprint: String,
    pub at: i64,
    /// This machine was removed or blocked here before: shown to the maker, never let in automatically.
    pub was_removed: bool,
    #[serde(skip)]
    card: Signed,
}

/// Someone the maker lets in (auto-accept or approval). The app acts on it: a friend entry on both machines, a
/// chat's `Admit` signed by the maker, or the team invite and the joiner's enrollment appended to the team's chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    pub code: String,
    pub kind: CodeKind,
    pub target: Option<Target>,
    pub key: KeyId,
    pub person_id: String,
    pub name: String,
    pub addr: Option<PeerAddr>,
    /// The joiner's signed card, kept as its consent.
    pub card: Signed,
    /// Team codes: the joiner's enrollment request.
    pub enroll: Option<Signed>,
    /// The code itself, for a team (`TeamOp::Invite` needs the hash of its team secret).
    pub team_secret: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeEvent {
    /// A joiner waits for the maker's yes.
    Requested {
        request: JoinRequest,
    },
    /// In, without asking (an auto-accept code).
    Admitted {
        admission: Admission,
    },
    /// Too many wrong tokens: the code is closed.
    Locked {
        code: String,
    },
    Expired {
        code: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeBookError {
    /// Too many open codes, or too many requests waiting.
    TooMany,
    /// A friend code with a target, or an invitation code without one.
    BadTarget,
    NoSuchRequest,
    NoRandomness,
}

pub struct CodeBook {
    id: Identity,
    person_id: String,
    name: String,
    addr: Option<PeerAddr>,
    codes: Vec<OpenCode>,
    /// The code itself, by code id, only while it is open (needed for a team's secret).
    secrets: Vec<(String, Code)>,
    requests: Vec<JoinRequest>,
    failures: VecDeque<i64>,
    /// Wrong tokens by machine key, newest window only; a key past [`SRC_FAILURES`] is refused before it counts again.
    by_key: Vec<(KeyId, VecDeque<i64>)>,
    keys: crate::guard::Bucket,
    /// Machines removed from a chat, a team or the friends list here: never let in automatically.
    removed: Vec<KeyId>,
    /// Machines the person blocked: always declined.
    blocked: Vec<KeyId>,
    events: Vec<CodeEvent>,
}

impl CodeBook {
    /// Earliest open code expiry, as an absolute millisecond timestamp.
    pub fn next_deadline(&self) -> Option<i64> {
        self.codes
            .iter()
            .filter(|c| c.expires_on_timer())
            .map(|c| c.expires_at)
            .chain(
                self.requests
                    .iter()
                    .map(|r| r.at.saturating_add(PENDING_KEEP_MS)),
            )
            .min()
    }
    /// The code book of the person at this machine.
    pub fn new(id: Identity, person_id: &str, name: &str) -> CodeBook {
        CodeBook {
            id,
            person_id: person_id.into(),
            name: card_name(name),
            addr: None,
            codes: vec![],
            secrets: vec![],
            requests: vec![],
            failures: VecDeque::new(),
            by_key: vec![],
            keys: crate::guard::Bucket::new(8, 1),
            removed: vec![],
            blocked: vec![],
            events: vec![],
        }
    }

    /// Where this machine can be reached, for the cards it shows holders of its codes.
    pub fn set_addr(&mut self, addr: Option<PeerAddr>) {
        self.addr = addr;
    }

    /// The person renamed themselves: the cards shown from now on carry the new name.
    pub fn set_name(&mut self, person_id: &str, name: &str) {
        self.person_id = person_id.into();
        self.name = card_name(name);
    }

    pub fn key(&self) -> KeyId {
        self.id.key()
    }

    /// Make a code. The code is shown once to the person (to send it on); this machine keeps only its token's hash
    /// (and, for a team code while it is open, the code, to derive the team secret on approval).
    pub fn create(
        &mut self,
        spec: CodeSpec,
        relay_hint: u8,
        now: i64,
    ) -> Result<(Code, OpenCode), CodeBookError> {
        self.tick(now);
        match (spec.kind, &spec.target) {
            (CodeKind::Friend, None) | (CodeKind::Invitation, Some(_)) => {}
            _ => return Err(CodeBookError::BadTarget),
        }
        let device = match &spec.target {
            Some(Target::Device { name, .. }) if !valid_name(name) => {
                return Err(CodeBookError::BadTarget)
            }
            Some(Target::Device { .. }) => true,
            _ => false,
        };
        if self.open_codes() >= MAX_OPEN_CODES {
            return Err(CodeBookError::TooMany);
        }
        // A device code always waits for a yes on this computer and lives 10 minutes, whatever was asked.
        let (auto_accept, ttl) = if device {
            (false, DEVICE_TTL_MS)
        } else {
            (spec.auto_accept, spec.ttl_ms.clamp(MIN_TTL_MS, MAX_TTL_MS))
        };
        // Only a friend code can let several people in; each of them is still asked for (or admitted) on its own.
        let uses = if spec.kind == CodeKind::Friend {
            spec.uses.clamp(1, MAX_USES)
        } else {
            1
        };
        let code =
            Code::generate(spec.kind, relay_hint).map_err(|_| CodeBookError::NoRandomness)?;
        let th = token_hash(&code.token());
        let open = OpenCode {
            id: code_id(&th),
            kind: spec.kind,
            target: spec.target,
            auto_accept,
            created_at: now,
            expires_at: now + ttl,
            state: CodeState::Open,
            failures: 0,
            rendezvous: code.rendezvous_key(),
            uses,
            taken: vec![],
            token_hash: th,
        };
        if matches!(open.target, Some(Target::Team { .. })) {
            self.secrets.push((open.id.clone(), code.clone()));
        }
        self.codes.push(open.clone());
        Ok((code, open))
    }

    /// Take over an open team invitation code made on another of this person's computers (host move): keeps its
    /// secret, rendezvous key, auto-accept setting and capped expiry; returns `None` when expired or already present.
    pub fn import_team_code(
        &mut self,
        code: Code,
        target: Target,
        auto_accept: bool,
        created_at: i64,
        expires_at: i64,
        now: i64,
    ) -> Result<Option<OpenCode>, CodeBookError> {
        self.tick(now);
        if code.kind() != CodeKind::Invitation || !matches!(target, Target::Team { .. }) {
            return Err(CodeBookError::BadTarget);
        }
        let expires_at = expires_at.min(now.saturating_add(MAX_TTL_MS));
        if expires_at <= now {
            return Ok(None);
        }
        let th = token_hash(&code.token());
        let id = code_id(&th);
        if self.codes.iter().any(|c| c.id == id) {
            return Ok(None);
        }
        if self.open_codes() >= MAX_OPEN_CODES {
            return Err(CodeBookError::TooMany);
        }
        let open = OpenCode {
            id: id.clone(),
            kind: CodeKind::Invitation,
            target: Some(target),
            auto_accept,
            created_at: created_at.min(now),
            expires_at,
            state: CodeState::Open,
            failures: 0,
            rendezvous: code.rendezvous_key(),
            uses: 1,
            taken: vec![],
            token_hash: th,
        };
        self.secrets.push((id, code));
        self.codes.push(open.clone());
        Ok(Some(open))
    }

    /// Codes still open or waiting for this machine's yes.
    pub fn open_codes(&self) -> usize {
        self.codes
            .iter()
            .filter(|c| matches!(c.state, CodeState::Open | CodeState::Pending { .. }))
            .count()
    }

    pub fn codes(&self) -> &[OpenCode] {
        &self.codes
    }

    pub fn code(&self, id: &str) -> Option<&OpenCode> {
        self.codes.iter().find(|c| c.id == id)
    }

    /// The code whose rendezvous is `key` (the endpoint a joiner reached).
    pub fn code_at(&self, rendezvous: &KeyId) -> Option<&OpenCode> {
        self.codes.iter().find(|c| &c.rendezvous == rendezvous)
    }

    pub fn pending(&self) -> &[JoinRequest] {
        &self.requests
    }

    pub fn take_events(&mut self) -> Vec<CodeEvent> {
        std::mem::take(&mut self.events)
    }

    /// `key` was removed from a chat, a team or the friends list here: from now on it waits for a yes.
    pub fn note_removed(&mut self, key: KeyId) {
        if !self.removed.contains(&key) {
            self.removed.push(key);
        }
    }

    /// The person said yes to `key` again after removing it (a computer let back in on another of theirs): it is let in
    /// as before it was removed.
    pub fn forget_removed(&mut self, key: &KeyId) {
        self.removed.retain(|k| k != key);
    }

    pub fn block(&mut self, key: KeyId) {
        if !self.blocked.contains(&key) {
            self.blocked.push(key);
        }
        self.requests.retain(|r| r.key != key);
        // The code a blocked key was waiting on must not stay "pending" for ever (it would hold an open-code place).
        for c in self.codes.iter_mut() {
            match &c.state {
                CodeState::Pending { by, .. } if *by == key => {
                    c.state = CodeState::Declined { by: key }
                }
                _ => {}
            }
            if c.uses > 1 {
                c.set_slot(&key, Slot::Declined);
            }
        }
    }

    /// Close a code at once (it was sent to the wrong person, or the maker lost the right to invite).
    pub fn revoke(&mut self, code: &str) -> bool {
        let Some(c) = self.codes.iter_mut().find(|c| c.id == code) else {
            return false;
        };
        c.state = CodeState::Revoked;
        self.requests.retain(|r| r.code != code);
        self.secrets.retain(|(id, _)| id != code);
        true
    }

    /// Close every code that leads into this chat or team (its maker lost the right to bring people in).
    pub fn revoke_into(&mut self, chat_or_team: &str) -> usize {
        let ids: Vec<String> = self
            .codes
            .iter()
            .filter(|c| match &c.target {
                Some(Target::Chat { chat_id, .. }) => chat_id == chat_or_team,
                Some(Target::Team { team_id, .. }) => team_id == chat_or_team,
                Some(Target::Device { .. }) | None => false,
            })
            .filter(|c| matches!(c.state, CodeState::Open | CodeState::Pending { .. }))
            .map(|c| c.id.clone())
            .collect();
        for id in &ids {
            self.revoke(id);
        }
        ids.len()
    }

    /// Shared rooms expire even while awaiting approval. Other pending requests keep their seven-day limit.
    pub fn tick(&mut self, now: i64) {
        let mut expired = vec![];
        for c in self.codes.iter_mut() {
            if c.expires_on_timer() && now >= c.expires_at {
                c.state = CodeState::Expired;
                expired.push(c.id.clone());
            }
        }
        for id in expired {
            if self
                .code(&id)
                .is_some_and(|c| c.target.as_ref().is_some_and(Target::is_shared_room))
            {
                self.requests.retain(|r| r.code != id);
            }
            self.secrets.retain(|(s, _)| *s != id);
            self.events.push(CodeEvent::Expired { code: id });
        }
        while self
            .failures
            .front()
            .is_some_and(|t| now - t >= GLOBAL_WINDOW_MS)
        {
            self.failures.pop_front();
        }
        for (_, q) in self.by_key.iter_mut() {
            while q.front().is_some_and(|t| now - t >= GLOBAL_WINDOW_MS) {
                q.pop_front();
            }
        }
        self.by_key.retain(|(_, q)| !q.is_empty());
        let stale: Vec<String> = self
            .requests
            .iter()
            .filter(|r| now - r.at >= PENDING_KEEP_MS)
            .map(|r| r.code.clone())
            .collect();
        for code in stale {
            let old: Vec<String> = self
                .requests
                .iter()
                .filter(|r| r.code == code && now - r.at >= PENDING_KEEP_MS)
                .map(|r| r.id.clone())
                .collect();
            self.requests
                .retain(|r| !(r.code == code && now - r.at >= PENDING_KEEP_MS));
            if let Some(c) = self.codes.iter_mut().find(|c| c.id == code) {
                if c.uses > 1 {
                    // A code for several people stays open for the others; the one nobody answered loses its place.
                    c.taken.retain(
                        |t| !matches!(&t.slot, Slot::Pending { request } if old.contains(request)),
                    );
                } else {
                    c.state = CodeState::Expired;
                }
            }
        }
        // Closed codes are forgotten after a day; their joiners got their answer by then.
        self.codes.retain(|c| {
            matches!(c.state, CodeState::Open | CodeState::Pending { .. })
                || now - c.expires_at < 24 * 3600 * 1000
        });
    }

    fn my_card(&self, code: &OpenCode, now: i64) -> Signed {
        Card {
            code: code.rendezvous,
            person_id: self.person_id.clone(),
            name: self.name.clone(),
            addr: self.addr.clone(),
            at: now,
            enroll: None,
        }
        .sign(&self.id)
    }

    fn fail(&mut self, now: i64) {
        self.failures.push_back(now);
    }

    /// A wrong token from `from`: counts for the machine and for that key.
    fn fail_from(&mut self, from: &KeyId, now: i64) {
        self.fail(now);
        match self.by_key.iter_mut().find(|(k, _)| k == from) {
            Some((_, q)) => q.push_back(now),
            None => {
                if self.by_key.len() >= 256 {
                    self.by_key.remove(0);
                }
                self.by_key.push((*from, VecDeque::from([now])));
            }
        }
    }

    fn key_waits(&self, from: &KeyId) -> bool {
        self.by_key
            .iter()
            .any(|(k, q)| k == from && q.len() >= SRC_FAILURES)
    }

    /// Open a locked code again (the maker's own button): its wrong tries are forgotten. A code that was closed some
    /// other way (revoked, expired, used) stays closed.
    pub fn unlock(&mut self, code: &str) -> bool {
        let Some(c) = self.codes.iter_mut().find(|c| c.id == code) else {
            return false;
        };
        if c.state != CodeState::Locked {
            return false;
        }
        c.state = CodeState::Open;
        c.failures = 0;
        self.by_key.clear();
        self.failures.clear();
        true
    }

    /// One step from `from` (the machine key the connection proved) at the rendezvous of code `code_id`.
    pub fn redeem(
        &mut self,
        code_id: &str,
        from: KeyId,
        step: &RedeemStep,
        now: i64,
    ) -> RedeemReply {
        self.tick(now);
        let refuse = |why| RedeemReply::Refused { why };
        if self.failures.len() >= GLOBAL_FAILURES {
            return refuse(RedeemRefusal::RateLimited);
        }
        if self.keys.take(&from.to_hex(), 1, now).is_err() || self.key_waits(&from) {
            return refuse(RedeemRefusal::RateLimited);
        }
        let Some(pos) = self.codes.iter().position(|c| c.id == code_id) else {
            self.fail_from(&from, now);
            return refuse(RedeemRefusal::WrongCode);
        };
        match self.codes[pos].state {
            CodeState::Locked => return refuse(RedeemRefusal::Locked),
            CodeState::Revoked => return refuse(RedeemRefusal::WrongCode),
            _ => {}
        }
        // The token first, in constant time: only someone with the code learns anything past this point.
        let presented = unhex(step.token()).filter(|t| t.len() == 32);
        let good = presented
            .as_ref()
            .is_some_and(|t| ct_eq(&token_hash(t), &self.codes[pos].token_hash));
        if !good {
            self.fail_from(&from, now);
            let c = &mut self.codes[pos];
            c.failures += 1;
            if c.failures >= MAX_FAILURES && matches!(c.state, CodeState::Open) {
                c.state = CodeState::Locked;
                let id = c.id.clone();
                // The secret stays (it is the same memory an open code has) so the maker can unlock the code.
                self.events.push(CodeEvent::Locked { code: id });
            }
            return refuse(RedeemRefusal::WrongCode);
        }
        let code = self.codes[pos].clone();
        let maker = self.my_card(&code, now);
        // A code for several people answers each key on its own, and refuses a new one once every place is taken.
        if code.uses > 1 {
            if let Some(t) = code.taken.iter().find(|t| t.by == from) {
                return match &t.slot {
                    Slot::In => RedeemReply::Accepted {
                        maker,
                        kind: code.kind,
                        target: code.target.clone(),
                    },
                    Slot::Pending { request } => RedeemReply::Pending {
                        request: request.clone(),
                        maker,
                    },
                    Slot::Declined => refuse(RedeemRefusal::Declined),
                };
            }
            let places = code
                .taken
                .iter()
                .filter(|t| t.slot != Slot::Declined)
                .count();
            if places >= code.uses as usize && matches!(code.state, CodeState::Open) {
                return refuse(RedeemRefusal::Used);
            }
        }
        // Answers for a code already bound to a key: the same key gets the same answer, any other key "used".
        match &code.state {
            CodeState::Used { by } if *by == from => {
                return RedeemReply::Accepted {
                    maker,
                    kind: code.kind,
                    target: code.target.clone(),
                }
            }
            CodeState::Pending { request, by } if *by == from => {
                return RedeemReply::Pending {
                    request: request.clone(),
                    maker,
                }
            }
            CodeState::Declined { by } if *by == from => return refuse(RedeemRefusal::Declined),
            CodeState::Used { .. } | CodeState::Pending { .. } | CodeState::Declined { .. } => {
                return refuse(RedeemRefusal::Used)
            }
            CodeState::Expired => return refuse(RedeemRefusal::Expired),
            CodeState::Open | CodeState::Locked | CodeState::Revoked => {}
        }
        if now >= code.expires_at {
            return refuse(RedeemRefusal::Expired);
        }
        let card_signed = match step {
            RedeemStep::Peek { .. } => {
                return RedeemReply::Offer {
                    maker,
                    kind: code.kind,
                    target: code.target.clone(),
                    expires_at: code.expires_at,
                    auto_accept: code.auto_accept,
                }
            }
            RedeemStep::Join { card, .. } => card,
        };
        let Some(card) = Card::open(card_signed)
            .filter(|c| card_signed.key == from && c.code == code.rendezvous && from != self.key())
        else {
            return refuse(RedeemRefusal::Malformed);
        };
        let team_secret = self
            .secrets
            .iter()
            .find(|(id, _)| *id == code.id)
            .map(|(_, c)| c.team_secret());
        if let Some(Target::Team { team_id, .. }) = &code.target {
            let ok = card
                .enroll
                .as_ref()
                .is_some_and(|e| enroll_matches(e, &from, team_id, &card, team_secret.as_deref()));
            if !ok {
                return refuse(RedeemRefusal::Malformed);
            }
        }
        if self.blocked.contains(&from) {
            return refuse(RedeemRefusal::Declined);
        }
        let was_removed = self.removed.contains(&from);
        let device = matches!(code.target, Some(Target::Device { .. }));
        if code.auto_accept && !was_removed && !device {
            let admission = Admission {
                code: code.id.clone(),
                kind: code.kind,
                target: code.target.clone(),
                key: from,
                person_id: card.person_id.clone(),
                name: card.name.trim().into(),
                addr: card.addr.clone(),
                card: card_signed.clone(),
                enroll: card.enroll.clone(),
                team_secret,
            };
            if code.uses > 1 {
                self.codes[pos].taken.push(Taken {
                    by: from,
                    slot: Slot::In,
                });
            } else {
                self.codes[pos].state = CodeState::Used { by: from };
            }
            self.secrets.retain(|(s, _)| *s != code.id);
            self.events.push(CodeEvent::Admitted { admission });
            return RedeemReply::Accepted {
                maker,
                kind: code.kind,
                target: code.target,
            };
        }
        if self.requests.len() >= MAX_PENDING {
            return refuse(RedeemRefusal::RateLimited);
        }
        let request = JoinRequest {
            id: if code.uses > 1 {
                format!("r-{}-{}", code.id, from.to_hex())
            } else {
                format!("r-{}", code.id)
            },
            code: code.id.clone(),
            kind: code.kind,
            target: code.target.clone(),
            key: from,
            person_id: card.person_id.clone(),
            name: card.name.trim().into(),
            fingerprint: from.fingerprint(),
            at: now,
            was_removed,
            card: card_signed.clone(),
        };
        if code.uses > 1 {
            self.codes[pos].taken.push(Taken {
                by: from,
                slot: Slot::Pending {
                    request: request.id.clone(),
                },
            });
        } else {
            self.codes[pos].state = CodeState::Pending {
                request: request.id.clone(),
                by: from,
            };
        }
        self.requests.push(request.clone());
        self.events.push(CodeEvent::Requested {
            request: request.clone(),
        });
        RedeemReply::Pending {
            request: request.id,
            maker,
        }
    }

    /// The maker says yes (one click). The joiner learns it the next time it asks with the code.
    pub fn approve(&mut self, request: &str, now: i64) -> Result<Admission, CodeBookError> {
        let admission = self.pending_admission(request)?;
        self.commit_approval(request, now)?;
        Ok(admission)
    }

    /// Record the yes only after the host has successfully applied the roster change.
    pub fn commit_approval(&mut self, request: &str, now: i64) -> Result<(), CodeBookError> {
        self.tick(now);
        let i = self
            .requests
            .iter()
            .position(|r| r.id == request)
            .ok_or(CodeBookError::NoSuchRequest)?;
        let r = self.requests.remove(i);
        self.secrets.retain(|(s, _)| *s != r.code);
        if let Some(c) = self.codes.iter_mut().find(|c| c.id == r.code) {
            if c.uses > 1 {
                c.set_slot(&r.key, Slot::In);
            } else {
                c.state = CodeState::Used { by: r.key };
            }
        }
        Ok(())
    }

    pub fn pending_admission(&self, request: &str) -> Result<Admission, CodeBookError> {
        let r = self
            .requests
            .iter()
            .find(|r| r.id == request)
            .ok_or(CodeBookError::NoSuchRequest)?
            .clone();
        let team_secret = self
            .secrets
            .iter()
            .find(|(id, _)| *id == r.code)
            .map(|(_, c)| c.team_secret());
        let card = Card::open(&r.card);
        Ok(Admission {
            code: r.code,
            kind: r.kind,
            target: r.target,
            key: r.key,
            person_id: r.person_id,
            name: r.name,
            addr: card.as_ref().and_then(|c| c.addr.clone()),
            enroll: card.and_then(|c| c.enroll),
            card: r.card,
            team_secret,
        })
    }

    /// The maker says no (one click).
    pub fn decline(&mut self, request: &str, _now: i64) -> Result<(), CodeBookError> {
        let i = self
            .requests
            .iter()
            .position(|r| r.id == request)
            .ok_or(CodeBookError::NoSuchRequest)?;
        let r = self.requests.remove(i);
        self.secrets.retain(|(s, _)| *s != r.code);
        if let Some(c) = self.codes.iter_mut().find(|c| c.id == r.code) {
            if c.uses > 1 {
                c.set_slot(&r.key, Slot::Declined);
            } else {
                c.state = CodeState::Declined { by: r.key };
            }
        }
        Ok(())
    }
}

/// A team code's card carries the joiner's own enrollment: signed by the joiner, for this team, with the code's team
/// secret, under the person id and name of the card.
fn enroll_matches(
    e: &Signed,
    from: &KeyId,
    team_id: &str,
    card: &Card,
    secret: Option<&str>,
) -> bool {
    if e.key != *from || !e.check(crate::team::REQUEST_DOMAIN) {
        return false;
    }
    let Ok(r) = crate::json_from_str::<TeamRequest>(&e.body) else {
        return false;
    };
    match (&r.op, secret) {
        (TeamOp::Enroll { id, name, code }, Some(s)) => {
            r.team == team_id && *id == card.person_id && *name == card.name && code == s
        }
        _ => false,
    }
}

/// What the joiner shows: its card for this code, signed.
pub fn joiner_card(
    id: &Identity,
    code: &Code,
    person_id: &str,
    name: &str,
    addr: Option<PeerAddr>,
    enroll: Option<Signed>,
    now: i64,
) -> Signed {
    Card {
        code: code.rendezvous_key(),
        person_id: person_id.into(),
        name: card_name(name),
        addr,
        at: now,
        enroll,
    }
    .sign(id)
}

/// The number both of a person's computers show while they link (17d), compared by eye: 96 bits of SHA-256 over the two
/// machine keys in a fixed order, six groups of four, the same on both screens.
pub fn pair_number(a: &KeyId, b: &KeyId) -> String {
    let (lo, hi) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let h = crate::id::sha256_hex(&[b"seq-peer/v1/device-pair\n", &lo.0, &hi.0]);
    h.as_bytes()[..24]
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The joiner checks the maker's card in a reply: signed, for this code. Returns the maker's key and card.
pub fn open_maker(code: &Code, maker: &Signed) -> Option<(KeyId, Card)> {
    let c = Card::open(maker)?;
    (c.code == code.rendezvous_key()).then_some((maker.key, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_792_600_000_000;

    fn id(n: u8) -> Identity {
        Identity::from_seed(&[n; 32])
    }

    fn book() -> CodeBook {
        CodeBook::new(id(1), "alex", "Alex")
    }

    fn join(code: &Code, who: u8, now: i64) -> RedeemStep {
        let name = format!("p{who}");
        RedeemStep::join(
            code,
            joiner_card(&id(who), code, &name, &name, None, None, now),
        )
    }

    #[test]
    fn a_friend_code_needs_one_yes_and_then_answers_the_same_key_the_same_way() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let bo = id(2).key();
        let peek = b.redeem(&open.id, bo, &RedeemStep::peek(&code), T);
        let RedeemReply::Offer { maker, kind, .. } = &peek else {
            panic!("{peek:?}")
        };
        assert_eq!(*kind, CodeKind::Friend);
        let (mk, card) = open_maker(&code, maker).unwrap();
        assert_eq!((mk, card.name.as_str()), (id(1).key(), "Alex"));
        assert!(b.pending().is_empty(), "a peek asks nothing of the maker");
        let r = b.redeem(&open.id, bo, &join(&code, 2, T), T);
        let RedeemReply::Pending { request, .. } = r else {
            panic!("{r:?}")
        };
        assert_eq!(b.pending().len(), 1);
        assert!(matches!(
            b.take_events().as_slice(),
            [CodeEvent::Requested { .. }]
        ));
        // Asked again (a lost reply): the same request, not a second one.
        let again = b.redeem(&open.id, bo, &join(&code, 2, T + 1), T + 1);
        assert!(matches!(again, RedeemReply::Pending { request: ref r2, .. } if *r2 == request));
        assert_eq!(b.pending().len(), 1);
        let a = b.approve(&request, T + 2).unwrap();
        assert_eq!(
            (a.key, a.kind, a.person_id.as_str()),
            (bo, CodeKind::Friend, "p2")
        );
        assert!(matches!(
            b.redeem(&open.id, bo, &join(&code, 2, T + 3), T + 3),
            RedeemReply::Accepted { .. }
        ));
        assert_eq!(
            b.approve(&request, T + 4),
            Err(CodeBookError::NoSuchRequest)
        );
    }

    #[test]
    fn an_auto_accept_code_lets_the_first_redeemer_in_and_nobody_after() {
        let mut b = book();
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        let r = b.redeem(&open.id, id(2).key(), &join(&code, 2, T), T);
        assert!(matches!(r, RedeemReply::Accepted { .. }), "{r:?}");
        let ev = b.take_events();
        assert!(
            matches!(ev.as_slice(), [CodeEvent::Admitted { admission }] if admission.key == id(2).key()),
            "{ev:?}"
        );
        // Reused by another key: refused, and nothing for the maker.
        assert_eq!(
            b.redeem(&open.id, id(3).key(), &join(&code, 3, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Used
            }
        );
        assert!(b.take_events().is_empty());
        // Negative control: without auto-accept the same redemption waits.
        let (code2, open2) = b.create(CodeSpec::friend(), 0, T).unwrap();
        assert!(matches!(
            b.redeem(&open2.id, id(3).key(), &join(&code2, 3, T), T),
            RedeemReply::Pending { .. }
        ));
    }

    #[test]
    fn wrong_tokens_learn_nothing_and_lock_the_code_after_five() {
        let mut b = book();
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        let other = Code::generate(CodeKind::Friend, 0).unwrap();
        // Changed contract (Oct 27, guess lock): one key alone is cut off after SRC_FAILURES tries and cannot lock a
        // code; two keys guessing together still can, so the five wrong tries now come from two machines.
        let eve = id(9).key();
        for i in 0..MAX_FAILURES {
            let now = T + 2_000 * i as i64;
            let from = if i < 3 { eve } else { id(10).key() };
            assert_eq!(
                b.redeem(&open.id, from, &RedeemStep::peek(&other), now),
                RedeemReply::Refused {
                    why: RedeemRefusal::WrongCode
                }
            );
        }
        assert_eq!(b.code(&open.id).unwrap().state, CodeState::Locked);
        assert!(matches!(
            b.take_events().as_slice(),
            [CodeEvent::Locked { .. }]
        ));
        // Even the right code is refused now: the maker makes a new one.
        assert_eq!(
            b.redeem(
                &open.id,
                id(2).key(),
                &join(&code, 2, T + 20_000),
                T + 20_000
            ),
            RedeemReply::Refused {
                why: RedeemRefusal::Locked
            }
        );
        // A malformed token counts as a wrong one.
        let (_, open2) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let junk = RedeemStep::Peek { token: "zz".into() };
        assert_eq!(
            b.redeem(&open2.id, eve, &junk, T + 30_000),
            RedeemReply::Refused {
                why: RedeemRefusal::WrongCode
            }
        );
        assert_eq!(b.code(&open2.id).unwrap().failures, 1);
    }

    #[test]
    fn a_strangers_guessing_from_one_key_does_not_stop_a_friends_right_code() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let wrong = Code::generate(CodeKind::Friend, 0).unwrap();
        let eve = id(9).key();
        let mut now = T;
        let mut last = None;
        for _ in 0..30 {
            now += 2_000;
            last = Some(b.redeem(&open.id, eve, &RedeemStep::peek(&wrong), now));
        }
        // Past SRC_FAILURES the key only waits: its tries stop counting against the code and the machine.
        assert_eq!(
            last,
            Some(RedeemReply::Refused {
                why: RedeemRefusal::RateLimited
            })
        );
        assert_eq!(b.code(&open.id).unwrap().state, CodeState::Open);
        assert_eq!(b.code(&open.id).unwrap().failures as usize, SRC_FAILURES);
        now += 2_000;
        assert!(
            matches!(
                b.redeem(&open.id, id(2).key(), &join(&code, 2, now), now),
                RedeemReply::Pending { .. } | RedeemReply::Accepted { .. }
            ),
            "the friend's right code works while a stranger guesses"
        );
        // The stranger's key is let back after the window.
        now += GLOBAL_WINDOW_MS;
        assert_eq!(
            b.redeem(&open.id, eve, &RedeemStep::peek(&wrong), now),
            RedeemReply::Refused {
                why: RedeemRefusal::WrongCode
            }
        );
    }

    #[test]
    fn the_maker_can_unlock_a_locked_code_and_the_right_code_then_works() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let wrong = Code::generate(CodeKind::Friend, 0).unwrap();
        for i in 0..MAX_FAILURES {
            let from = id(20 + i as u8).key();
            b.redeem(
                &open.id,
                from,
                &RedeemStep::peek(&wrong),
                T + 2_000 * i as i64,
            );
        }
        assert_eq!(b.code(&open.id).unwrap().state, CodeState::Locked);
        assert!(!b.unlock("nope"));
        assert!(b.unlock(&open.id));
        assert_eq!(b.code(&open.id).unwrap().state, CodeState::Open);
        let now = T + 30_000;
        assert!(matches!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, now), now),
            RedeemReply::Pending { .. } | RedeemReply::Accepted { .. }
        ));
        // A revoked code is not reopened by unlock.
        let (_, o2) = b.create(CodeSpec::friend(), 0, T).unwrap();
        b.revoke(&o2.id);
        assert!(!b.unlock(&o2.id));
    }

    #[test]
    fn many_wrong_tokens_across_codes_and_keys_make_every_code_wait() {
        let mut b = book();
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        let mut now = T;
        // Many keys, many codes: the per-code lock does not trigger (4 tries each), the machine-wide limit does.
        let mut opens = vec![];
        for _ in 0..6 {
            opens.push(b.create(CodeSpec::friend(), 0, T).unwrap().1);
        }
        let wrong = Code::generate(CodeKind::Friend, 0).unwrap();
        let mut n = 0;
        'outer: for o in &opens {
            for k in 0..4u8 {
                now += 10;
                b.redeem(
                    &o.id,
                    id(100 + n as u8 + k).key(),
                    &RedeemStep::peek(&wrong),
                    now,
                );
                n += 1;
                if n >= GLOBAL_FAILURES {
                    break 'outer;
                }
            }
        }
        assert_eq!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, now), now),
            RedeemReply::Refused {
                why: RedeemRefusal::RateLimited
            },
            "the right code waits too while someone is guessing"
        );
        // After the window the right code works again.
        now += GLOBAL_WINDOW_MS;
        assert!(matches!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, now), now),
            RedeemReply::Accepted { .. }
        ));
    }

    #[test]
    fn expired_revoked_and_declined_codes_say_so_only_to_holders_of_the_code() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend().ttl(MIN_TTL_MS), 0, T).unwrap();
        let late = T + MIN_TTL_MS;
        assert_eq!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, late), late),
            RedeemReply::Refused {
                why: RedeemRefusal::Expired
            }
        );
        // A wrong token on the expired code learns only "wrong code".
        let wrong = Code::generate(CodeKind::Friend, 0).unwrap();
        assert_eq!(
            b.redeem(&open.id, id(9).key(), &RedeemStep::peek(&wrong), late),
            RedeemReply::Refused {
                why: RedeemRefusal::WrongCode
            }
        );
        let (code2, open2) = b.create(CodeSpec::friend(), 0, T).unwrap();
        assert!(b.revoke(&open2.id));
        assert_eq!(
            b.redeem(&open2.id, id(2).key(), &join(&code2, 2, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::WrongCode
            }
        );
        let (code3, open3) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let RedeemReply::Pending { request, .. } =
            b.redeem(&open3.id, id(2).key(), &join(&code3, 2, T), T)
        else {
            panic!()
        };
        b.decline(&request, T).unwrap();
        assert_eq!(
            b.redeem(&open3.id, id(2).key(), &join(&code3, 2, T + 1), T + 1),
            RedeemReply::Refused {
                why: RedeemRefusal::Declined
            }
        );
        assert_eq!(
            b.redeem(&open3.id, id(3).key(), &join(&code3, 3, T + 1), T + 1),
            RedeemReply::Refused {
                why: RedeemRefusal::Used
            }
        );
        // TTLs are clamped.
        let (_, o) = b.create(CodeSpec::friend().ttl(1), 0, T).unwrap();
        assert_eq!(o.expires_at, T + MIN_TTL_MS);
        let (_, o) = b
            .create(CodeSpec::friend().ttl(i64::MAX / 2), 0, T)
            .unwrap();
        assert_eq!(o.expires_at, T + MAX_TTL_MS);
    }

    #[test]
    fn a_removed_or_blocked_machine_is_never_let_in_automatically() {
        let mut b = book();
        let bo = id(2).key();
        b.note_removed(bo);
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        let r = b.redeem(&open.id, bo, &join(&code, 2, T), T);
        assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
        assert!(b.pending()[0].was_removed);
        // Positive control: someone never removed gets in on the same kind of code.
        let (code2, open2) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        assert!(matches!(
            b.redeem(&open2.id, id(3).key(), &join(&code2, 3, T), T),
            RedeemReply::Accepted { .. }
        ));
        b.block(id(4).key());
        let (code3, open3) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        assert_eq!(
            b.redeem(&open3.id, id(4).key(), &join(&code3, 4, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Declined
            }
        );
        assert_eq!(b.code(&open3.id).unwrap().state, CodeState::Open);
    }

    #[test]
    fn a_card_must_be_the_connections_own_and_for_this_code() {
        let mut b = book();
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true), 0, T)
            .unwrap();
        let other = Code::generate(CodeKind::Friend, 0).unwrap();
        // Bo's card shown over Eve's connection.
        assert_eq!(
            b.redeem(&open.id, id(9).key(), &join(&code, 2, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Malformed
            }
        );
        // A card made for another code.
        let card = joiner_card(&id(2), &other, "bo", "Bo", None, None, T);
        assert_eq!(
            b.redeem(&open.id, id(2).key(), &RedeemStep::join(&code, card), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Malformed
            }
        );
        // A tampered card.
        let mut card = joiner_card(&id(2), &code, "bo", "Bo", None, None, T);
        card.body = card.body.replace("\"Bo\"", "\"Alex\"");
        assert_eq!(
            b.redeem(&open.id, id(2).key(), &RedeemStep::join(&code, card), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Malformed
            }
        );
        // The maker's own key cannot redeem its own code.
        assert_eq!(
            b.redeem(&open.id, id(1).key(), &join(&code, 1, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Malformed
            }
        );
        assert_eq!(b.code(&open.id).unwrap().state, CodeState::Open);
        // Positive control.
        assert!(matches!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, T), T),
            RedeemReply::Accepted { .. }
        ));
    }

    #[test]
    fn a_name_of_wide_characters_past_80_bytes_still_makes_cards_that_open() {
        // 27 CJK characters: 81 bytes, under the 64 characters Settings takes. Every card carries the most that fits.
        let wide = char::from_u32(0x4e2d).unwrap();
        let long = wide.to_string().repeat(27);
        let fits = wide.to_string().repeat(26);
        let mut b = CodeBook::new(id(1), "alex", &long);
        let (code, open) = b.create(CodeSpec::device(&long), 0, T).unwrap();
        let peek = b.redeem(&open.id, id(2).key(), &RedeemStep::peek(&code), T);
        let RedeemReply::Offer { maker, target, .. } = &peek else {
            panic!("{peek:?}")
        };
        assert_eq!(open_maker(&code, maker).unwrap().1.name, fits);
        assert!(matches!(target, Some(Target::Device { name, .. }) if *name == fits));
        let card = joiner_card(&id(2), &code, "bo", &long, None, None, T);
        let r = b.redeem(&open.id, id(2).key(), &RedeemStep::join(&code, card), T);
        assert!(matches!(r, RedeemReply::Pending { .. }), "{r:?}");
        // A computer's name as an invitation names it: the same cut.
        let named = Target::Device {
            name: long.clone(),
            kind: DeviceKind::Computer,
        };
        let (_, open) = b.create(CodeSpec::invitation(named), 0, T).unwrap();
        assert!(matches!(open.target, Some(Target::Device { ref name, .. }) if *name == fits));
        b.set_name("alex", &format!("a{long}"));
        let (code, open) = b.create(CodeSpec::friend(), 0, T).unwrap();
        let peek = b.redeem(&open.id, id(3).key(), &RedeemStep::peek(&code), T);
        let RedeemReply::Offer { maker, .. } = &peek else {
            panic!("{peek:?}")
        };
        assert_eq!(open_maker(&code, maker).unwrap().1.name, format!("a{fits}"));
        assert_eq!(card_name("  Ada  "), "Ada");
    }

    #[test]
    fn friend_and_invitation_codes_have_the_right_targets_and_limits() {
        let mut b = book();
        let chat = Target::Chat {
            chat_id: "c1".into(),
            title: "Editor".into(),
            host: id(1).key(),
            host_addr: None,
        };
        assert_eq!(
            b.create(
                CodeSpec {
                    target: Some(chat.clone()),
                    ..CodeSpec::friend()
                },
                0,
                T
            )
            .err(),
            Some(CodeBookError::BadTarget)
        );
        assert_eq!(
            b.create(
                CodeSpec {
                    target: None,
                    ..CodeSpec::invitation(chat.clone())
                },
                0,
                T
            )
            .err(),
            Some(CodeBookError::BadTarget)
        );
        for _ in 0..MAX_OPEN_CODES {
            b.create(CodeSpec::invitation(chat.clone()), 0, T).unwrap();
        }
        assert_eq!(
            b.create(CodeSpec::friend(), 0, T).err(),
            Some(CodeBookError::TooMany)
        );
        assert_eq!(b.revoke_into("c1"), MAX_OPEN_CODES);
        assert!(b.create(CodeSpec::friend(), 0, T).is_ok());
    }
    #[test]
    fn a_friend_code_for_three_people_asks_each_on_its_own_and_refuses_a_fourth() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend().uses(3), 0, T).unwrap();
        assert_eq!(open.uses, 3);
        let mut requests = vec![];
        for who in 2..=4u8 {
            let r = b.redeem(&open.id, id(who).key(), &join(&code, who, T), T);
            let RedeemReply::Pending { request, .. } = r else {
                panic!("{r:?}")
            };
            requests.push(request);
        }
        assert_eq!(b.pending().len(), 3);
        assert_eq!(
            requests
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3,
            "each person has a request of their own"
        );
        // Every place is taken: a fifth key is refused, a key already in the code still gets its own answer.
        assert_eq!(
            b.redeem(&open.id, id(5).key(), &join(&code, 5, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Used
            }
        );
        let a = b.approve(&requests[0], T + 1).unwrap();
        assert_eq!(a.key, id(2).key());
        assert!(matches!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, T + 2), T + 2),
            RedeemReply::Accepted { .. }
        ));
        assert!(matches!(
            b.redeem(&open.id, id(3).key(), &join(&code, 3, T + 2), T + 2),
            RedeemReply::Pending { .. }
        ));
        // A no gives the place back; the one refused stays refused.
        b.decline(&requests[1], T + 3).unwrap();
        assert_eq!(
            b.redeem(&open.id, id(3).key(), &join(&code, 3, T + 4), T + 4),
            RedeemReply::Refused {
                why: RedeemRefusal::Declined
            }
        );
        assert!(matches!(
            b.redeem(&open.id, id(5).key(), &join(&code, 5, T + 4), T + 4),
            RedeemReply::Pending { .. }
        ));
        assert!(b.revoke(&open.id));
        assert_eq!(
            b.redeem(&open.id, id(6).key(), &join(&code, 6, T + 5), T + 5),
            RedeemReply::Refused {
                why: RedeemRefusal::WrongCode
            }
        );
    }

    #[test]
    fn an_auto_accept_code_for_several_lets_that_many_in_and_no_more() {
        let mut b = book();
        let (code, open) = b
            .create(CodeSpec::friend().auto_accept(true).uses(2), 0, T)
            .unwrap();
        for who in 2..=3u8 {
            let r = b.redeem(&open.id, id(who).key(), &join(&code, who, T), T);
            assert!(matches!(r, RedeemReply::Accepted { .. }), "{r:?}");
        }
        assert_eq!(b.take_events().len(), 2);
        assert_eq!(
            b.redeem(&open.id, id(4).key(), &join(&code, 4, T), T),
            RedeemReply::Refused {
                why: RedeemRefusal::Used
            }
        );
    }

    #[test]
    fn only_a_friend_code_takes_more_than_one_place_and_the_count_is_capped() {
        let mut b = book();
        let (_, one) = b.create(CodeSpec::friend().uses(0), 0, T).unwrap();
        assert_eq!(one.uses, 1);
        let (_, many) = b.create(CodeSpec::friend().uses(250), 0, T).unwrap();
        assert_eq!(many.uses, MAX_USES);
        let (_, dev) = b.create(CodeSpec::device("Home").uses(5), 0, T).unwrap();
        assert_eq!(dev.uses, 1, "a computer is linked one at a time");
    }
    #[test]
    fn blocking_a_key_that_is_waiting_closes_its_place_instead_of_leaving_the_code_pending() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend(), 0, T).unwrap();
        assert!(matches!(
            b.redeem(&open.id, id(2).key(), &join(&code, 2, T), T),
            RedeemReply::Pending { .. }
        ));
        b.block(id(2).key());
        assert!(b.pending().is_empty());
        assert_eq!(
            b.code(&open.id).unwrap().state,
            CodeState::Declined { by: id(2).key() },
            "not pending for ever"
        );
        assert_eq!(b.open_codes(), 0, "the open-code place is free again");
        let (code, open) = b.create(CodeSpec::friend().uses(2), 0, T).unwrap();
        b.redeem(&open.id, id(3).key(), &join(&code, 3, T), T);
        b.block(id(3).key());
        assert_eq!(
            b.redeem(&open.id, id(3).key(), &join(&code, 3, T + 1), T + 1),
            RedeemReply::Refused {
                why: RedeemRefusal::Declined
            }
        );
    }

    #[test]
    fn two_keys_that_share_a_prefix_get_requests_of_their_own() {
        let mut b = book();
        let (code, open) = b.create(CodeSpec::friend().uses(3), 0, T).unwrap();
        let mut ids = vec![];
        for who in [2u8, 3] {
            let RedeemReply::Pending { request, .. } =
                b.redeem(&open.id, id(who).key(), &join(&code, who, T), T)
            else {
                panic!()
            };
            ids.push(request);
        }
        assert!(
            ids.iter()
                .all(|r| r.ends_with(&id(2).key().to_hex()) || r.ends_with(&id(3).key().to_hex())),
            "the whole key is in the id: {ids:?}"
        );
    }

    #[test]
    fn imported_team_code_keeps_rendezvous_and_secret_and_is_idempotent() {
        let mut old = CodeBook::new(id(1), "alex", "Alex");
        let target = Target::Team {
            team_id: "ws-0123456789abcdef0123456789abcdef".into(),
            name: "Studio".into(),
            role: TeamRole::Member,
        };
        let (code, open) = old
            .create(CodeSpec::invitation(target.clone()).auto_accept(true), 0, T)
            .unwrap();
        let mut moved = CodeBook::new(id(9), "alex", "Alex");
        let imported = moved
            .import_team_code(
                code.clone(),
                target.clone(),
                true,
                open.created_at,
                open.expires_at,
                T + 10,
            )
            .unwrap()
            .expect("imported");
        assert_eq!(imported.id, open.id);
        assert_eq!(imported.rendezvous, open.rendezvous);
        assert_eq!(
            moved
                .import_team_code(
                    code.clone(),
                    target.clone(),
                    true,
                    open.created_at,
                    open.expires_at,
                    T + 10,
                )
                .unwrap(),
            None,
            "idempotent"
        );
        assert_eq!(
            moved
                .import_team_code(
                    code.clone(),
                    target.clone(),
                    true,
                    open.created_at,
                    T,
                    T + 10,
                )
                .unwrap(),
            None,
            "expired ignored"
        );
        let friend_code = Code::generate(CodeKind::Friend, 0).unwrap();
        assert_eq!(
            moved.import_team_code(friend_code, target, false, T, T + 1000, T),
            Err(CodeBookError::BadTarget)
        );
        // Joining the moved code on the new host succeeds with the original secret.
        let consent = crate::consent::Consent::acknowledge(&id(2), T);
        let enroll = crate::team::TeamLog::enroll_request(
            &id(2),
            &consent,
            "ws-0123456789abcdef0123456789abcdef",
            "bo",
            "Bo",
            &code.team_secret(),
            T + 20,
        )
        .unwrap();
        let card = Card {
            code: code.rendezvous_key(),
            person_id: "bo".into(),
            name: "Bo".into(),
            addr: None,
            at: T + 20,
            enroll: Some(enroll),
        }
        .sign(&id(2));
        let reply = moved.redeem(
            &imported.id,
            id(2).key(),
            &RedeemStep::join(&code, card),
            T + 20,
        );
        assert!(matches!(reply, RedeemReply::Accepted { .. }), "{reply:?}");
    }
}
