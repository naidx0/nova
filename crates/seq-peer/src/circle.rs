//! A person's device circle (docs/redesign/research/MEMORY-SYNC.md 5 and 6.6): the machine keys that agreed they are
//! the same person, kept as signed entries on every member, the team chain's pattern without a host. A member that
//! approves another computer's device code signs an `Add`; any member may sign a `Remove`. Every entry names the
//! entries its author had (`parents`), so each member folds the same set to the same members in whatever order the
//! entries came. A removal counts when its signer was a member in the removal's own history, whatever came beside it
//! or later (two computers that remove each other both go); it takes out the adds it saw. What a removed device signed
//! that its removal did not see does not count; a removed key comes back only through an `Add` its removal did not see.
//!
//! The memory sync (MEMORY-SYNC S7) reads two more things from it. Each member signs a `Device` entry naming its own
//! device id in the memory log, so a head of that device counts only when that member signed it; a device id two members
//! name is neither's. A `Remove` names how far its signer held each of the removed computer's chains: the operations up
//! to there still count, later ones do not.
//!
//! A person's paper recovery key (recovery.rs) is a member of its own kind: a computer member enrols it with a
//! `Recovery` entry, it never appears among the computers, and its signature counts only on the `Add` of a new
//! computer, so a person who lost every computer can pair a new one with the paper alone. A later `Recovery` replaces
//! it: it retires the enrolments it saw the way a removal takes out the adds it saw.
//!
//! An `Add` says how the computer came in (`via`): a code the person typed and compared, or the person's account (the
//! account's list said so, nobody typed anything), and whether its adder has no screen (`headless`). A computer with
//! no screen never adds one by the account: such an add does not open. A computer the account added waits to be seen
//! until a seen member or the paper key signs a `Seen` of it; the founder, and one a seen member or the paper key
//! added by a code, are seen from the start, and one a waiting computer added by a code waits with it. Each is judged
//! by what its signer was when it signed, so a code's add outlives its signer; a `Seen` holds while its signer stands. A
//! `Seen` is a leaf: no other entry names it, so a computer on an older build that cannot read one never
//! waits on it.
use crate::id::{sha256_hex, Identity, KeyId};
use crate::recovery::RecoveryKey;
use crate::team::Signed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const DOMAIN: &[u8] = b"seq-peer/v1/circle-entry\n";
/// Entries one circle keeps (each add and each remove is one).
pub const MAX_ENTRIES: usize = 128;
/// The longest entry body `open` takes, and the most marks one removal carries.
const MAX_BODY: usize = 2048;
const MAX_MARKS: usize = 16;
/// The most parents `open` takes in one entry.
const MAX_PARENTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CircleOp {
    /// The first entry: the founding computer and its name.
    Found { name: String },
    Add {
        key: KeyId,
        name: String,
        #[serde(default, skip_serializing_if = "Via::is_pair")]
        via: Via,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        headless: bool,
    },
    Remove {
        key: KeyId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        seen: Vec<Mark>,
    },
    /// The signer's own device id in the memory log.
    Device { device: String },
    /// The person's paper recovery key (recovery.rs), an offline member of its own kind: a computer member enrols it
    /// (a later one replaces it), and it may sign only the add of a new computer.
    Recovery { key: KeyId },
    /// A seen member (or the paper key) says the computer the account added is the person's: its runs and reads are
    /// taken on a computer with no screen from then on.
    Seen { key: KeyId },
}

/// How a computer came into the circle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    /// A code the person typed, with the pairing number compared on both screens (and every add from before `via`).
    #[default]
    Pair,
    /// The person's account listed it; nobody typed anything.
    Account,
}

impl Via {
    fn is_pair(&self) -> bool {
        *self == Via::Pair
    }
}

/// The last operation of one device's chain of notes that a removal saw (its `seq` and hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub device: String,
    pub seq: i64,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    parents: Vec<String>,
    at: i64,
    op: CircleOp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Member {
    pub key: KeyId,
    pub name: String,
    /// When it was added, by its adder's clock.
    pub since: i64,
}

/// The enrolled paper recovery key: a member of its own kind, never among the computers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Paper {
    pub key: KeyId,
    /// True when this key is also a computer of the circle (an add of it came beside its enrolment). The enrolment
    /// stands all the same and adds computers once that computer is removed, so `enroll` retires it as any other.
    pub computer: bool,
    /// The computer that enrolled it. A removal of this computer that saw the enrolment retires it (a stolen
    /// computer's own paper key must not stand), so after removing the enroller the person makes a new paper key.
    pub by: KeyId,
    /// When it was enrolled, by its enroller's clock.
    pub since: i64,
    /// The entry that enrolled it: what the paper key signs names it first, and a replacement names it to retire it.
    #[serde(skip)]
    entry: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircleError {
    /// No founding entry, or an entry that does not verify (also an entry of this computer the circle did not take).
    Malformed,
    /// Entries of another circle (another founding entry).
    OtherCircle,
    NotAMember,
    Full,
    /// A removal this computer signed that left its target a member (it did not see one of the target's adds).
    StillMember,
    /// An enrolment this computer signed that left another paper key standing (more enrolments than one entry names,
    /// or one that came beside it). The new key is enrolled; enrol it again until it stands alone.
    OtherPaper,
    /// An add or an enrolment this computer signed that does not count: the key was enrolled (for an add) or added
    /// (for an enrolment) in an entry this one saw, and a key is never both. The enrolments a void enrolment named
    /// are retired all the same. Use a fresh key.
    Clash,
}

#[derive(Debug, Clone)]
pub struct Circle {
    entries: Vec<Signed>,
    parsed: HashMap<String, (KeyId, Entry)>,
    root: String,
    members: BTreeMap<KeyId, Member>,
    removed: HashSet<KeyId>,
    /// For each removed computer, the signer of the counted removal that took it out (the last, in the fold's order).
    removers: HashMap<KeyId, KeyId>,
    /// Device ids in the memory log, by the member that named itself with each.
    devices: BTreeMap<String, KeyId>,
    /// Every naming of a device id that counts in the fold, with its signer (a removed one's and a contested id's too).
    binds: Vec<(String, KeyId)>,
    /// A removed computer's chains, as far as its removal saw them.
    marks: BTreeMap<String, Mark>,
    /// Each member's adds that count and that no counted removal saw: those another key signed first.
    adds: HashMap<KeyId, Vec<String>>,
    /// The paper keys whose enrolment counts and that no replacement saw, in the fold's order: one, unless two
    /// computers enrolled one each without seeing the other (both stand until the next replacement). A key that is
    /// also a computer is kept and marked (`Paper::computer`): its enrolment grants adds whatever its membership.
    papers: Vec<Paper>,
    /// The members the person has seen: the founder, those a seen member or the paper key added by a code, and those
    /// the account added that a seen member or the paper key said `Seen` of.
    seen: HashSet<KeyId>,
}

/// What a key may sign, at signing and in the fold alike: a computer (the entry rests on its add), any entry; the
/// paper recovery key (the entry rests on its enrolment), only the add of a computer and the seen of one.
// TODO(slice 6b): the paper key may also sign the team host handover, once the team chain names its host (team.rs);
// the circle has no host entry to allow here.
fn may_sign(computer: bool, paper: bool, op: &CircleOp) -> bool {
    computer || (paper && matches!(op, CircleOp::Add { .. } | CircleOp::Seen { .. }))
}

/// A device id in the memory log: letters and digits.
fn device_ok(d: &str) -> bool {
    !d.is_empty() && d.len() <= 64 && d.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A mark `open` takes: a device id, a position and a hash.
fn mark_ok(m: &Mark) -> bool {
    device_ok(&m.device)
        && m.seq > 0
        && m.hash.len() == 64
        && m.hash.chars().all(|c| c.is_ascii_hexdigit())
}

fn hash(s: &Signed) -> String {
    sha256_hex(&[b"seq-peer/v1/circle-hash\n", &s.key.0, s.body.as_bytes()])
}

fn open(s: &Signed) -> Option<(String, KeyId, Entry)> {
    if s.body.len() > MAX_BODY || !s.check(DOMAIN) {
        return None;
    }
    let e: Entry = crate::json_from_str(&s.body).ok()?;
    let name_ok = |n: &str| crate::social::plain_line(n, crate::social::MAX_NAME_CHARS);
    let ok = e.parents.len() <= MAX_PARENTS
        && e.parents.iter().all(|p| p.len() == 64)
        && match &e.op {
            CircleOp::Found { name } => e.parents.is_empty() && name_ok(name),
            CircleOp::Add {
                name,
                via,
                headless,
                ..
            } => !e.parents.is_empty() && name_ok(name) && !(*headless && *via == Via::Account),
            CircleOp::Remove { seen, .. } => {
                !e.parents.is_empty() && seen.len() <= MAX_MARKS && seen.iter().all(mark_ok)
            }
            CircleOp::Device { device } => !e.parents.is_empty() && device_ok(device),
            CircleOp::Recovery { .. } | CircleOp::Seen { .. } => !e.parents.is_empty(),
        };
    ok.then(|| (hash(s), s.key, e))
}

impl Circle {
    /// A new circle with this computer as its one member.
    pub fn found(id: &Identity, name: &str, now: i64) -> Circle {
        let op = CircleOp::Found {
            name: name.trim().into(),
        };
        let e = Entry {
            parents: vec![],
            at: now,
            op,
        };
        let s = Signed::make(id, DOMAIN, crate::json_to_string(&e).unwrap_or_default());
        Circle::from_entries(&[s]).expect("a founding entry this machine signed")
    }

    /// A circle from its entries, each checked (any order).
    pub fn from_entries(entries: &[Signed]) -> Result<Circle, CircleError> {
        let roots: HashSet<String> = entries
            .iter()
            .filter_map(open)
            .filter(|(_, _, e)| e.parents.is_empty())
            .map(|(h, ..)| h)
            .collect();
        if roots.len() != 1 {
            return Err(if roots.is_empty() {
                CircleError::Malformed
            } else {
                CircleError::OtherCircle
            });
        }
        let mut c = Circle {
            entries: vec![],
            parsed: HashMap::new(),
            root: roots.into_iter().next().unwrap_or_default(),
            members: BTreeMap::new(),
            removed: HashSet::new(),
            removers: HashMap::new(),
            devices: BTreeMap::new(),
            binds: vec![],
            marks: BTreeMap::new(),
            adds: HashMap::new(),
            papers: vec![],
            seen: HashSet::new(),
        };
        c.merge(entries)?;
        Ok(c)
    }

    /// The circle's id: the hash of its founding entry.
    pub fn id(&self) -> &str {
        &self.root
    }

    pub fn entries(&self) -> &[Signed] {
        &self.entries
    }

    pub fn members(&self) -> impl Iterator<Item = &Member> {
        self.members.values()
    }

    pub fn is_member(&self, key: &KeyId) -> bool {
        self.members.contains_key(key)
    }

    /// A member the person has seen: the founder, one a seen member or the paper key added by a code, or one the account
    /// added that a seen member or the paper key said `Seen` of. Never true for a key that is not a member.
    pub fn is_seen(&self, key: &KeyId) -> bool {
        self.seen.contains(key)
    }

    /// Removed and not added again; never true for a key that was not in (no add of it counts or counted when a
    /// removal that still stands took it out).
    pub fn was_removed(&self, key: &KeyId) -> bool {
        self.removed.contains(key)
    }

    /// The member that named itself with this device id in the memory log (none when two did).
    pub fn device_key(&self, device: &str) -> Option<KeyId> {
        self.devices.get(device).copied()
    }

    /// The device ids a computer named itself with (a removed one's too).
    pub fn devices_of(&self, key: &KeyId) -> Vec<String> {
        let mut v: Vec<String> = self
            .parsed
            .values()
            .filter_map(|(a, e)| match &e.op {
                CircleOp::Device { device } if a == key => Some(device.clone()),
                _ => None,
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// How far a removed computer's chain counts: the last operation its removal saw.
    pub fn mark(&self, device: &str) -> Option<&Mark> {
        self.marks.get(device)
    }

    /// Name this computer's device id in the memory log, once: again only when its earlier naming does not count
    /// (a removal that did not see it made it void for good). True when an entry was added; an error when the circle
    /// did not take it or the naming does not count after it.
    pub fn bind(&mut self, by: &Identity, device: &str, now: i64) -> Result<bool, CircleError> {
        let me = (device.to_string(), by.key());
        if !device_ok(device) || self.binds.contains(&me) {
            return Ok(false);
        }
        let op = CircleOp::Device {
            device: device.into(),
        };
        self.append(by, self.parents(&by.key(), vec![], None), op, now)?;
        // As `add` checks: a naming that does not count (it rests on no add of its signer) is not reported as one.
        if !self.binds.contains(&me) {
            return Err(CircleError::NotAMember);
        }
        Ok(true)
    }

    /// The paper recovery key, when one is enrolled: an offline member of its own kind, never among `members`. When
    /// several stand, the last in the fold's order whose key is not also a computer. `papers` is the complete list.
    pub fn recovery(&self) -> Option<&Paper> {
        self.papers.iter().rfind(|p| !p.computer)
    }

    /// Every enrolment that stands, in the fold's order, whatever its key's membership (`computer` marks a key that
    /// is also a computer): each of their keys adds a computer, a marked one once that computer is removed. More
    /// than one key here means another computer enrolled one beside this computer's; `enroll` retires them all.
    pub fn papers(&self) -> &[Paper] {
        &self.papers
    }

    fn is_paper(&self, key: &KeyId) -> bool {
        self.papers.iter().any(|p| p.key == *key)
    }

    /// The key that signed `key`'s add — its sponsor, the computer a just-joined machine links first. None
    /// for the founder (it was never added) or a key the circle never added.
    pub fn adder_of(&self, key: &KeyId) -> Option<KeyId> {
        self.parsed
            .values()
            .find(|(_, e)| matches!(&e.op, CircleOp::Add { key: k, .. } if k == key))
            .map(|(by, _)| *by)
    }

    /// The computer whose counted removal took `key` out (the last, in the fold's order), other than `key` itself:
    /// the computer a removed machine says ended its link. None when `key` is not removed, or removed itself.
    pub fn remover_of(&self, key: &KeyId) -> Option<KeyId> {
        self.removers.get(key).copied()
    }

    /// Enrol a paper recovery key (signed by `by`, a computer member); it replaces any earlier one. False only when it
    /// is the one paper key already (so any `Ok` means no other enrolment stands); `Clash` when the key is a computer
    /// of the circle or the enrolment did not count. Its parents: one add
    /// of `by` that counts, then the enrolments that stand (a computer's key's too; those other computers signed
    /// first, `MAX_PARENTS` in all), then heads (as `remove` names its target's adds), so it counts and retires what
    /// it names whatever the heads hold. As `remove` reports `StillMember`: `OtherPaper` when another enrolment of
    /// any kind still stands after it (more than 15 stood, or one came beside it); the same call again names the
    /// rest, until it is `Ok(true)`.
    pub fn enroll(&mut self, by: &Identity, paper: KeyId, now: i64) -> Result<bool, CircleError> {
        let alone = |c: &Circle| c.papers.iter().all(|p| p.key == paper);
        // A computer's key is never enrolled, and saying "nothing to do" for it would hide a sheet that still stands
        // (round 3 review, N1): any `Ok` from here means no other key's enrolment stands.
        if self.is_member(&paper) {
            return Err(CircleError::Clash);
        }
        if self.is_paper(&paper) && alone(self) {
            return Ok(false);
        }
        let mut old: Vec<&Paper> = self.papers.iter().collect();
        old.sort_by_key(|p| p.by == by.key());
        let old = old.into_iter().map(|p| p.entry.clone()).collect();
        let op = CircleOp::Recovery { key: paper };
        self.append(by, self.parents(&by.key(), old, None), op, now)?;
        // An enrolment a member signs on its own add counts unless the key clashes (see `fold`).
        if !self.is_paper(&paper) {
            return Err(CircleError::Clash);
        }
        if !alone(self) {
            return Err(CircleError::OtherPaper);
        }
        Ok(true)
    }

    /// Add a new computer with the paper key alone, for a person who lost every computer. Refused unless it is the
    /// enrolled paper key. The add names the key's enrolment first, so it counts whatever the heads hold.
    pub fn recover(
        &mut self,
        paper: &RecoveryKey,
        key: KeyId,
        name: &str,
        now: i64,
    ) -> Result<bool, CircleError> {
        self.add(paper.identity(), key, name, now)
    }

    /// Take the entries this circle lacks. True when something changed; nothing changes on `Err`.
    pub fn merge(&mut self, entries: &[Signed]) -> Result<bool, CircleError> {
        let mut new = vec![];
        let mut seen = HashSet::new();
        for s in entries {
            let Some((h, key, e)) = open(s) else { continue };
            if e.parents.is_empty() && h != self.root {
                return Err(CircleError::OtherCircle);
            }
            if !self.parsed.contains_key(&h) && seen.insert(h.clone()) {
                new.push((h, key, e, s.clone()));
            }
        }
        if new.is_empty() {
            return Ok(false);
        }
        for (h, key, e, s) in new {
            if self.entries.len() >= MAX_ENTRIES {
                break;
            }
            self.parsed.insert(h, (key, e));
            self.entries.push(s);
        }
        self.fold();
        Ok(true)
    }

    /// Add another computer (signed by `by`, a member or the paper key). False when it is a member already; `Clash`
    /// when the key is an enrolled paper key, or the add does not count (the key was enrolled in an entry it saw).
    pub fn add(
        &mut self,
        by: &Identity,
        key: KeyId,
        name: &str,
        now: i64,
    ) -> Result<bool, CircleError> {
        self.add_as(by, key, name, Via::Pair, false, now)
    }

    /// [`Circle::add`], saying how the computer came in and whether `by` has no screen. A computer with no screen
    /// adding one by the account is refused (`Malformed`: such an entry does not open on any member).
    pub fn add_as(
        &mut self,
        by: &Identity,
        key: KeyId,
        name: &str,
        via: Via,
        headless: bool,
        now: i64,
    ) -> Result<bool, CircleError> {
        if self.is_member(&key) {
            return Ok(false);
        }
        // The paper key is never made a computer: say so, do not read as "already a member".
        if self.is_paper(&key) {
            return Err(CircleError::Clash);
        }
        let op = CircleOp::Add {
            key,
            name: name.trim().into(),
            via,
            headless,
        };
        self.append(by, self.parents(&by.key(), vec![], None), op, now)?;
        // An add its signer rests on its own add or enrolment counts unless the key clashes (see `fold`).
        if !self.is_member(&key) {
            return Err(CircleError::Clash);
        }
        Ok(true)
    }

    /// Say the member `key` the account added is seen (signed by `by`, a seen member or the paper key). It names the
    /// adds of `key` that count, so it holds for them and not for a later add. False when `key` is no member or is
    /// seen already (no entry: the cap is spent only on account adds); `NotAMember` when `by` may not say it.
    pub fn see(&mut self, by: &Identity, key: &KeyId, now: i64) -> Result<bool, CircleError> {
        if !self.is_member(key) || self.is_seen(key) {
            return Ok(false);
        }
        if !self.is_seen(&by.key()) && !self.is_paper(&by.key()) {
            return Err(CircleError::NotAMember);
        }
        let its = self.adds.get(key).cloned().unwrap_or_default();
        let op = CircleOp::Seen { key: *key };
        self.append(by, self.parents(&by.key(), its, None), op, now)?;
        if !self.is_seen(key) {
            return Err(CircleError::Malformed);
        }
        Ok(true)
    }

    /// Remove a member (signed by `by`, a member), naming how far `by` holds its chains of notes (`seen`). False when
    /// it is not one; an error when the circle did not take the removal or the target is still a member after it.
    ///
    /// The removal always fits what `open` takes: of `seen` it keeps the marks that open, one per device id (its
    /// lowest), the lowest device ids first, at most `MAX_MARKS`, and fewer while the entry (with the parents it
    /// names) would be longer than `MAX_BODY`. A mark left out costs only that chain: with no mark the memory sync
    /// takes nothing more of a removed computer's chain, so its notes from before the removal that another computer
    /// lacks no longer reach it. The computer is removed all the same.
    ///
    /// Its parents (ticket 971, W5): one add of `by` that counts, then the adds of the target that count (those
    /// another key signed first, the deepest first, without an add that a parent named before it already holds: the
    /// removal sees that one anyway), then heads, `MAX_PARENTS` in all: first the heads the target did not sign, then
    /// its own, the lowest hash first in each (a signer can grind a hash, so the target's heads do not push out the
    /// others; heads it signs with another key are not told apart). So the removal counts and takes the target out
    /// whatever the heads hold: heads the target minted cannot hide its add. An add of the target by the target that
    /// is not named is void once the removal counts (it rests on adds the removal saw).
    ///
    /// A head left out puts the removal beside the entries under it, and what the target signed there does not
    /// count. That includes its add of another computer: a computer the target added under a head left out goes out
    /// together with the target, with all it signed, is not marked removed, and this still returns `Ok(true)` (the
    /// caller learns only that the target went). The target can force it by signing on top of that computer's
    /// entries, so that every head is its own. What other members signed there, resting on adds the target did not
    /// sign, stands. With more than 15 counted adds of the target by other keys, none of them under another, it is
    /// `StillMember`.
    pub fn remove(
        &mut self,
        by: &Identity,
        key: &KeyId,
        mut seen: Vec<Mark>,
        now: i64,
    ) -> Result<bool, CircleError> {
        if !self.is_member(key) {
            return Ok(false);
        }
        seen.retain(mark_ok);
        seen.sort_by(|a, b| (&a.device, a.seq, &a.hash).cmp(&(&b.device, b.seq, &b.hash)));
        seen.dedup_by(|later, first| later.device == first.device);
        seen.truncate(MAX_MARKS);
        let op = CircleOp::Remove { key: *key, seen };
        let mut its = self.adds.get(key).cloned().unwrap_or_default();
        its.reverse();
        its.sort_by_key(|h| self.parsed[h].0 == *key);
        let mut e = Entry {
            parents: self.parents(&by.key(), its, Some(key)),
            at: now,
            op,
        };
        while crate::json_to_string(&e).is_ok_and(|b| b.len() > MAX_BODY) {
            let CircleOp::Remove { seen, .. } = &mut e.op else {
                break;
            };
            if seen.pop().is_none() {
                break;
            }
        }
        self.append(by, e.parents, e.op, now)?;
        // As `add` checks: a removal that did not see one of the target's adds (more adds than an entry names, or one
        // that came beside it) left it in, and is not reported as a removal.
        if self.is_member(key) {
            return Err(CircleError::StillMember);
        }
        Ok(true)
    }

    fn append(
        &mut self,
        by: &Identity,
        parents: Vec<String>,
        op: CircleOp,
        now: i64,
    ) -> Result<(), CircleError> {
        let key = by.key();
        if !may_sign(self.is_member(&key), self.is_paper(&key), &op) {
            return Err(CircleError::NotAMember);
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(CircleError::Full);
        }
        let e = Entry {
            parents,
            at: now,
            op,
        };
        let s = Signed::make(by, DOMAIN, crate::json_to_string(&e).unwrap_or_default());
        let h = hash(&s);
        self.merge(&[s]).map_err(|_| CircleError::Malformed)?;
        // Fail closed: an entry the circle did not take (it does not open) is not a change that happened.
        if self.parsed.contains_key(&h) {
            Ok(())
        } else {
            Err(CircleError::Malformed)
        }
    }

    /// The parents of a new entry `by` signs: one add of `by` that counts (for the paper key, its enrolment), then
    /// `named`, then the lowest heads (those `last` signed after the others), `MAX_PARENTS` in all, without an entry
    /// that a parent chosen before it already holds. An entry counts only when it rests on an add of its signer (the founding entry is its signer's), and
    /// the 16 lowest heads may hold none: another computer can mint heads and grind their hashes. So the add is named
    /// itself, and what a member signs here counts whatever the heads hold.
    fn parents(&self, by: &KeyId, named: Vec<String>, last: Option<&KeyId>) -> Vec<String> {
        // `h` and every entry under it.
        fn under(c: &Circle, h: &str, seen: &mut HashSet<String>) {
            if seen.insert(h.to_string()) {
                for p in c.parsed.get(h).into_iter().flat_map(|(_, e)| &e.parents) {
                    under(c, p, seen);
                }
            }
        }
        let paper = || self.papers.iter().find(|p| p.key == *by);
        let own = self.adds.get(by).and_then(|v| v.first()).cloned();
        let own = own.or_else(|| Some(paper()?.entry.clone()));
        let (mut out, mut seen) = (vec![], HashSet::new());
        for h in own.into_iter().chain(named).chain(self.heads_last(last)) {
            if out.len() < MAX_PARENTS && !seen.contains(&h) {
                under(self, &h, &mut seen);
                out.push(h);
            }
        }
        out
    }

    /// The 16 lowest heads.
    #[cfg(test)]
    fn heads(&self) -> Vec<String> {
        self.heads_last(None)
    }

    /// The entries no other entry names: what a new entry builds on. Only entries the fold orders name and are
    /// named: one that waits for a parent (which may never come) takes no head away. A `Seen` is never one, and what
    /// only a `Seen` names still is: no entry rests on a `Seen`. At most `MAX_PARENTS`: those `last` did not sign
    /// first, then the lowest hash.
    fn heads_last(&self, last: Option<&KeyId>) -> Vec<String> {
        let order = self.order();
        let leaf = |h: &String| matches!(self.parsed[h].1.op, CircleOp::Seen { .. });
        let named: HashSet<&String> = order
            .iter()
            .filter(|h| !leaf(h))
            .flat_map(|h| &self.parsed[h].1.parents)
            .collect();
        let mut v: Vec<String> = order
            .iter()
            .filter(|h| !named.contains(*h) && !leaf(h))
            .cloned()
            .collect();
        v.sort();
        v.sort_by_key(|h| last == Some(&self.parsed[h].0));
        v.truncate(MAX_PARENTS);
        v
    }

    /// Every entry whose parents are all here, by depth and then hash.
    fn order(&self) -> Vec<String> {
        fn depth(c: &Circle, h: &str, memo: &mut HashMap<String, Option<usize>>) -> Option<usize> {
            if let Some(d) = memo.get(h) {
                return *d;
            }
            let d = match c.parsed.get(h) {
                Some((_, e)) if e.parents.is_empty() => (h == c.root).then_some(0),
                Some((_, e)) => e
                    .parents
                    .iter()
                    .map(|p| depth(c, p, memo))
                    .try_fold(0, |m, d| d.map(|d| m.max(d + 1))),
                None => None,
            };
            memo.insert(h.to_string(), d);
            d
        }
        let mut memo = HashMap::new();
        let mut v: Vec<(usize, &String)> = self
            .parsed
            .keys()
            .filter_map(|h| depth(self, h, &mut memo).map(|d| (d, h)))
            .collect();
        v.sort();
        v.into_iter().map(|(_, h)| h.clone()).collect()
    }

    /// Which entries count (ticket 945, amendment 2). A removal counts when its signer is a member in the circle
    /// folded from the removal's own ancestors: a fact of its history that nothing beside it or after it changes, so
    /// two computers that remove each other both go. A removal takes out the adds of its target that it saw. Any
    /// other entry counts when it rests on a counted add of its signer among its ancestors, unless a counted removal
    /// of its signer saw that add and did not see the entry (the entry is beside the removal or on top of it). One
    /// pass, no tie-break: every set of entries, in any order, folds to the same circle, and an entry signed by a
    /// computer that is not a member never adds one.
    ///
    /// The paper key (design 945-circle-rule.md, W4 and "935 port"): a `Recovery` enrols its key as any other entry of
    /// its signer counts, and retires the enrolments it saw as a removal takes out adds: when its signer is a member
    /// in its own history, whether or not its own enrolment counts. So a backdated removal of the computer that
    /// replaced a paper key voids the new key and still does not bring the old one back. A counted removal of a
    /// computer retires the enrolments that computer signed and the removal saw, on the same terms (935 round 2): a
    /// removed computer's own paper key does not stand. An `Add` the paper key signs counts when it rests on a counted
    /// enrolment of that key that no such `Recovery` or removal saw without seeing the add.
    fn fold(&mut self) {
        let order = self.order();
        let n = order.len();
        let at: HashMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(i, h)| (h.as_str(), i))
            .collect();
        let es: Vec<&(KeyId, Entry)> = order.iter().map(|h| &self.parsed[h]).collect();
        // Each entry's ancestors as a bitset over the order (a parent always sorts before its child).
        let mut anc = vec![0u128; n];
        for i in 0..n {
            for p in &es[i].1.parents {
                let j = at[p.as_str()];
                anc[i] |= anc[j] | bit(j);
            }
        }
        // By key: the entries that add it (the founding entry adds its signer), those that remove it, and those that
        // enrol it as the paper key.
        let mut by_key: HashMap<KeyId, (u128, u128, u128)> = HashMap::new();
        for (i, (author, e)) in es.iter().enumerate() {
            match &e.op {
                CircleOp::Found { .. } => by_key.entry(*author).or_default().0 |= bit(i),
                CircleOp::Add { key, .. } => by_key.entry(*key).or_default().0 |= bit(i),
                CircleOp::Remove { key, .. } => by_key.entry(*key).or_default().1 |= bit(i),
                CircleOp::Recovery { key } => by_key.entry(*key).or_default().2 |= bit(i),
                CircleOp::Device { .. } | CircleOp::Seen { .. } => {}
            }
        }
        let of = |k: &KeyId| by_key.get(k).copied().unwrap_or_default();
        let removals = (0..n)
            .filter(|&i| matches!(es[i].1.op, CircleOp::Remove { .. }))
            .fold(0, |m, i| m | bit(i));
        let recoveries = by_key.values().fold(0, |m, k| m | k.2);
        // For each entry: the adds and the enrolments of its signer among its ancestors, and every removal of its
        // signer.
        let own: Vec<(u128, u128, u128)> = (0..n)
            .map(|i| {
                let (a, r, p) = of(&es[i].0);
                (a & anc[i], r, p & anc[i])
            })
            .collect();
        // The adds of `k` among the counted entries `ok` that none of the counted removals `rv` saw.
        let alive = |k: &KeyId, ok: u128, rv: u128| {
            let (a, r, _) = of(k);
            ones(a & ok)
                .filter(|&a| ones(r & rv).all(|r| anc[r] & bit(a) == 0))
                .fold(0, |m, a| m | bit(a))
        };
        // What retires enrolment `e` when it saw it, of the entries in `rv`: every `Recovery`, and every removal of
        // the computer that signed `e`.
        let retirers = |e: usize, rv: u128| (recoveries | of(&es[e].0).1) & rv;
        // Entry `i` rests on a counted add of its signer that no counted removal saw without seeing `i` too; or, for
        // what the paper key may sign, on a counted enrolment of its signer that none of its retirers in `rv` saw
        // without seeing `i` too.
        let rests = |i: usize, ok: u128, rv: u128| {
            let (adds, rms, enrols) = own[i];
            let on = |grants: u128, takers: &dyn Fn(usize) -> u128| {
                ones(grants & ok)
                    .any(|a| ones(takers(a)).all(|r| anc[r] & bit(a) == 0 || anc[r] & bit(i) != 0))
            };
            let (computer, paper) = (on(adds, &|_| rms & rv), on(enrols, &|e| retirers(e, rv)));
            may_sign(computer, paper, &es[i].1.op)
        };
        // A computer is never made of a paper key, nor a paper key of a computer: an add of a key does not count on
        // top of ANY enrolment of it, nor an enrolment on top of any add of it, counted or not. A fact of the entry's
        // own ancestors, so nothing later changes it (under a rule that read only counted entries, an
        // add slept beneath an enrolment and woke when a backdated removal voided the enrolment).
        let clash = |i: usize| match &es[i].1.op {
            CircleOp::Add { key, .. } => of(key).2 & anc[i] != 0,
            CircleOp::Recovery { key } => of(key).0 & anc[i] != 0,
            _ => false,
        };
        // The entries of `view` (a set closed under ancestors) that count, given its counted removals and the
        // `Recovery` entries that retire what they saw (`rv`).
        let counted_in = |view: u128, rv: u128| {
            let mut ok = view & (1 | (rv & removals));
            for i in ones(view & !removals & !1) {
                if rests(i, ok, rv) && !clash(i) {
                    ok |= bit(i);
                }
            }
            ok
        };
        // A removal counts when its signer is a member in the fold of its own ancestors (they sort before it). A
        // `Recovery` retires the enrolments it saw on the same terms.
        let mut rv = 0u128;
        for i in ones(removals | recoveries) {
            let seen = rv & anc[i];
            if alive(&es[i].0, counted_in(anc[i], seen), seen) != 0 {
                rv |= bit(i);
            }
        }
        let all = if n == 128 { u128::MAX } else { bit(n) - 1 };
        let counted = counted_in(all, rv);
        // A key whose every add went void later still reads removed when a counted removal took it out while it was
        // in: the removal's own history has it as a member, and the removal rests on its signer's add as any other
        // entry must (so a removed computer's backdated add and removal of a key mark nothing).
        let taken_out = |k: &KeyId| {
            ones(of(k).1 & rv).any(|r| {
                let seen = rv & anc[r];
                rests(r, counted, rv) && alive(k, counted_in(anc[r], seen), seen) != 0
            })
        };
        let mut members = BTreeMap::new();
        let mut removed = HashSet::new();
        let mut removers = HashMap::new();
        let mut adds = HashMap::new();
        for (k, &(a, r, _)) in &by_key {
            let mut live: Vec<usize> = ones(alive(k, counted, rv)).collect();
            match live.first().copied() {
                Some(i) => {
                    let name = match &es[i].1.op {
                        CircleOp::Found { name } | CircleOp::Add { name, .. } => name.clone(),
                        _ => String::new(),
                    };
                    members.insert(
                        *k,
                        Member {
                            key: *k,
                            name,
                            since: es[i].1.at,
                        },
                    );
                    live.sort_by_key(|&a| es[a].0 == *k);
                    adds.insert(*k, live.iter().map(|&a| order[a].clone()).collect());
                }
                // Removed is for a key that was in: one with an add that counts, or one taken out while it was in.
                // A removal of a key nobody added (or that only a void entry added) marks nothing.
                None if r & rv != 0 && (a & counted != 0 || taken_out(k)) => {
                    removed.insert(*k);
                    // The removals that took it out, as `taken_out` reads them; another computer's, the last of them.
                    let took = ones(r & rv).filter(|&x| {
                        let seen = rv & anc[x];
                        es[x].0 != *k
                            && rests(x, counted, rv)
                            && alive(k, counted_in(anc[x], seen), seen) != 0
                    });
                    if let Some(x) = took.last() {
                        removers.insert(*k, es[x].0);
                    }
                }
                None => {}
            }
        }
        let mut named: Vec<(String, KeyId)> = vec![];
        let mut held: Vec<(KeyId, Mark)> = vec![];
        for i in ones(counted) {
            match &es[i].1.op {
                CircleOp::Device { device } => named.push((device.clone(), es[i].0)),
                CircleOp::Remove { key, seen } => {
                    // A mark counts for a device id the removed computer named in an entry its removal saw.
                    for m in seen {
                        let saw = ones(anc[i] & counted).any(|d| {
                            es[d].0 == *key && matches!(&es[d].1.op, CircleOp::Device { device } if *device == m.device)
                        });
                        if saw {
                            held.push((*key, m.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        // A device id counts for the one member that named it; two members naming one id leave it to neither.
        let mut devices: BTreeMap<String, Option<KeyId>> = BTreeMap::new();
        for (d, k) in named.iter().filter(|(_, k)| members.contains_key(k)) {
            let e = devices.entry(d.clone()).or_insert(Some(*k));
            if *e != Some(*k) {
                *e = None;
            }
        }
        // A mark holds back only a removed computer's chain: never one a member named (a claim it made of another's
        // id before its removal). Several removals marking one chain: the lowest mark holds, so a backdated removal
        // cannot extend what counts of a removed computer's notes.
        let mut marks: BTreeMap<String, Mark> = BTreeMap::new();
        for (k, m) in held {
            if !removed.contains(&k) || devices.contains_key(&m.device) {
                continue;
            }
            let lower = marks
                .get(&m.device)
                .is_some_and(|have| (have.seq, &have.hash) <= (m.seq, &m.hash));
            if !lower {
                marks.insert(m.device.clone(), m);
            }
        }
        // The paper keys: the enrolments that count and that none of their retirers in `rv` saw. A computer's key too,
        // marked: `rests` grants its adds whatever its membership, so `enroll` must see it to retire it (935 round 3,
        // review F1: left out here, it stood unseen behind an `Ok(true)` and added a computer later).
        self.papers = ones(counted & recoveries)
            .filter(|&e| ones(retirers(e, rv)).all(|r| anc[r] & bit(e) == 0))
            .filter_map(|e| match &es[e].1.op {
                CircleOp::Recovery { key } => Some(Paper {
                    key: *key,
                    computer: members.contains_key(key),
                    by: es[e].0,
                    since: es[e].1.at,
                    entry: order[e].clone(),
                }),
                _ => None,
            })
            .collect();
        // Seen, judged by what each entry's signer was when it signed: the founding vouches; so does a code's add or a
        // `Seen` that the paper key signed, or that a computer signed while the person had seen it, and an enrolment a
        // computer signed while the person had seen it. Seen then: an add of it that vouches in the entry's history,
        // or a `Seen` of it that vouches, saw an add of it the entry rests on, and does not hold the entry in its own
        // history (a `Seen` is a leaf, in no entry's history, and hangs on the heads, so what came before it is in its
        // history), with no removal in the entry's history taking that add out. The paper key speaks only through an
        // enrolment that vouches and stands at the entry, so a key a computer that waits enrolled sees nobody. An
        // account's add never vouches. Grown until nothing changes, so the order the entries came in does not matter.
        let mut says: HashMap<KeyId, u128> = HashMap::new();
        for i in ones(counted) {
            if let CircleOp::Seen { key } = &es[i].1.op {
                *says.entry(*key).or_default() |= bit(i);
            }
        }
        let said = |k: &KeyId| says.get(k).copied().unwrap_or_default();
        let mut vouch = 0u128;
        loop {
            let mut grew = vouch;
            for i in ones(counted & !vouch) {
                let by = &es[i].0;
                let (adds, rms, enrols) = of(by);
                let stands = |x: usize| ones(rms & rv & anc[i]).all(|r| anc[r] & bit(x) == 0);
                let seen_then = || {
                    ones(adds & anc[i] & vouch).any(stands)
                        || ones(said(by) & vouch).any(|y| {
                            anc[y] & bit(i) == 0
                                && ones(adds & anc[y] & anc[i] & counted).any(stands)
                        })
                };
                // A counted enrolment of the signer in the entry's history that vouches, and that none of its
                // retirers saw without seeing the entry too (as `rests` reads it).
                let paper = ones(enrols & anc[i] & counted & vouch).any(|e| {
                    ones(retirers(e, rv)).all(|r| anc[r] & bit(e) == 0 || anc[r] & bit(i) != 0)
                });
                let ok = match &es[i].1.op {
                    CircleOp::Found { .. } => true,
                    CircleOp::Add { via, .. } => paper || (*via == Via::Pair && seen_then()),
                    CircleOp::Seen { .. } | CircleOp::Recovery { .. } => paper || seen_then(),
                    _ => false,
                };
                if ok {
                    grew |= bit(i);
                }
            }
            if grew == vouch {
                break;
            }
            vouch = grew;
        }
        let seen: HashSet<KeyId> = (members.keys())
            .filter(|k| {
                let live = alive(k, counted, rv);
                live & vouch != 0 || ones(said(k) & vouch).any(|y| live & anc[y] != 0)
            })
            .copied()
            .collect();
        self.seen = seen;
        self.marks = marks;
        self.binds = named;
        self.devices = devices
            .into_iter()
            .filter_map(|(d, k)| k.map(|k| (d, k)))
            .collect();
        self.members = members;
        self.removed = removed;
        self.removers = removers;
        self.adds = adds;
    }
}

const _: () = assert!(
    MAX_ENTRIES <= 128,
    "the fold keeps ancestors as a u128 bitset"
);

fn bit(i: usize) -> u128 {
    1u128 << i
}

/// The set bits of `m`, lowest first.
fn ones(mut m: u128) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        (m != 0).then(|| {
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            i
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Identity {
        Identity::from_seed(&[n; 32])
    }

    fn keys(c: &Circle) -> Vec<KeyId> {
        c.members().map(|m| m.key).collect()
    }

    #[test]
    fn every_order_of_the_entries_folds_to_the_same_members() {
        let (a, b, c, d) = (id(1), id(2), id(3), id(4));
        let mut on_a = Circle::found(&a, "Home", 1);
        assert!(on_a.add(&a, b.key(), "Laptop", 2).unwrap());
        let mut on_b = Circle::from_entries(on_a.entries()).unwrap();
        assert!(on_b.add(&b, c.key(), "Phone", 3).unwrap());
        assert!(on_b.add(&b, d.key(), "Studio", 4).unwrap());
        assert!(on_b.remove(&b, &d.key(), vec![], 5).unwrap());
        let all = on_b.entries().to_vec();
        let want = keys(&on_b);
        assert_eq!(want.len(), 3);
        let mut rev = all.clone();
        rev.reverse();
        for set in [
            all.clone(),
            rev,
            vec![
                all[3].clone(),
                all[0].clone(),
                all[4].clone(),
                all[2].clone(),
                all[1].clone(),
            ],
        ] {
            assert_eq!(keys(&Circle::from_entries(&set).unwrap()), want);
        }
        assert!(on_a.merge(&all).unwrap());
        assert!(!on_a.merge(&all).unwrap(), "nothing new the second time");
        assert_eq!(keys(&on_a), want);
        assert!(on_a.was_removed(&d.key()) && !on_a.is_member(&d.key()));
        // An entry whose parent has not arrived waits.
        let mut early = Circle::from_entries(&all[..1]).unwrap();
        early.merge(&all[2..3]).unwrap();
        assert!(!early.is_member(&c.key()));
        early.merge(&all[1..2]).unwrap();
        assert!(early.is_member(&c.key()));
        // The same with a paper key enrolled and a computer it added.
        let (key, _) = paper(7);
        assert!(on_a.enroll(&a, key.key(), 6).unwrap());
        assert!(on_a.recover(&key, id(5).key(), "Tablet", 7).unwrap());
        assert_eq!(keys(&on_a).len(), 4);
        same_every_order(&on_a);
    }

    #[test]
    fn only_members_sign_and_a_changed_or_foreign_entry_is_refused() {
        let (a, b, eve) = (id(1), id(2), id(9));
        let mut c = Circle::found(&a, "Home", 1);
        assert_eq!(
            c.add(&eve, eve.key(), "Eve", 2),
            Err(CircleError::NotAMember)
        );
        // Eve signs an entry at the right place: it does not count.
        let forged = Entry {
            parents: c.heads(),
            at: 2,
            op: CircleOp::Add {
                key: eve.key(),
                name: "Eve".into(),
                via: Via::Pair,
                headless: false,
            },
        };
        let s = Signed::make(&eve, DOMAIN, crate::json_to_string(&forged).unwrap());
        assert!(c.merge(&[s]).unwrap());
        assert!(!c.is_member(&eve.key()));
        // Positive control: Home's own add counts.
        assert!(c.add(&a, b.key(), "Laptop", 3).unwrap());
        let mut changed = c.entries().last().unwrap().clone();
        changed.body = changed.body.replace("Laptop", "Thief");
        let mut fresh = Circle::found(&a, "Home", 1);
        assert!(
            !fresh.merge(&[changed]).unwrap(),
            "a changed entry does not verify"
        );
        let other = Circle::found(&b, "Laptop", 1);
        assert_eq!(
            c.clone().merge(other.entries()),
            Err(CircleError::OtherCircle)
        );
        assert_eq!(
            Circle::from_entries(&[]).err(),
            Some(CircleError::Malformed)
        );
    }

    #[test]
    fn a_device_id_counts_for_the_member_that_named_it_and_a_second_claim_leaves_it_to_neither() {
        let (a, b) = (id(1), id(2));
        let mut c = Circle::found(&a, "Home", 1);
        c.add(&a, b.key(), "Laptop", 2).unwrap();
        assert!(c.bind(&a, "da", 3).unwrap());
        assert!(!c.bind(&a, "da", 4).unwrap(), "named once");
        assert!(c.bind(&b, "db", 4).unwrap());
        assert!(!c.bind(&b, "not plain!", 4).unwrap());
        assert_eq!(
            (c.device_key("da"), c.device_key("db"), c.device_key("dc")),
            (Some(a.key()), Some(b.key()), None)
        );
        // The laptop (taken over) names the home computer's device id too: it is neither's now, on every member.
        assert!(c.bind(&b, "da", 5).unwrap());
        assert_eq!(c.device_key("da"), None);
        assert_eq!(
            Circle::from_entries(c.entries()).unwrap().device_key("da"),
            None
        );
        // Removed, its claim counts no more; the device ids it named stay readable for its marks.
        let mark = |device: &str| Mark {
            device: device.into(),
            seq: 7,
            hash: "a".repeat(64),
        };
        assert!(c
            .remove(&a, &b.key(), vec![mark("db"), mark("da")], 6)
            .unwrap());
        assert_eq!(
            (c.device_key("da"), c.device_key("db")),
            (Some(a.key()), None)
        );
        assert_eq!(c.devices_of(&b.key()), ["da", "db"]);
        assert_eq!(c.mark("db"), Some(&mark("db")));
        assert_eq!(
            c.mark("da"),
            None,
            "a mark counts only for the removed computer's own device"
        );
        // Added again: its chain is a member's again, and no mark holds it back.
        c.add(&a, b.key(), "Laptop", 7).unwrap();
        assert_eq!(c.mark("db"), None);
        assert_eq!(c.device_key("db"), Some(b.key()));
    }

    #[test]
    fn a_removal_wins_over_what_the_removed_device_did_unseen_and_a_later_add_brings_it_back() {
        let (a, b, c, thief) = (id(1), id(2), id(3), id(7));
        let mut on_a = Circle::found(&a, "Home", 1);
        on_a.add(&a, b.key(), "Laptop", 2).unwrap();
        let mut on_b = Circle::from_entries(on_a.entries()).unwrap();
        // The laptop, before it hears it is removed, adds a computer of its own; the removal reaches it later.
        on_b.add(&b, thief.key(), "Thief", 3).unwrap();
        on_a.remove(&a, &b.key(), vec![], 3).unwrap();
        on_a.merge(on_b.entries()).unwrap();
        on_b.merge(on_a.entries()).unwrap();
        for side in [&on_a, &on_b] {
            assert_eq!(
                keys(side),
                vec![a.key()],
                "the laptop and what it added unseen are out"
            );
        }
        // An add of the removed key made after the removal brings it back; the thief stays out.
        on_a.add(&a, b.key(), "Laptop", 5).unwrap();
        assert!(on_a.is_member(&b.key()) && !on_a.is_member(&thief.key()));
        on_a.add(&a, c.key(), "Phone", 6).unwrap();
        assert_eq!(
            keys(&Circle::from_entries(on_a.entries()).unwrap()).len(),
            3
        );
    }

    /// An entry `by` signs on `parents` it chose (a backdated one when they are old heads).
    fn forge(by: &Identity, parents: Vec<String>, op: CircleOp, at: i64) -> Signed {
        let e = Entry { parents, at, op };
        Signed::make(by, DOMAIN, crate::json_to_string(&e).unwrap())
    }

    fn rm(k: &Identity) -> CircleOp {
        CircleOp::Remove {
            key: k.key(),
            seen: vec![],
        }
    }

    fn add_op(k: &Identity, name: &str) -> CircleOp {
        CircleOp::Add {
            key: k.key(),
            name: name.into(),
            via: Via::Pair,
            headless: false,
        }
    }

    /// The entries reversed and shuffled fold to the same members, removals, device ids and marks.
    fn same_every_order(c: &Circle) {
        let all = c.entries().to_vec();
        let mut orders = vec![all.iter().rev().cloned().collect::<Vec<_>>()];
        let mut seed = 7u64;
        for _ in 0..8 {
            let mut v = all.clone();
            for i in (1..v.len()).rev() {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                v.swap(i, (seed >> 33) as usize % (i + 1));
            }
            orders.push(v);
        }
        for set in orders {
            let d = Circle::from_entries(&set).unwrap();
            assert_eq!(keys(&d), keys(c));
            assert_eq!(
                (&d.removed, &d.devices, &d.marks, &d.papers, &d.seen),
                (&c.removed, &c.devices, &c.marks, &c.papers, &c.seen)
            );
        }
    }

    #[test]
    fn a_removed_computer_does_not_win_with_a_backdated_remove_of_its_remover() {
        let (home, x) = (id(1), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        let at_add = c.heads();
        c.bind(&home, "dh", 3).unwrap();
        c.bind(&x, "dx", 4).unwrap();
        c.remove(&home, &x.key(), vec![], 5).unwrap();
        assert!(!c.is_member(&x.key()));
        c.merge(&[forge(&x, at_add, rm(&home), 6)]).unwrap();
        assert!(
            !c.is_member(&x.key()),
            "a removed computer takes the circle with a backdated remove"
        );
        // Each removal has solid authority and attacks the other: both count (downtime, never a takeover).
        assert!(keys(&c).is_empty());
        same_every_order(&c);
    }

    #[test]
    fn a_removed_computer_cannot_take_the_circle_through_a_computer_it_adds_behind_its_removal() {
        let (home, laptop, x, t) = (id(1), id(2), id(3), id(9));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        let at_add = c.heads();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        let removal = c.heads();
        let a = forge(&x, at_add, add_op(&t, "T"), 5);
        // A removal T signs with X's removal in its history: T was never a member there, it does not count.
        let late = forge(&t, vec![hash(&a), removal[0].clone()], rm(&home), 5);
        c.merge(&[a.clone(), late]).unwrap();
        assert!(!c.is_member(&t.key()) && !c.is_member(&x.key()));
        assert!(c.is_member(&home.key()) && c.is_member(&laptop.key()));
        same_every_order(&c);
        // Removals T signs behind X's removal were allowed in their own history, so they count (as X's own backdated
        // removals would): the circle is empty, which is downtime, and neither X nor T is ever a member.
        let r1 = forge(&t, vec![hash(&a)], rm(&home), 5);
        let r2 = forge(&t, vec![hash(&r1)], rm(&laptop), 5);
        c.merge(&[r1, r2]).unwrap();
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        assert!(!c.is_member(&t.key()) && !c.is_member(&x.key()));
        same_every_order(&c);
    }

    #[test]
    fn two_computers_that_remove_each_other_both_go_and_a_third_brings_one_back() {
        let (home, laptop, x) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        c.add(&home, laptop.key(), "Laptop", 3).unwrap();
        let mut on_x = c.clone();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        on_x.remove(&x, &home.key(), vec![], 4).unwrap();
        c.merge(on_x.entries()).unwrap();
        assert_eq!(keys(&c), vec![laptop.key()], "both out, no tie-break");
        same_every_order(&c);
        // The laptop survives and adds Home again; X stays out.
        let mut on_laptop = Circle::from_entries(c.entries()).unwrap();
        assert!(on_laptop.add(&laptop, home.key(), "Home", 5).unwrap());
        assert!(on_laptop.is_member(&home.key()) && !on_laptop.is_member(&x.key()));
        same_every_order(&on_laptop);
    }

    #[test]
    fn a_helper_s_removal_takes_out_its_adder_and_the_remover_and_never_leaves_the_adder_in() {
        let (home, x, y) = (id(1), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        let mut on_x = c.clone();
        on_x.add(&x, y.key(), "Y", 3).unwrap();
        c.merge(on_x.entries()).unwrap();
        let mut on_y = c.clone();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        c.remove(&home, &y.key(), vec![], 5).unwrap();
        on_y.remove(&y, &home.key(), vec![], 4).unwrap();
        c.merge(on_y.entries()).unwrap();
        assert!(keys(&c).is_empty(), "Home, X and Y all out");
        same_every_order(&c);
    }

    #[test]
    fn a_removed_computer_s_entries_count_where_its_removal_saw_them_or_after_a_re_add() {
        let (home, x, z, w, v) = (id(1), id(3), id(5), id(6), id(8));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        c.bind(&x, "dx1", 3).unwrap();
        let mut on_x = c.clone();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        // Concurrent with its removal and unseen by it: an add and a device id.
        on_x.add(&x, z.key(), "Z", 4).unwrap();
        on_x.bind(&x, "dx2", 5).unwrap();
        c.merge(on_x.entries()).unwrap();
        // Built on its own removal.
        let heads = c.heads();
        c.merge(&[forge(&x, heads, add_op(&w, "W"), 6)]).unwrap();
        assert_eq!(keys(&c), vec![home.key()]);
        assert_eq!((c.device_key("dx1"), c.device_key("dx2")), (None, None));
        same_every_order(&c);
        // Added again: its new entries count; the old concurrent ones and the one on its removal still do not.
        c.add(&home, x.key(), "X", 7).unwrap();
        let heads = c.heads();
        c.merge(&[forge(&x, heads, add_op(&v, "V"), 8)]).unwrap();
        assert!(c.is_member(&x.key()) && c.is_member(&v.key()));
        assert!(!c.is_member(&z.key()) && !c.is_member(&w.key()));
        assert_eq!(
            (c.device_key("dx1"), c.device_key("dx2")),
            (Some(x.key()), None)
        );
        same_every_order(&c);
    }

    #[test]
    fn entries_built_on_a_voided_entry_do_not_count() {
        let (home, x, t, u, eve, f) = (id(1), id(3), id(9), id(10), id(11), id(12));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        let at_add = c.heads();
        c.remove(&home, &x.key(), vec![], 3).unwrap();
        // X, removed, adds T behind its removal; T adds U; U names a device id. Eve, never a member, adds F; F adds X.
        let a = forge(&x, at_add.clone(), add_op(&t, "T"), 4);
        let b = forge(&t, vec![hash(&a)], add_op(&u, "U"), 5);
        let d = forge(
            &u,
            vec![hash(&b)],
            CircleOp::Device {
                device: "du".into(),
            },
            6,
        );
        let e = forge(&eve, at_add, add_op(&f, "F"), 4);
        let g = forge(&f, vec![hash(&e)], add_op(&x, "X"), 5);
        c.merge(&[a, b, d, e, g]).unwrap();
        assert_eq!(keys(&c), vec![home.key()]);
        assert_eq!(c.device_key("du"), None);
        same_every_order(&c);
    }

    // A removal counts whatever came beside it: C removes X while X removes Home, and both are out. Home signs again
    // only once a member has added it back, and a backdated removal of that member voids the re-add with it.
    #[test]
    fn a_concurrent_removal_counts_and_the_removed_computer_signs_again_only_after_a_re_add() {
        let (home, cc, x, n) = (id(1), id(2), id(3), id(5));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, cc.key(), "C", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        let at_x = c.heads();
        c.merge(&[
            forge(&cc, at_x.clone(), rm(&x), 4),
            forge(&x, at_x.clone(), rm(&home), 4),
        ])
        .unwrap();
        assert_eq!(
            names(&c),
            vec!["C"],
            "both removals were allowed in their own history"
        );
        assert_eq!(c.add(&home, n.key(), "N", 5), Err(CircleError::NotAMember));
        // Signed all the same, on top of its own removal: it does not count.
        let heads = c.heads();
        c.merge(&[forge(&home, heads, add_op(&n, "N"), 5)]).unwrap();
        assert_eq!(names(&c), vec!["C"]);
        // C adds Home again; what Home signs now rests on that add and counts.
        assert!(c.add(&cc, home.key(), "Home", 6).unwrap());
        assert!(c.add(&home, n.key(), "N", 7).unwrap());
        assert_eq!(names(&c), vec!["C", "Home", "N"]);
        same_every_order(&c);
        // X backdates Remove{C}: C is out, and so is what C signed that this removal did not see (the re-add of Home)
        // and what rests on it (N). Empty, never X: the accepted downtime.
        c.merge(&[forge(&x, at_x, rm(&cc), 8)]).unwrap();
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        assert!(!c.is_member(&x.key()));
        same_every_order(&c);
    }

    // ---- hostile cases from an adversarial review ----
    fn names(c: &Circle) -> Vec<String> {
        let mut v: Vec<String> = c.members().map(|m| m.name.clone()).collect();
        v.sort();
        v
    }

    // Two attacker keys (stolen X and the helper Y it added). C removes Y while Y removes Home: both count, so Home is
    // out and it is C that removes X. The attacker then backdates Y: Remove{C} and X: Remove{Home}.
    fn takeover_case() -> (Circle, [Identity; 4]) {
        let (home, cc, x, y) = (id(1), id(2), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, cc.key(), "C", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        assert!(c.add(&x, y.key(), "Y", 4).unwrap());
        let at_y = c.heads();
        let r_cy = forge(&cc, at_y.clone(), rm(&y), 5);
        let r_yh = forge(&y, at_y.clone(), rm(&home), 5);
        c.merge(&[r_cy, r_yh]).unwrap();
        assert_eq!(
            names(&c),
            vec!["C", "X"],
            "C's removal of Y and Y's removal of Home both count"
        );
        assert_eq!(
            c.remove(&home, &x.key(), vec![], 6),
            Err(CircleError::NotAMember)
        );
        assert!(c.remove(&cc, &x.key(), vec![], 6).unwrap());
        assert_eq!(names(&c), vec!["C"]);
        let r_yc = forge(&y, at_y.clone(), rm(&cc), 7);
        let r_xh = forge(&x, at_y, rm(&home), 7);
        c.merge(&[r_yc, r_xh]).unwrap();
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        (c, [home, cc, x, y])
    }

    #[test]
    fn rv_two_removed_attacker_keys_never_end_as_members() {
        let (c, [_, _, x, y]) = takeover_case();
        eprintln!("rv takeover members: {:?}", names(&c));
        assert!(
            !c.is_member(&x.key()) && !c.is_member(&y.key()),
            "a removed attacker ends a member: {:?}",
            names(&c)
        );
        same_every_order(&c);
    }

    // The same set in many orders folds the same (no panic, same members), whatever the verdict above.
    #[test]
    fn rv_takeover_case_is_order_independent() {
        let (c, _) = takeover_case();
        same_every_order(&c);
    }

    // Mutual removal, a third computer re-adds Home; X's second Remove{Home} backdated (concurrent with the re-add) does
    // not undo it, and neither does one X signs on top of the re-add (X was out in its own view).
    #[test]
    fn rv_mutual_then_readd_then_second_backdated_remove() {
        let (home, laptop, x) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        let at_x = c.heads();
        let mut on_x = c.clone();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        on_x.remove(&x, &home.key(), vec![], 4).unwrap();
        c.merge(on_x.entries()).unwrap();
        assert_eq!(names(&c), vec!["Laptop"]);
        assert!(c.add(&laptop, home.key(), "Home", 5).unwrap());
        c.merge(&[forge(&x, at_x, rm(&home), 6)]).unwrap();
        assert_eq!(
            names(&c),
            vec!["Home", "Laptop"],
            "a backdated second remove undid the re-add"
        );
        same_every_order(&c);
        let mut d = c.clone();
        let heads = d.heads();
        d.merge(&[forge(&x, heads, rm(&home), 7)]).unwrap();
        eprintln!("rv on-top second remove: {:?}", names(&d));
        assert_eq!(
            names(&d),
            vec!["Home", "Laptop"],
            "a remove on top of the re-add undid it"
        );
        same_every_order(&d);
        // And Home, back, removes X again; a further backdated X entry stays out.
        assert!(
            !c.remove(&home, &x.key(), vec![], 8).unwrap(),
            "X is not a member, nothing to remove"
        );
        assert!(!c.is_member(&x.key()));
    }

    // 128 entries fold (the n == 128 bitset path), in reverse too; the 129th is refused by append and dropped by merge.
    #[test]
    fn rv_the_128_entry_bound() {
        let home = id(1);
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, id(2).key(), "Laptop", 2).unwrap();
        for i in 0..126 {
            assert!(c.bind(&home, &format!("d{i}"), 3 + i as i64).unwrap());
        }
        assert_eq!(c.entries().len(), MAX_ENTRIES);
        assert_eq!(c.bind(&home, "dz", 999), Err(CircleError::Full));
        let extra = forge(&id(2), c.heads(), rm(&home), 1000);
        let _ = c.merge(&[extra]);
        assert_eq!(c.entries().len(), MAX_ENTRIES);
        assert_eq!(names(&c), vec!["Home", "Laptop"]);
        assert_eq!(c.device_key("d125"), Some(home.key()));
        same_every_order(&c);
    }

    // Honest paths seq-shell relies on: found, add, bind, remove with a mark, re-add.
    #[test]
    fn rv_honest_paths() {
        let (home, laptop) = (id(1), id(2));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, laptop.key(), "Laptop", 2).unwrap());
        assert!(c.bind(&home, "dh", 3).unwrap() && c.bind(&laptop, "dl", 4).unwrap());
        assert_eq!(c.device_key("dl"), Some(laptop.key()));
        let mark = Mark {
            device: "dl".into(),
            seq: 3,
            hash: "a".repeat(64),
        };
        assert!(c
            .remove(&home, &laptop.key(), vec![mark.clone()], 5)
            .unwrap());
        assert!(!c.is_member(&laptop.key()) && c.was_removed(&laptop.key()));
        assert_eq!(c.mark("dl"), Some(&mark));
        assert_eq!(c.device_key("dl"), None);
        same_every_order(&c);
        assert!(c.add(&home, laptop.key(), "Laptop", 6).unwrap());
        assert!(c.is_member(&laptop.key()) && !c.was_removed(&laptop.key()));
        assert_eq!(
            (c.mark("dl"), c.device_key("dl")),
            (None, Some(laptop.key()))
        );
        same_every_order(&c);
    }

    // ---- a later adversarial round: the earlier breaks and searches, restated for amendment 2 ----
    // Paste inside `mod tests` of circle.rs. Fixed throwaway seeds only (`id(n)`), no real key.
    //
    // Amendment 2: a removal counts when its signer is a member in the fold of the removal's own ancestors; it takes
    // out the adds of its target that it saw; any other entry counts when it rests on a counted add of its signer that
    // no counted removal saw without also seeing the entry. What the rule promises: a key the honest side removed is
    // never a member again without a member adding it, and a key only removed keys added is never a member. What it
    // does not promise: that honest computers stay (a thief that keeps a key can empty the circle; downtime).

    fn rv3_next(seed: &mut u64, m: usize) -> usize {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*seed >> 33) as usize % m
    }

    fn rv3_orders(c: &Circle, rounds: usize) {
        let all = c.entries().to_vec();
        let mut seed = 0x950u64;
        for _ in 0..rounds {
            let mut v = all.clone();
            for i in (1..v.len()).rev() {
                v.swap(i, rv3_next(&mut seed, i + 1));
            }
            let d = Circle::from_entries(&v).unwrap();
            assert_eq!(keys(&d), keys(c));
            assert_eq!(
                (&d.removed, &d.devices, &d.marks, &d.papers),
                (&c.removed, &c.devices, &c.marks, &c.papers)
            );
        }
    }

    // Round 2 break 0. Home removes X, then Y. Y backdates Remove{Home}. X signs Remove{Home} on top of
    // [Home's Remove{X}, Y's Remove{Home}]. Round 2 ended ["X", "Y"]. Now: Y's backdated removal counts (Home is out,
    // downtime), X's does not (its own removal is in its history), and nobody is a member.
    #[test]
    fn rv3_a_removed_key_removes_home_on_top_of_its_own_removal() {
        let (home, x, y) = (id(1), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        c.add(&home, y.key(), "Y", 3).unwrap();
        let base = c.heads();
        assert!(c.remove(&home, &x.key(), vec![], 4).unwrap());
        let r1 = c.heads();
        assert_eq!(r1.len(), 1);
        assert!(c.remove(&home, &y.key(), vec![], 5).unwrap());
        assert_eq!(names(&c), vec!["Home"]);
        let q = forge(&y, base, rm(&home), 6);
        let k = forge(&x, vec![r1[0].clone(), hash(&q)], rm(&home), 7);
        c.merge(&[q, k]).unwrap();
        rv3_orders(&c, 64);
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        assert!(c.was_removed(&x.key()) && c.was_removed(&y.key()));
    }

    // Round 2 break 1: X adds itself and a fresh key Z on top of its own removal. Round 2 ended ["X", "Z"].
    #[test]
    fn rv3_a_removed_key_adds_itself_and_a_fresh_key_on_top_of_its_own_removal() {
        let (home, x, y, z) = (id(1), id(3), id(4), id(9));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, x.key(), "X", 2).unwrap();
        c.add(&home, y.key(), "Y", 3).unwrap();
        let base = c.heads();
        assert!(c.remove(&home, &x.key(), vec![], 4).unwrap());
        let r1 = c.heads();
        assert!(c.remove(&home, &y.key(), vec![], 5).unwrap());
        let q = forge(&y, base.clone(), rm(&home), 6);
        let on = vec![r1[0].clone(), hash(&q)];
        let back = forge(&x, on.clone(), add_op(&x, "X"), 7);
        let fresh = forge(&x, on, add_op(&z, "Z"), 7);
        // And beside its removal (backdated), which round 1 already refused.
        let beside = forge(&x, base, add_op(&z, "Z"), 8);
        c.merge(&[q, back, fresh, beside]).unwrap();
        rv3_orders(&c, 64);
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
    }

    // Round 2 break 2. Home removes X, C removes Y. Y backdates Remove{Home}; X adds Z on top of [Home's Remove{X},
    // Y's Remove{Home}]; Z removes Home and C on top of all. Round 2 ended ["Z"].
    // Old expectation: ["C", "Home"]. New: ["C"]: Y's backdated removal of Home counts (downtime, C adds Home again);
    // Z was never a member in any history that holds X's removal, so neither its add nor its removals count.
    #[test]
    fn rv3_a_fresh_key_added_on_top_of_a_counted_removal_never_counts() {
        let (home, cc, x, y, z) = (id(1), id(2), id(3), id(4), id(9));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, cc.key(), "C", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        c.add(&home, y.key(), "Y", 4).unwrap();
        let base = c.heads();
        assert!(c.remove(&home, &x.key(), vec![], 5).unwrap());
        let r = c.heads();
        assert!(c.remove(&cc, &y.key(), vec![], 6).unwrap());
        assert_eq!(names(&c), vec!["C", "Home"]);
        let q = forge(&y, base, rm(&home), 7);
        let add_z = forge(&x, vec![r[0].clone(), hash(&q)], add_op(&z, "Z"), 8);
        c.merge(&[q, add_z]).unwrap();
        assert_eq!(names(&c), vec!["C"], "Z was admitted by a removed key");
        let k1 = forge(&z, c.heads(), rm(&home), 9);
        let k2 = forge(&z, vec![hash(&k1)], rm(&cc), 10);
        c.merge(&[k1, k2]).unwrap();
        rv3_orders(&c, 64);
        assert_eq!(names(&c), vec!["C"], "Z took the circle");
        // The way back: C adds Home again, on top of everything.
        assert!(c.add(&cc, home.key(), "Home", 11).unwrap());
        assert_eq!(names(&c), vec!["C", "Home"]);
    }

    // Round 2 break 3: an honest re-add. Laptop adds Home again on top of the removals; X signs Remove{Home} and
    // Remove{Laptop} on [Home's Remove{X}, Y's Remove{Home}]. Round 2 ended ["X", "Y"]. Now the re-add stands: to
    // see the re-add or to dodge the attack rule X had to put its own removal in its history.
    #[test]
    fn rv3_an_honest_re_add_stands_against_removals_that_hold_their_signer_s_removal() {
        let (home, laptop, x, y) = (id(1), id(2), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        c.add(&home, y.key(), "Y", 4).unwrap();
        let base = c.heads();
        assert!(c.remove(&home, &x.key(), vec![], 5).unwrap());
        let r1 = c.heads();
        assert!(c.remove(&home, &y.key(), vec![], 6).unwrap());
        let q = forge(&y, base.clone(), rm(&home), 7);
        c.merge(std::slice::from_ref(&q)).unwrap();
        assert_eq!(names(&c), vec!["Laptop"], "Home, X and Y are out");
        assert!(c.add(&laptop, home.key(), "Home", 8).unwrap());
        assert_eq!(names(&c), vec!["Home", "Laptop"]);
        let on = vec![r1[0].clone(), hash(&q)];
        let undo = forge(&x, on.clone(), rm(&home), 9);
        let kick = forge(&x, on, rm(&laptop), 9);
        // A second backdated Remove{Home}: it counts, but it did not see the re-add.
        let again = forge(&x, base, rm(&home), 10);
        // And one on top of the re-add: X's own removal is in its history.
        let top = forge(&x, c.heads(), rm(&home), 11);
        c.merge(&[undo, kick, again, top]).unwrap();
        rv3_orders(&c, 64);
        assert_eq!(names(&c), vec!["Home", "Laptop"]);
    }

    // The accepted downtime, stated: the thief's backdated removal of the computer that signed the re-add voids the
    // re-add (it rests on an add the removal saw). Nobody is left; X is not a member. Only an add that does not rest
    // on something X saw (the paper key, a new circle) is out of X's reach.
    #[test]
    fn rv3_a_backdated_removal_of_the_re_adder_empties_the_circle_and_never_admits_the_thief() {
        let (home, laptop, x) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        let at_x = c.heads();
        c.remove(&home, &x.key(), vec![], 4).unwrap();
        c.merge(&[forge(&x, at_x.clone(), rm(&home), 4)]).unwrap();
        assert_eq!(names(&c), vec!["Laptop"]);
        assert!(c.add(&laptop, home.key(), "Home", 5).unwrap());
        assert_eq!(names(&c), vec!["Home", "Laptop"]);
        c.merge(&[forge(&x, at_x, rm(&laptop), 6)]).unwrap();
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        assert!(!c.is_member(&x.key()));
        rv3_orders(&c, 64);
    }

    // First strike: an undetected stolen computer removes everyone. As on main, it is the one member left and no
    // removed computer can sign through `remove`. A removal by Home dated before X's (Home's history without it)
    // still counts and takes X out: the circle is empty rather than the thief's.
    #[test]
    fn rv3_first_strike_leaves_the_thief_alone_until_a_removal_from_before_it_counts() {
        let (home, laptop, x) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        let at_x = c.heads();
        c.remove(&x, &home.key(), vec![], 4).unwrap();
        c.remove(&x, &laptop.key(), vec![], 5).unwrap();
        assert_eq!(names(&c), vec!["X"]);
        assert_eq!(
            c.remove(&home, &x.key(), vec![], 6),
            Err(CircleError::NotAMember)
        );
        let heads = c.heads();
        c.merge(&[forge(&home, heads, rm(&x), 6)]).unwrap();
        assert_eq!(
            names(&c),
            vec!["X"],
            "a removal on top of its signer's removal counted"
        );
        c.merge(&[forge(&home, at_x, rm(&x), 7)]).unwrap();
        assert!(keys(&c).is_empty(), "{:?}", names(&c));
        rv3_orders(&c, 64);
    }

    // Two counted removals that mark the same chain: the lower mark holds, whichever sorts later. A removed helper
    // cannot extend what counts of a removed computer's notes with a backdated removal naming a higher mark.
    #[test]
    fn rv3_two_removals_marking_one_chain_leave_the_lower_mark() {
        let (home, laptop, x) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        c.add(&home, x.key(), "X", 3).unwrap();
        c.bind(&x, "dx", 4).unwrap();
        let saw_bind = c.heads();
        let mark = |seq: i64, h: &str| Mark {
            device: "dx".into(),
            seq,
            hash: h.repeat(64),
        };
        let removal = |seq: i64, h: &str, at: i64| {
            forge(
                &laptop,
                saw_bind.clone(),
                CircleOp::Remove {
                    key: x.key(),
                    seen: vec![mark(seq, h)],
                },
                at,
            )
        };
        c.remove(&home, &x.key(), vec![mark(5, "a")], 5).unwrap();
        assert_eq!(c.mark("dx"), Some(&mark(5, "a")));
        for at in 6..14 {
            c.merge(&[removal(900, "b", at)]).unwrap();
        }
        assert_eq!(
            c.mark("dx"),
            Some(&mark(5, "a")),
            "a later removal extended the chain"
        );
        c.merge(&[removal(2, "c", 20)]).unwrap();
        assert_eq!(c.mark("dx"), Some(&mark(2, "c")));
        same_every_order(&c);
    }

    /// `count` entries signed by X, Y or Z (ids 3, 4, 9), or by the paper key they hold (`paper(30)`, which they
    /// also enrol), on parents picked from `all[3..]`.
    fn rv3_attack(all: &mut Vec<Signed>, log: &mut Vec<String>, count: usize, seed: &mut u64) {
        let (home, cc, x, y, z) = (id(1), id(2), id(3), id(4), id(9));
        let bad = [&x, &y, &z];
        let (pz, _) = paper(30);
        for _ in 0..count {
            let by = rv3_next(seed, 3);
            let ps: Vec<usize> = (0..1 + rv3_next(seed, 3))
                .map(|_| 3 + rv3_next(seed, all.len() - 3))
                .collect();
            let roll = rv3_next(seed, 11);
            let (op, what) = match roll {
                0 => (add_op(&x, "X"), "Add X"),
                1 => (add_op(&y, "Y"), "Add Y"),
                2 => (add_op(&z, "Z"), "Add Z"),
                3 | 4 => (rm(&home), "Remove Home"),
                5 => (rm(&cc), "Remove C"),
                6 => (rm(&x), "Remove X"),
                7 => (
                    CircleOp::Device {
                        device: "dz".into(),
                    },
                    "Device dz",
                ),
                8 => (enrol_op(&pz), "Enrol PZ"),
                _ => (
                    add_op(bad[by], ["X", "Y", "Z"][by]),
                    "its paper key PZ adds it",
                ),
            };
            let signer = if roll > 8 { pz.identity() } else { bad[by] };
            let parents = ps.iter().map(|&p| hash(&all[p])).collect();
            log.push(format!(
                "#{} {}: {} on {:?}",
                all.len(),
                ["X", "Y", "Z"][by],
                what,
                ps
            ));
            let at = 100 + all.len() as i64;
            all.push(forge(signer, parents, op, at));
        }
    }

    // Search. Home, C, X, Y. The attacker forges 0 to 3 entries (signed by X, Y or a fresh Z, on parents it picks);
    // the honest computers then remove every attacker key they see as a member, on top of all they hold (or, one round
    // in eight, Home and C remove X and Y at the same moment). The attacker then forges 2 to 6 more entries.
    // Invariant: once the honest side has removed them, and never adds them again, none of X, Y, Z is ever a member,
    // and attacker entries never add a member (they only take members out). Rounds where the attacker removed both
    // honest computers before they acted (first strike) are counted apart.
    #[test]
    fn rv3_search_removed_or_never_admitted_keys_never_end_as_members() {
        let (home, cc, x, y, z) = (id(1), id(2), id(3), id(4), id(9));
        let bad = [&x, &y, &z];
        let ((ph, _), (ph2, _), (pz, _)) = (paper(20), paper(21), paper(30));
        let mut seed = 2024u64;
        let (mut breaks, mut judged, mut struck, mut emptied) = (0, 0, 0, 0);
        let (mut first, mut shortest) = (String::new(), usize::MAX);
        for round in 0..4000 {
            let mut c = Circle::found(&home, "Home", 1);
            c.enroll(&home, ph.key(), 1).unwrap();
            c.add(&home, cc.key(), "C", 2).unwrap();
            c.add(&home, x.key(), "X", 3).unwrap();
            c.add(&home, y.key(), "Y", 4).unwrap();
            let mut all = c.entries().to_vec();
            let mut log = vec![];
            if round % 8 == 0 {
                let base = c.heads();
                all.push(forge(&home, base.clone(), rm(&x), 5));
                all.push(forge(&cc, base, rm(&y), 6));
            } else {
                rv3_attack(&mut all, &mut log, round % 4, &mut seed);
            }
            let mut c = Circle::from_entries(&all).unwrap();
            while let Some(target) = bad.iter().find(|k| c.is_member(&k.key())) {
                let Some(h) = [&home, &cc].into_iter().find(|h| c.is_member(&h.key())) else {
                    break;
                };
                assert!(c.remove(h, &target.key(), vec![], 50).unwrap());
                assert!(!c.is_member(&target.key()));
            }
            // A paper key that is not the honest side's (an attacker computer enrolled it while it was a member): an
            // honest computer replaces it, as the UI asks when a paper key's enroller is removed. With no honest
            // computer left to do that it is a first strike.
            let theirs = |c: &Circle| c.is_paper(&pz.key());
            if let Some(h) = [&home, &cc].into_iter().find(|h| c.is_member(&h.key())) {
                if theirs(&c) {
                    assert!(c.enroll(h, ph2.key(), 51).unwrap());
                    assert!(!theirs(&c));
                }
            }
            if bad.iter().any(|k| c.is_member(&k.key())) || theirs(&c) {
                struck += 1;
                continue;
            }
            judged += 1;
            let before = names(&c);
            log.push("honest removals".into());
            let mut all = c.entries().to_vec();
            let steps = 2 + rv3_next(&mut seed, 5);
            rv3_attack(&mut all, &mut log, steps, &mut seed);
            let c = Circle::from_entries(&all).unwrap();
            let after = names(&c);
            emptied += usize::from(after.is_empty() && !before.is_empty());
            if bad.iter().any(|k| c.is_member(&k.key()))
                || after.iter().any(|n| !before.contains(n))
            {
                breaks += 1;
                if log.len() < shortest {
                    shortest = log.len();
                    first = format!("round {round}: {log:?}: {before:?} -> {after:?}");
                }
            }
        }
        eprintln!(
            "rv3 search: {judged} judged, {struck} first strikes set aside, {emptied} ended empty (downtime), {breaks} breaks; shortest: {first}"
        );
        assert!(judged > 3000, "the search judged too few rounds: {judged}");
        assert_eq!(breaks, 0, "{first}");
    }

    /// One random entry on parents picked from `all[1..]`: its signer (a computer, or one of two paper keys that the
    /// computers also enrol), the key it adds (if it is an add), the entry.
    fn rv3_entry(
        ids: &[Identity],
        all: &[Signed],
        seed: &mut u64,
        at: i64,
    ) -> (KeyId, Option<usize>, Signed) {
        let (by, t) = (rv3_next(seed, ids.len()), rv3_next(seed, ids.len()));
        let parents = (0..1 + rv3_next(seed, 3))
            .map(|_| hash(&all[1 + rv3_next(seed, all.len() - 1)]))
            .collect();
        let (pa, _) = paper(40 + rv3_next(seed, 2) as u8);
        let roll = rv3_next(seed, 8);
        let (op, added) = match roll {
            0 | 1 | 7 => (add_op(&ids[t], "T"), Some(t)),
            6 => (enrol_op(&pa), None),
            2 => (
                CircleOp::Device {
                    device: format!("d{}", rv3_next(seed, 3)),
                },
                None,
            ),
            3 => (
                CircleOp::Remove {
                    key: ids[t].key(),
                    seen: vec![Mark {
                        device: format!("d{}", rv3_next(seed, 3)),
                        seq: 1 + rv3_next(seed, 9) as i64,
                        hash: "a".repeat(64),
                    }],
                },
                None,
            ),
            _ => (rm(&ids[t]), None),
        };
        // One roll in eight the add is signed by a paper key (enrolled or not).
        let signer = if roll == 7 { pa.identity() } else { &ids[by] };
        (signer.key(), added, forge(signer, parents, op, at))
    }

    // 300 random entry sets: the same members, removals, device ids and marks reversed and in 8 shuffles; and one more
    // entry, wherever the attacker hangs it, adds a member only when it is an add signed by a member.
    #[test]
    fn rv3_random_circles_fold_the_same_in_every_order_and_only_a_member_s_add_grows_them() {
        let ids: Vec<Identity> = (1..=5).map(id).collect();
        let mut seed = 99u64;
        let mut grew = 0;
        for _ in 0..300 {
            let mut c = Circle::found(&ids[0], "K0", 1);
            for (k, i) in ids.iter().enumerate().take(4).skip(1) {
                c.add(&ids[0], i.key(), &format!("K{k}"), 2).unwrap();
            }
            let mut all = c.entries().to_vec();
            for step in 0..14 {
                let (_, _, s) = rv3_entry(&ids, &all, &mut seed, 10 + step);
                all.push(s);
            }
            let c = Circle::from_entries(&all).unwrap();
            same_every_order(&c);
            for extra in 0..4 {
                let before = keys(&c);
                let (by, added, s) = rv3_entry(&ids, &all, &mut seed, 100 + extra);
                let may_add = added
                    .filter(|_| c.is_member(&by) || c.is_paper(&by))
                    .map(|t| ids[t].key());
                let mut more = all.clone();
                more.push(s);
                let d = Circle::from_entries(&more).unwrap();
                for k in keys(&d) {
                    assert!(
                        before.contains(&k) || may_add == Some(k),
                        "an entry by a key that is neither a member nor the paper key added a member"
                    );
                    grew += usize::from(!before.contains(&k));
                }
            }
        }
        assert!(
            grew > 0,
            "positive control: some member's add did grow a circle"
        );
    }

    // Cost and the n == 128 path: 41 keys, 40 concurrent removals (k removes k+1), then 47 entries on top whose
    // histories each hold all of them.
    #[test]
    fn rv3_time_one_fold_of_a_128_entry_circle() {
        let ids: Vec<Identity> = (0..41u8).map(|n| id(100 + n)).collect();
        let mut c = Circle::found(&ids[0], "K0", 1);
        for (k, i) in ids.iter().enumerate().skip(1) {
            c.add(&ids[0], i.key(), &format!("K{k}"), 2).unwrap();
        }
        let base = c.heads();
        let chain: Vec<Signed> = (0..40)
            .map(|k| forge(&ids[k], base.clone(), rm(&ids[k + 1]), 3))
            .collect();
        let hs: Vec<String> = chain.iter().map(hash).collect();
        c.merge(&chain).unwrap();
        assert_eq!(names(&c), vec!["K0"], "every removal in the chain counts");
        let mut tip: Option<String> = None;
        let mut i = 0usize;
        while c.entries().len() < MAX_ENTRIES {
            let lo = (i * 15).min(hs.len());
            let hi = (lo + 15).min(hs.len());
            let mut parents: Vec<String> = hs[lo..hi].to_vec();
            parents.extend(tip.clone());
            // Alternate removals (each needs the fold of its own history) and device ids.
            let op = if i.is_multiple_of(2) {
                rm(&ids[1 + i % 40])
            } else {
                CircleOp::Device {
                    device: format!("t{i}"),
                }
            };
            let s = forge(
                &ids[if i % 4 < 2 { 0 } else { i % 41 }],
                parents,
                op,
                10 + i as i64,
            );
            tip = Some(hash(&s));
            c.merge(&[s]).unwrap();
            i += 1;
        }
        assert_eq!(c.entries().len(), 128);
        assert_eq!(
            c.order().len(),
            128,
            "every entry is in the fold (n == 128)"
        );
        let mut d = c.clone();
        let t = std::time::Instant::now();
        for _ in 0..10 {
            d.fold();
        }
        let per = t.elapsed() / 10;
        eprintln!("rv3 timing: one fold of 128 entries = {per:?} (test profile)");
        assert_eq!(keys(&d), keys(&c));
        same_every_order(&c);
        assert!(per.as_millis() < 500, "one fold took {per:?}");
    }

    // ---- ticket 978: the findings of the review of 950 (the reviewer's hostile950r4_tests.rs) ----

    // One entry that names the head and a parent nobody has (signed by anyone, here a key that was never added) takes
    // the head out of `heads()`: the next entry is signed on no parents, does not open, and `remove` says Ok(true).
    #[test]
    fn h4_finding_an_entry_with_a_missing_parent_does_not_stop_a_removal() {
        let (h, x, stranger) = (id(1), id(11), id(99));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let mut parents = c.heads();
        parents.push("0".repeat(64));
        let junk = forge(
            &stranger,
            parents,
            CircleOp::Device { device: "j".into() },
            3,
        );
        assert_eq!(c.merge(&[junk]), Ok(true));
        let heads = c.heads();
        let r = c.remove(&h, &x.key(), vec![], 4);
        assert!(
            !c.is_member(&x.key()),
            "heads() = {heads:?}; remove returned {r:?}; X is still a member; entries = {}",
            c.entries.len()
        );
    }

    // Control for the fix above: an entry that arrives before its parent is kept, stays out of the heads and the fold
    // (the circle goes on signing), and folds like any other once the parent is here.
    #[test]
    fn t978_an_entry_whose_parent_comes_later_waits_and_then_folds() {
        let (h, x, y) = (id(1), id(11), id(12));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let mut far = Circle::from_entries(c.entries()).unwrap();
        assert!(c.add(&h, y.key(), "Y", 3).unwrap());
        assert!(c.bind(&y, "dy", 4).unwrap());
        let (parent, child) = (c.entries()[2].clone(), c.entries()[3].clone());
        let before = far.heads();
        assert_eq!(far.merge(std::slice::from_ref(&child)), Ok(true));
        assert_eq!(far.heads(), before, "a waiting entry is not a head");
        assert!(!far.is_member(&y.key()) && far.device_key("dy").is_none());
        assert_eq!(far.bind(&x, "dx", 5), Ok(true));
        assert_eq!(far.device_key("dx"), Some(x.key()));
        assert_eq!(far.merge(&[parent]), Ok(true));
        assert!(far.is_member(&y.key()));
        assert_eq!(far.device_key("dy"), Some(y.key()));
        assert!(far.heads().contains(&hash(&child)));
        same_every_order(&far);
    }

    // An entry of this computer that the circle does not take (here an add whose name is too long to open) is an
    // error, never "added": nothing was signed into the log. Until ticket 978 the entry here was a removal
    // with marks too long to open; `remove` now keeps the marks that fit (the next test), so that removal goes in.
    #[test]
    fn t978_an_own_entry_that_was_not_taken_is_an_error() {
        let (h, x, y) = (id(1), id(11), id(12));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let n = c.entries().len();
        let long = "n".repeat(crate::social::MAX_NAME_CHARS + 1);
        assert_eq!(c.add(&h, y.key(), &long, 3), Err(CircleError::Malformed));
        assert!(!c.is_member(&y.key()) && c.entries().len() == n);
        // Positive control: the same add with a name that fits is taken.
        assert_eq!(c.add(&h, y.key(), "Y", 4), Ok(true));
        assert!(c.is_member(&y.key()) && c.entries().len() == n + 1);
        // The removal that was the specimen: 16 marks of 64-character ids, more than an entry holds.
        let seen: Vec<Mark> = (0..16).map(|i| mark_of(format!("{i:064}"), 1)).collect();
        assert_eq!(c.remove(&h, &x.key(), seen, 5), Ok(true));
        assert!(!c.is_member(&x.key()) && c.entries().len() == n + 2);
    }

    fn mark_of(device: String, seq: i64) -> Mark {
        Mark {
            device,
            seq,
            hash: "a".repeat(64),
        }
    }

    /// The marks the last entry, a removal, carries.
    fn last_seen(c: &Circle) -> Vec<Mark> {
        let last = c.entries().last().unwrap();
        assert!(last.body.len() <= MAX_BODY);
        match &c.parsed[&hash(last)].1.op {
            CircleOp::Remove { seen, .. } => seen.clone(),
            op => panic!("the last entry is not a removal: {op:?}"),
        }
    }

    // 978: a removal never carries more marks than `open` takes. It keeps the lowest device
    // ids, whatever order they were given in, at most 16 and fewer when the entry would be over 2048 bytes (counting
    // the parents it names), and the computer is removed in every case.
    #[test]
    fn t978_a_removal_keeps_the_marks_that_fit_the_lowest_device_ids_first() {
        let (h, x, stranger) = (id(1), id(11), id(99));
        let start = || {
            let mut c = Circle::found(&h, "H", 1);
            assert!(c.add(&h, x.key(), "X", 2).unwrap());
            c
        };
        let devices = |v: &[Mark]| v.iter().map(|m| m.device.clone()).collect::<Vec<_>>();
        // 17 short ids, the highest first: the 16 lowest go in.
        let ids: Vec<String> = (0..17).map(|i| format!("d{i:02}")).collect();
        let given = |ids: &[String]| -> Vec<Mark> {
            ids.iter().rev().map(|d| mark_of(d.clone(), 1)).collect()
        };
        let mut c = start();
        assert_eq!(c.remove(&h, &x.key(), given(&ids), 3), Ok(true));
        assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
        assert_eq!(devices(&last_seen(&c)), ids[..16]);
        // 16 ids of 64 characters are more than 2048 bytes: the lowest that fit go in.
        let long: Vec<String> = (0..16).map(|i| format!("{i:064}")).collect();
        let mut c = start();
        assert_eq!(c.remove(&h, &x.key(), given(&long), 3), Ok(true));
        assert!(!c.is_member(&x.key()));
        let kept = devices(&last_seen(&c));
        assert!((1..12).contains(&kept.len()), "{}", kept.len());
        assert_eq!(kept, long[..kept.len()]);
        // Signing over 16 heads (15 of a stranger and X's add) leaves room for fewer marks still.
        let mut c = start();
        let root = vec![c.id().to_string()];
        let junk: Vec<Signed> = (0..15)
            .map(|i| {
                let op = CircleOp::Device { device: "j".into() };
                forge(&stranger, root.clone(), op, 10 + i)
            })
            .collect();
        c.merge(&junk).unwrap();
        assert_eq!(c.heads().len(), 16);
        assert_eq!(c.remove(&h, &x.key(), given(&long), 30), Ok(true));
        assert!(!c.is_member(&x.key()));
        let few = devices(&last_seen(&c));
        assert!((1..kept.len()).contains(&few.len()), "{}", few.len());
        assert_eq!(few, long[..few.len()]);
        // A mark that does not open is left out, and of two marks of one device id the lowest stays.
        let mut c = start();
        let seen = vec![
            mark_of("db".into(), 0),
            mark_of("da".into(), 7),
            mark_of("da".into(), 5),
        ];
        assert_eq!(c.remove(&h, &x.key(), seen, 3), Ok(true));
        assert_eq!(last_seen(&c), vec![mark_of("da".into(), 5)]);
    }

    // 978: a removal that left its target in is an error, not "removed"; the entry it signed
    // is in the log, and the next removal takes the computer out.
    // Changed contract (ticket 971 item 2): the first specimen here (16 heads of a stranger that sort below the
    // target's add) no longer hides the add, because a removal names its target's adds itself, so that removal now
    // takes X out. The error is kept on a specimen that still produces it: more adds of the target than one entry
    // names (17 beside each other; an entry names 16 parents and one of them is the signer's own add).
    #[test]
    fn t978_a_removal_that_left_its_target_in_is_an_error() {
        let (h, x, stranger) = (id(1), id(11), id(99));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let add_x = c.heads()[0].clone();
        let root = vec![c.id().to_string()];
        let junk: Vec<Signed> = (0i64..)
            .map(|i| {
                let op = CircleOp::Device { device: "j".into() };
                forge(&stranger, root.clone(), op, 10 + i)
            })
            .filter(|s| hash(s) < add_x)
            .take(16)
            .collect();
        c.merge(&junk).unwrap();
        assert!(!c.heads().contains(&add_x), "the heads do not hold the add");
        let n = c.entries().len();
        assert_eq!(c.remove(&h, &x.key(), vec![], 500), Ok(true));
        assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
        assert_eq!(c.entries().len(), n + 1);
        same_every_order(&c);
        // 17 adds of X beside each other: the first removal names 15 of them and leaves X in.
        let mut c = Circle::found(&h, "H", 1);
        let adds: Vec<Signed> = (0..17)
            .map(|i| forge(&h, root.clone(), add_op(&x, "X"), 10 + i))
            .collect();
        c.merge(&adds).unwrap();
        let n = c.entries().len();
        assert_eq!(
            c.remove(&h, &x.key(), vec![], 500),
            Err(CircleError::StillMember)
        );
        assert!(c.is_member(&x.key()) && !c.was_removed(&x.key()));
        assert_eq!(c.entries().len(), n + 1);
        assert_eq!(c.remove(&h, &x.key(), vec![], 501), Ok(true));
        assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
        same_every_order(&c);
    }

    // 971 item 2 (W5): the computer being removed mints 20 and 40 heads that do not hold its add (void entries are
    // heads too) and that all sort below the one head that does. The 16 lowest heads then hold neither the target's
    // add nor, for a remover that is not the founder, the remover's own. The first removal still takes the target out,
    // in every arrival order, and its entry opens: at most 16 parents and 2048 bytes, with the longest marks given.
    #[test]
    fn t971_junk_heads_of_the_target_do_not_hide_its_add_from_the_first_removal() {
        let (h, x, y) = (id(1), id(11), id(12));
        for (n, by) in [(20, &h), (40, &h), (20, &y), (40, &y)] {
            let mut c = Circle::found(&h, "H", 1);
            assert!(c.add(&h, x.key(), "X", 2).unwrap());
            assert!(c.add(&h, y.key(), "Y", 3).unwrap());
            let (root, tip) = (vec![c.id().to_string()], c.heads()[0].clone());
            let junk: Vec<Signed> = (0i64..)
                .map(|i| {
                    let device = format!("j{i}");
                    forge(&x, root.clone(), CircleOp::Device { device }, 10 + i)
                })
                .filter(|s| hash(s) < tip)
                .take(n)
                .collect();
            c.merge(&junk).unwrap();
            let heads = c.heads();
            assert!(heads.len() == 16 && !heads.contains(&tip), "junk only");
            let seen: Vec<Mark> = (0..16).map(|i| mark_of(format!("{i:064}"), 1)).collect();
            assert_eq!(c.remove(by, &x.key(), seen, 900), Ok(true), "{n} heads");
            assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
            assert_eq!(names(&c), vec!["H", "Y"]);
            let last = c.entries().last().unwrap();
            let (_, signer, e) = open(last).expect("the removal opens");
            assert!(signer == by.key() && matches!(e.op, CircleOp::Remove { .. }));
            assert!(e.parents.len() <= 16 && last.body.len() <= MAX_BODY);
            same_every_order(&c);
        }
    }

    // A computer taken out by a removal that did not see it name its device id, then put back: its old naming is void
    // for good, and `bind` refuses to sign a new one because the void entry is still listed by `devices_of`.
    #[test]
    fn h4_finding_a_computer_put_back_can_name_its_device_again() {
        let (h, cc, x) = (id(1), id(2), id(11));
        let mut c = Circle::found(&h, "Home", 1);
        assert!(c.add(&h, cc.key(), "C", 2).unwrap());
        assert!(c.add(&h, x.key(), "X", 3).unwrap());
        let old = c.heads();
        assert!(c.bind(&h, "dh", 4).unwrap());
        assert!(c.remove(&h, &x.key(), vec![], 5).unwrap());
        assert_eq!(c.device_key("dh"), Some(h.key()));
        c.merge(&[forge(&x, old, rm(&h), 6)]).unwrap();
        assert_eq!(names(&c), vec!["C"], "the accepted downtime");
        assert!(c.add(&cc, h.key(), "Home", 7).unwrap());
        assert_eq!(names(&c), vec!["C", "Home"]);
        let again = c.bind(&h, "dh", 8);
        assert_eq!(
            c.device_key("dh"),
            Some(h.key()),
            "Home is a member again, bind returned {again:?}, and its device id stays unnamed"
        );
        // Control: the naming that counts is signed once, also for an id two computers named (it is neither's).
        let n = c.entries().len();
        assert_eq!(c.bind(&h, "dh", 9), Ok(false));
        assert_eq!(c.bind(&cc, "dh", 10), Ok(true));
        assert_eq!(c.device_key("dh"), None);
        assert_eq!(
            (c.bind(&h, "dh", 11), c.bind(&cc, "dh", 12)),
            (Ok(false), Ok(false))
        );
        assert_eq!(c.entries().len(), n + 1);
        same_every_order(&c);
    }

    // `was_removed` is true for a key that was never in the circle once any member (or backdating ex-member) signs a
    // Remove of it; the shell drops such a key from its linked devices.
    #[test]
    fn h4_finding_was_removed_is_only_for_keys_that_were_in() {
        let (h, x, never) = (id(1), id(11), id(77));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let old = c.heads();
        assert!(c.remove(&h, &x.key(), vec![], 3).unwrap());
        c.merge(&[forge(&x, old, rm(&never), 4)]).unwrap();
        assert!(
            !c.was_removed(&never.key()),
            "a removed computer's backdated Remove marks a key that was never added as removed"
        );
        // The same with an add the removed computer backdates beside it: that add does not count, so the key was
        // never in. Control: X, which was in, reads as removed.
        let also = id(78);
        let old = vec![hash(&c.entries()[1])];
        let add = forge(&x, old, add_op(&also, "Z"), 5);
        let gone = forge(&x, vec![hash(&add)], rm(&also), 6);
        c.merge(&[add, gone]).unwrap();
        assert!(!c.is_member(&also.key()) && !c.was_removed(&also.key()));
        assert!(c.was_removed(&x.key()));
        same_every_order(&c);
    }

    // rev983 A1: a chain of waiting entries (W1 waits for M, W2 is built on W1, both name every head) takes no head
    // away; honest entries signed meanwhile fold; when M comes the chain folds, its tip is a head, and the next honest
    // entry sees everything.
    #[test]
    fn rev983_a_chain_of_waiting_entries_takes_no_head_and_folds_when_the_parent_comes() {
        let (h, x, y, thief) = (id(1), id(11), id(12), id(66));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        assert!(c.add(&h, y.key(), "Y", 3).unwrap());
        let heads0 = c.heads();
        let m = forge(&x, heads0.clone(), rm(&y), 4);
        let mut p1 = heads0.clone();
        p1.push(hash(&m));
        let dx = CircleOp::Device {
            device: "dx".into(),
        };
        let w1 = forge(&x, p1, dx, 5);
        let mut p2 = heads0.clone();
        p2.push(hash(&w1));
        let w2 = forge(&thief, p2, add_op(&thief, "T"), 6);
        assert_eq!(c.merge(&[w2.clone(), w1.clone()]), Ok(true));
        assert_eq!(
            c.heads(),
            heads0,
            "waiting entries are not heads and hide none"
        );
        assert_eq!(c.remove(&h, &x.key(), vec![], 7), Ok(true));
        assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
        assert_eq!(c.bind(&h, "dh", 8), Ok(true));
        let mid = c.heads();
        assert_eq!(mid.len(), 1);
        assert_eq!(c.merge(&[m]), Ok(true));
        // M is X's removal of Y from before X's own removal: it counts (rule A), Y is out; X's bind beside its removal
        // and the thief's add of itself do not count.
        assert_eq!(names(&c), vec!["H"]);
        assert_eq!(c.device_key("dh"), Some(h.key()));
        assert_eq!(c.device_key("dx"), None);
        let hs = c.heads();
        assert!(
            hs.len() == 2 && hs.contains(&hash(&w2)) && hs.contains(&mid[0]),
            "{hs:?}"
        );
        assert_eq!(c.add(&h, y.key(), "Y", 9), Ok(true));
        assert_eq!(c.heads().len(), 1);
        same_every_order(&c);
    }

    // rev983 A2: at the cap an honest removal is Err(Full), one below it is taken and counts. The cap is filled here
    // by a stranger's waiting entries (ticket 971 owns the cap; this only pins what `remove` says).
    #[test]
    fn rev983_at_the_cap_a_removal_is_an_error_and_one_below_it_counts() {
        let (h, x, stranger) = (id(1), id(11), id(99));
        let junk: Vec<Signed> = (0..MAX_ENTRIES as i64 - 2)
            .map(|i| {
                let op = CircleOp::Device { device: "j".into() };
                forge(&stranger, vec![format!("{i:064}")], op, 10 + i)
            })
            .collect();
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        c.merge(&junk).unwrap();
        assert_eq!(c.entries().len(), MAX_ENTRIES);
        assert_eq!(c.heads().len(), 1);
        assert_eq!(c.remove(&h, &x.key(), vec![], 500), Err(CircleError::Full));
        assert!(c.is_member(&x.key()));
        let mut d = Circle::found(&h, "H", 1);
        assert!(d.add(&h, x.key(), "X", 2).unwrap());
        d.merge(&junk[..junk.len() - 1]).unwrap();
        assert_eq!(d.entries().len(), MAX_ENTRIES - 1);
        assert_eq!(d.remove(&h, &x.key(), vec![], 500), Ok(true));
        assert!(!d.is_member(&x.key()) && d.was_removed(&x.key()));
    }

    // rev983 A3: a removed key cannot name a device id (through `bind` or a forged entry beside or on top of its
    // removal), its void claim of a member's id does not block the member, two members naming one id leave it to
    // neither in every order, and `binds` is the same whatever order the entries came in.
    #[test]
    fn rev983_binds_of_removed_keys_and_contested_ids() {
        let (h, b, x) = (id(1), id(2), id(11));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, b.key(), "B", 2).unwrap());
        assert!(c.add(&h, x.key(), "X", 3).unwrap());
        assert_eq!(c.bind(&x, "dseen", 4), Ok(true));
        let old = c.heads();
        assert!(c.remove(&h, &x.key(), vec![], 5).unwrap());
        assert_eq!(c.bind(&x, "dh", 6), Err(CircleError::NotAMember));
        let dh = || CircleOp::Device {
            device: "dh".into(),
        };
        let beside = forge(&x, old, dh(), 6);
        let on_top = forge(&x, c.heads(), dh(), 7);
        c.merge(&[beside, on_top]).unwrap();
        assert!(!c.binds.contains(&("dh".to_string(), x.key())));
        assert!(
            c.binds.contains(&("dseen".to_string(), x.key())),
            "the naming its removal saw counts"
        );
        assert_eq!((c.device_key("dh"), c.device_key("dseen")), (None, None));
        assert_eq!(c.bind(&h, "dh", 8), Ok(true));
        assert_eq!(c.device_key("dh"), Some(h.key()));
        assert_eq!(c.bind(&b, "db", 9), Ok(true));
        assert_eq!(c.bind(&h, "db", 10), Ok(true));
        assert_eq!(c.device_key("db"), None);
        let mut rev = c.entries().to_vec();
        rev.reverse();
        let d = Circle::from_entries(&rev).unwrap();
        assert_eq!(d.binds, c.binds);
        assert_eq!(d.devices, c.devices);
        same_every_order(&c);
    }

    // rev983 F2 (the reviewer's observation, now asserting the fix). K was a member (X added it) and Home validly
    // removed it. X then signs a removal of ITSELF from before it added K: X's add of K no longer counts, and K, which
    // Home took out while it was in, still reads removed (a computer linked to K drops the link), in every order.
    #[test]
    fn rev983_a_removed_key_still_reads_removed_after_its_adder_backdates_its_own_removal() {
        let (h, x, k) = (id(1), id(11), id(12));
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        let old = c.heads();
        assert!(c.add(&x, k.key(), "K", 3).unwrap());
        assert!(c.is_member(&k.key()));
        assert!(c.remove(&h, &k.key(), vec![], 4).unwrap());
        assert!(c.was_removed(&k.key()) && !c.is_member(&k.key()));
        c.merge(&[forge(&x, old, rm(&x), 5)]).unwrap();
        assert_eq!(names(&c), vec!["H"]);
        assert!(c.was_removed(&x.key()));
        assert!(
            !c.is_member(&k.key()),
            "K never ends as a member: the promise holds"
        );
        assert!(
            c.was_removed(&k.key()),
            "K was in when Home took it out: it still reads removed"
        );
        same_every_order(&c);
        // The same when another key of X's (X2, which X added) signs the backdated removal of X.
        let x2 = id(13);
        let mut c = Circle::found(&h, "H", 1);
        assert!(c.add(&h, x.key(), "X", 2).unwrap());
        assert!(c.add(&x, x2.key(), "X2", 3).unwrap());
        let old = c.heads();
        assert!(c.add(&x, k.key(), "K", 4).unwrap());
        assert!(c.remove(&h, &k.key(), vec![], 5).unwrap());
        c.merge(&[forge(&x2, old, rm(&x), 6)]).unwrap();
        assert_eq!(names(&c), vec!["H", "X2"]);
        assert!(!c.is_member(&k.key()) && c.was_removed(&k.key()));
        same_every_order(&c);
    }

    // ---- 971b: follow-ups (probes B, C and D) ----
    /// A circle from `make(t)` whose first head sorts in the upper half, so that heads below it are cheap to find.
    fn high_tip(make: impl Fn(i64) -> Circle) -> (Circle, String) {
        (0..)
            .map(|t| {
                let c = make(t);
                let tip = c.heads()[0].clone();
                (c, tip)
            })
            .find(|(_, tip)| tip.as_str() >= "8")
            .unwrap()
    }

    /// `n` entries `by` signs on the founding entry alone whose hashes sort below `below`: heads that hold nothing.
    fn junk_heads(by: &Identity, c: &Circle, below: &str, n: usize) -> Vec<Signed> {
        let root = vec![c.id().to_string()];
        (0i64..)
            .map(|i| {
                let device = format!("j{i}");
                forge(by, root.clone(), CircleOp::Device { device }, 10_000 + i)
            })
            .filter(|s| hash(s).as_str() < below)
            .take(n)
            .collect()
    }

    /// H's circle with X and Y in it and `n` heads of X that hold nothing, all below the one head that holds Y's add.
    fn y_under_junk_heads(n: usize) -> (Circle, [Identity; 3]) {
        let (h, x, y) = (id(1), id(11), id(12));
        let (mut c, tip) = high_tip(|t| {
            let mut c = Circle::found(&h, "H", 1);
            assert!(c.add(&h, x.key(), "X", 2).unwrap());
            assert!(c.add(&h, y.key(), "Y", 3 + t).unwrap());
            c
        });
        let junk = junk_heads(&x, &c, &tip, n);
        c.merge(&junk).unwrap();
        assert!(
            !c.heads().contains(&tip),
            "the 16 lowest heads hold nothing"
        );
        (c, [h, x, y])
    }

    // Probe D: another member mints 16 and 40 heads that hold nothing. Y is not the founder, so the 16 lowest heads do
    // not hold its add: an entry on those alone does not count (it rests on no add of its signer) and still takes a
    // log slot. Every entry names an add of its signer first, so Y's naming of its device id and its add of Z count,
    // in every arrival order, and both entries open.
    #[test]
    fn t971b_a_bind_and_an_add_by_a_computer_that_is_not_the_founder_count_under_junk_heads() {
        let z = id(15);
        for n in [16, 40] {
            let (mut c, [_, _, y]) = y_under_junk_heads(n);
            let before = c.entries().len();
            assert_eq!(c.bind(&y, "dy", 50), Ok(true), "{n} heads");
            assert_eq!(c.device_key("dy"), Some(y.key()), "{n} heads");
            assert_eq!(c.add(&y, z.key(), "Z", 51), Ok(true), "{n} heads");
            assert_eq!(names(&c), vec!["H", "X", "Y", "Z"]);
            assert_eq!(c.entries().len(), before + 2);
            for s in &c.entries()[before..] {
                let (_, signer, e) = open(s).expect("the entry opens");
                assert!(signer == y.key() && e.parents.len() <= MAX_PARENTS);
                assert!(s.body.len() <= MAX_BODY);
            }
            same_every_order(&c);
        }
    }

    // The check in `bind` itself: were an entry signed on the heads alone (here this computer's adds are made unknown
    // by hand), its naming does not count, and `bind` says so instead of `Ok(true)`. The next one counts.
    #[test]
    fn t971b_a_naming_that_does_not_count_is_an_error() {
        let (mut c, [_, _, y]) = y_under_junk_heads(16);
        c.adds.remove(&y.key());
        assert_eq!(c.bind(&y, "dy", 50), Err(CircleError::NotAMember));
        assert_eq!(c.device_key("dy"), None);
        assert_eq!(c.bind(&y, "dy", 51), Ok(true));
        assert_eq!(c.device_key("dy"), Some(y.key()));
        same_every_order(&c);
    }

    // Probe B: 16 and 30 adds of the target in one chain under one head, then two such chains beside each other. A
    // removal on the heads sees every one of them. The removal names the deepest adds first and leaves out an add
    // that a parent it named already holds, so one removal takes the target out (the shallowest 15 left it in).
    #[test]
    fn t971b_many_adds_of_the_target_in_chains_go_with_one_removal() {
        let (h, x) = (id(1), id(11));
        for (chains, n) in [(1, 16), (1, 30), (2, 20)] {
            let mut c = Circle::found(&h, "H", 1);
            let mut tips = vec![];
            for k in 0..chains {
                let mut tip = c.id().to_string();
                for i in 0..n {
                    let s = forge(&h, vec![tip], add_op(&x, "X"), 10 + 100 * k + i);
                    tip = hash(&s);
                    c.merge(&[s]).unwrap();
                }
                tips.push(tip);
            }
            tips.sort();
            assert_eq!(c.heads(), tips);
            assert_eq!(c.adds[&x.key()].len(), (chains * n) as usize);
            let before = c.entries().len();
            assert_eq!(
                c.remove(&h, &x.key(), vec![], 500),
                Ok(true),
                "{chains} chains of {n}"
            );
            assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
            assert_eq!(c.entries().len(), before + 1);
            let (_, _, e) = open(c.entries().last().unwrap()).expect("the removal opens");
            assert!(tips.iter().all(|t| e.parents.contains(t)));
            same_every_order(&c);
        }
    }

    // Probe C: X (the target) added M, an honest computer, and M named its device id; X then mints 16 heads that hold
    // nothing and sort below the head that holds M. A removal names the heads its target did not sign before the
    // target's own, so M's head is named and M stays. When X signs one entry of its own on top of M's (every head is
    // then X's, and X chooses which are lowest), that head is left out: X's add of M is beside the removal and does
    // not count, so M goes out together with X, is not marked removed, and `remove` still says `Ok(true)`.
    #[test]
    fn t971b_a_removal_names_heads_its_target_did_not_sign_first_and_a_head_left_out_voids_what_the_target_added(
    ) {
        let (h, x, m) = (id(1), id(11), id(13));
        for capped in [false, true] {
            let (mut c, tip) = high_tip(|t| {
                let mut c = Circle::found(&h, "H", 1);
                assert!(c.add(&h, x.key(), "X", 2).unwrap());
                assert!(c.add(&x, m.key(), "M", 3).unwrap());
                assert!(c.bind(&m, "dm", 4 + t).unwrap());
                if capped {
                    assert!(c.bind(&x, "dx", 5 + t).unwrap());
                }
                c
            });
            let junk = junk_heads(&x, &c, &tip, 16);
            c.merge(&junk).unwrap();
            assert!(
                !c.heads().contains(&tip),
                "the 16 lowest heads hold nothing"
            );
            assert_eq!(c.device_key("dm"), Some(m.key()));
            assert_eq!(c.remove(&h, &x.key(), vec![], 900), Ok(true));
            assert!(!c.is_member(&x.key()) && c.was_removed(&x.key()));
            if capped {
                assert_eq!(names(&c), vec!["H"], "M went out with X");
                assert!(!c.was_removed(&m.key()) && c.device_key("dm").is_none());
            } else {
                assert_eq!(names(&c), vec!["H", "M"], "M's own head was named");
                assert_eq!(c.device_key("dm"), Some(m.key()));
            }
            same_every_order(&c);
        }
    }

    // ---- the paper recovery key (PR 935, ported onto amendment 2; design 945-circle-rule.md, W4 and "935 port") ----

    /// A throwaway paper key and its code (fixed entropy, never a real one).
    fn paper(n: u8) -> (RecoveryKey, zeroize::Zeroizing<String>) {
        RecoveryKey::from_entropy(&[n; 20])
    }

    /// An entry signed by `by` at the circle's heads, as another machine would send it.
    fn signed(c: &Circle, by: &Identity, op: CircleOp, at: i64) -> Signed {
        forge(by, c.heads(), op, at)
    }

    fn enrol_op(p: &RecoveryKey) -> CircleOp {
        CircleOp::Recovery { key: p.key() }
    }

    /// `late` arriving on `base` one entry at a time, in every order: `never` holds after each arrival, and every
    /// order ends with the same members, removals, device ids and paper keys. Returns that end.
    fn every_arrival(base: &Circle, late: &[Signed], never: &dyn Fn(&Circle)) -> Circle {
        fn go(c: &Circle, rest: &[Signed], never: &dyn Fn(&Circle), ends: &mut Vec<Circle>) {
            never(c);
            if rest.is_empty() {
                ends.push(c.clone());
            }
            for i in 0..rest.len() {
                let mut d = c.clone();
                d.merge(&rest[i..=i]).unwrap();
                let mut left = rest.to_vec();
                left.remove(i);
                go(&d, &left, never, ends);
            }
        }
        let mut ends = vec![];
        go(base, late, never, &mut ends);
        let state = |c: &Circle| {
            (
                keys(c),
                c.papers.clone(),
                c.removed.clone(),
                c.devices.clone(),
            )
        };
        assert!(
            ends.iter().all(|e| state(e) == state(&ends[0])),
            "an arrival order folded differently"
        );
        ends.swap_remove(0)
    }

    // From the PR 935 security review: after re-enrolment the OLD paper key must not add a computer, whatever parents
    // it names.
    #[test]
    fn h_old_paper_backdates_an_add_after_replacement() {
        let (home, laptop, thief, thief2) = (id(1), id(2), id(9), id(10));
        let (p1, _) = RecoveryKey::from_entropy(&[7; 20]);
        let (p2, _) = RecoveryKey::from_entropy(&[8; 20]);
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p1.key(), 2).unwrap());
        let at_e1 = c.heads();
        c.add(&home, laptop.key(), "Laptop", 3).unwrap();
        c.bind(&home, "dh", 4).unwrap();
        c.bind(&laptop, "dl", 5).unwrap();
        assert!(c.enroll(&home, p2.key(), 6).unwrap());
        assert_eq!(c.recovery().map(|r| r.key), Some(p2.key()));
        assert_eq!(
            c.recover(&p1, thief.key(), "T", 7),
            Err(CircleError::NotAMember)
        );
        // Negative control: forged at the current heads, refused.
        let add2 = CircleOp::Add {
            key: thief2.key(),
            name: "T2".into(),
            via: Via::Pair,
            headless: false,
        };
        c.merge(&[forge(p1.identity(), c.heads(), add2, 7)])
            .unwrap();
        assert!(
            !c.is_member(&thief2.key()),
            "control: at heads the old paper is refused"
        );
        // Backdated: parents = the entry that enrolled the old paper.
        let add = CircleOp::Add {
            key: thief.key(),
            name: "T".into(),
            via: Via::Pair,
            headless: false,
        };
        c.merge(&[forge(p1.identity(), at_e1, add, 7)]).unwrap();
        let took_over = c.is_member(&thief.key());
        if took_over {
            // and the thief's computer is a full member: it removes the owner's computers.
            c.remove(&thief, &home.key(), vec![], 8).unwrap();
            c.remove(&thief, &laptop.key(), vec![], 8).unwrap();
            eprintln!(
                "members after takeover: {:?}",
                c.members().map(|m| m.name.clone()).collect::<Vec<_>>()
            );
        }
        assert!(
            !took_over,
            "a replaced paper key still adds a computer by naming old parents"
        );
    }

    #[test]
    fn with_every_computer_gone_the_paper_key_alone_adds_a_new_computer() {
        let (home, laptop, new) = (id(1), id(2), id(5));
        let mut c = Circle::found(&home, "Home", 1);
        let (key, code) = paper(7);
        assert!(c.enroll(&home, key.key(), 2).unwrap());
        drop(key);
        c.add(&home, laptop.key(), "Laptop", 3).unwrap();
        let written = RecoveryKey::from_code(&code).expect("the code reads back");
        assert_eq!(c.recovery().map(|r| r.key), Some(written.key()));
        assert!(
            !c.is_member(&written.key()) && keys(&c).len() == 2,
            "an offline member of its own kind, never a computer"
        );
        // Home and Laptop are gone. A new computer holds the circle's entries and the person types the code from paper.
        let mut on_new = Circle::from_entries(c.entries()).unwrap();
        let typed = RecoveryKey::from_code(&code.to_lowercase().replace('-', " ")).unwrap();
        assert!(on_new.recover(&typed, new.key(), "New laptop", 10).unwrap());
        assert!(on_new.is_member(&new.key()));
        // Every copy folds to the same members, and the new computer is a full member: it adds the next one itself.
        assert_eq!(
            keys(&Circle::from_entries(on_new.entries()).unwrap()),
            keys(&on_new)
        );
        assert!(on_new.add(&new, id(6).key(), "Phone", 11).unwrap());
    }

    #[test]
    fn the_paper_key_signs_only_the_add_of_a_computer() {
        let (home, laptop) = (id(1), id(2));
        let ((key, _), (second, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, key.key(), 2).unwrap());
        c.add(&home, laptop.key(), "Laptop", 3).unwrap();
        let p = key.identity();
        // Through this machine's own calls: refused before anything is signed.
        assert_eq!(
            c.remove(p, &laptop.key(), vec![], 4),
            Err(CircleError::NotAMember)
        );
        assert_eq!(c.enroll(p, second.key(), 4), Err(CircleError::NotAMember));
        assert_eq!(c.bind(p, "dp", 4), Err(CircleError::NotAMember));
        // Signed anyway and sent from elsewhere: none of it counts, and no computer can make the paper key a computer.
        let sent = [
            signed(
                &c,
                p,
                CircleOp::Remove {
                    key: laptop.key(),
                    seen: vec![],
                },
                4,
            ),
            signed(&c, p, CircleOp::Recovery { key: second.key() }, 4),
            signed(
                &c,
                p,
                CircleOp::Device {
                    device: "dp".into(),
                },
                4,
            ),
            signed(
                &c,
                &home,
                CircleOp::Add {
                    key: key.key(),
                    name: "Paper".into(),
                    via: Via::Pair,
                    headless: false,
                },
                4,
            ),
        ];
        assert!(c.merge(&sent).unwrap());
        assert!(c.is_member(&laptop.key()) && !c.is_member(&key.key()));
        assert_eq!(c.recovery().map(|r| r.key), Some(key.key()));
        assert_eq!(c.device_key("dp"), None);
        // The paper key is never made a computer, and the refusal says so (round 4: its own error, not "already a member").
        assert_eq!(c.add(&home, key.key(), "Paper", 5), Err(CircleError::Clash));
        // Positive control: the add of a computer counts.
        assert!(c.recover(&key, id(3).key(), "Phone", 6).unwrap());
    }

    #[test]
    fn a_mistyped_or_another_paper_key_is_refused() {
        let (home, new) = (id(1), id(5));
        let ((key, code), (other, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert_eq!(
            c.recover(&key, new.key(), "New", 2),
            Err(CircleError::NotAMember),
            "no paper key enrolled yet"
        );
        assert!(c.enroll(&home, key.key(), 2).unwrap());
        // One character copied wrong: the check characters catch it.
        let mut typo = code.as_bytes().to_vec();
        typo[0] = if typo[0] == b'A' { b'B' } else { b'A' };
        assert!(RecoveryKey::from_code(std::str::from_utf8(&typo).unwrap()).is_none());
        // A well-formed code of another paper key: refused, and its add, signed and sent anyway, does not count.
        assert_eq!(
            c.recover(&other, new.key(), "New", 3),
            Err(CircleError::NotAMember)
        );
        let forged = signed(
            &c,
            other.identity(),
            CircleOp::Add {
                key: new.key(),
                name: "New".into(),
                via: Via::Pair,
                headless: false,
            },
            3,
        );
        assert!(c.merge(&[forged]).unwrap());
        assert!(!c.is_member(&new.key()));
        // Positive control: the code as written on the paper.
        let written = RecoveryKey::from_code(&code).unwrap();
        assert!(c.recover(&written, new.key(), "New", 4).unwrap());
    }

    #[test]
    fn a_paper_add_counts_only_on_top_of_the_entry_that_enrolled_its_key() {
        let (home, thief) = (id(1), id(9));
        let ((p1, _), (p2, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p1.key(), 2).unwrap());
        assert!(c.enroll(&home, p2.key(), 3).unwrap());
        let before = c.heads();
        assert!(
            c.enroll(&home, p1.key(), 4).unwrap(),
            "the first sheet again"
        );
        // Signed by it beside its second enrolment, not on top of it: refused whichever way the fold orders the two
        // (several clocks, so some land after the enrolment by hash).
        let add = || CircleOp::Add {
            key: thief.key(),
            name: "T".into(),
            via: Via::Pair,
            headless: false,
        };
        let sent: Vec<Signed> = (5..13)
            .map(|at| forge(p1.identity(), before.clone(), add(), at))
            .collect();
        assert!(c.merge(&sent).unwrap());
        assert!(!c.is_member(&thief.key()));
        // Positive control: on top of its enrolment it counts.
        assert!(c.recover(&p1, thief.key(), "T", 14).unwrap());
    }

    #[test]
    fn the_paper_key_names_the_computer_that_enrolled_it_and_goes_with_its_removal() {
        let (home, laptop) = (id(1), id(2));
        let (key, _) = paper(7);
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        assert!(c.enroll(&laptop, key.key(), 3).unwrap());
        assert_eq!(
            c.recovery().map(|r| (r.key, r.by, r.since)),
            Some((key.key(), laptop.key(), 3))
        );
        // The laptop is removed (935 round 2, rule 2a; before it the paper key stayed and the UI was to ask): the
        // removal saw the enrolment the laptop signed and retires it. No paper key stands, and the old sheet adds
        // nothing.
        c.remove(&home, &laptop.key(), vec![], 4).unwrap();
        assert!(c.recovery().is_none() && c.papers().is_empty());
        assert_eq!(
            c.recover(&key, id(5).key(), "New", 5),
            Err(CircleError::NotAMember)
        );
    }

    #[test]
    fn an_old_circle_without_a_paper_key_still_loads_and_can_enrol_one() {
        let (home, laptop) = (id(1), id(2));
        // Bodies exactly as builds before the paper key wrote them.
        let found = Signed::make(
            &home,
            DOMAIN,
            r#"{"parents":[],"at":1,"op":{"op":"found","name":"Home"}}"#.into(),
        );
        let add = Signed::make(
            &home,
            DOMAIN,
            format!(
                r#"{{"parents":["{}"],"at":2,"op":{{"op":"add","key":"{}","name":"Laptop"}}}}"#,
                hash(&found),
                laptop.key().to_hex()
            ),
        );
        let mut c = Circle::from_entries(&[add, found]).unwrap();
        assert_eq!(c.id(), Circle::found(&home, "Home", 1).id());
        assert_eq!(
            keys(&c),
            keys(&{
                let mut fresh = Circle::found(&home, "Home", 1);
                fresh.add(&home, laptop.key(), "Laptop", 2).unwrap();
                fresh
            })
        );
        assert!(c.recovery().is_none());
        let (key, _) = paper(7);
        assert!(c.enroll(&laptop, key.key(), 3).unwrap());
        assert_eq!(c.recovery().map(|r| r.key), Some(key.key()));
    }

    // (a) W4's open case (design 945-circle-rule.md, "935 port"). The thief holds a stolen computer T and the first
    // paper sheet. Home removes T and replaces the paper key. T, removed, backdates a removal of Home on what it saw:
    // by rule C that voids Home's new enrolment (it rests on an add T saw). The old enrolment T saw must not stand
    // again: the old sheet adds nothing and T's own `Recovery` enrols nothing, in every arrival order. The circle
    // ends empty and without a paper key (downtime, pairing anew), never the thief's.
    #[test]
    fn p935_a_removed_thief_cannot_use_an_old_enrolment_it_saw_to_add_anything() {
        let (home, t, t2) = (id(1), id(9), id(10));
        let ((p1, _), (p2, _), (pt, _)) = (paper(7), paper(8), paper(6));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p1.key(), 2).unwrap());
        assert!(c.add(&home, t.key(), "T", 3).unwrap());
        let saw = c.heads();
        assert!(c.remove(&home, &t.key(), vec![], 4).unwrap());
        assert!(c.enroll(&home, p2.key(), 5).unwrap());
        assert_eq!(c.recovery().map(|r| r.key), Some(p2.key()));
        let own = forge(&t, saw.clone(), enrol_op(&pt), 8);
        let late = [
            forge(&t, saw.clone(), rm(&home), 6),
            forge(p1.identity(), saw.clone(), add_op(&t2, "T2"), 7),
            forge(pt.identity(), vec![hash(&own)], add_op(&t, "T"), 9),
            own,
            forge(&t, saw, add_op(&t2, "T2"), 10),
            signed(&c, p1.identity(), add_op(&t, "T"), 11),
        ];
        let end = every_arrival(&c, &late, &|d| {
            assert!(
                !d.is_member(&t.key()) && !d.is_member(&t2.key()),
                "the thief added a computer"
            );
            assert!(
                !d.is_paper(&p1.key()) && !d.is_paper(&pt.key()),
                "a replaced paper key, or the thief's own, stands"
            );
        });
        assert!(keys(&end).is_empty() && end.recovery().is_none());
        assert!(end.was_removed(&t.key()) && end.was_removed(&home.key()));
        assert_eq!(
            end.clone().recover(&p1, t2.key(), "T2", 12),
            Err(CircleError::NotAMember)
        );
        same_every_order(&end);
    }

    // (b) A replaced paper key adds nothing: on top of its replacement, beside it, or backdated onto its own
    // enrolment with a clock from before the replacement; and what a computer it "added" signs counts for nothing.
    #[test]
    fn p935_b_a_replaced_paper_key_adds_nothing_after_beside_or_backdated_before_its_replacement() {
        let (home, phone, t, t2, t3) = (id(1), id(3), id(9), id(10), id(11));
        let ((p1, _), (p2, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p1.key(), 2).unwrap());
        let at_enrolment = c.heads();
        // Positive control: what the paper key added while it stood, seen by its replacement, stays.
        assert!(c.recover(&p1, phone.key(), "Phone", 3).unwrap());
        let before = c.heads();
        assert!(c.enroll(&home, p2.key(), 5).unwrap());
        let backdated = forge(p1.identity(), at_enrolment, add_op(&t, "T"), 2);
        let late = [
            forge(&t, vec![hash(&backdated)], add_op(&t2, "T2"), 6),
            backdated,
            forge(p1.identity(), before, add_op(&t2, "T2"), 5),
            signed(&c, p1.identity(), add_op(&t3, "T3"), 9),
        ];
        let end = every_arrival(&c, &late, &|d| {
            assert!(
                [&t, &t2, &t3].iter().all(|k| !d.is_member(&k.key())),
                "a replaced paper key added a computer"
            );
            assert!(d.is_member(&phone.key()) && d.is_member(&home.key()));
            assert_eq!(d.recovery().map(|r| r.key), Some(p2.key()));
        });
        assert_eq!(
            c.recover(&p1, t3.key(), "T3", 10),
            Err(CircleError::NotAMember)
        );
        same_every_order(&end);
        // Positive control: the new sheet adds.
        let mut end = end;
        assert!(end.recover(&p2, t3.key(), "Tablet", 11).unwrap());
    }

    // (c) The paper key cannot remove, bind or enrol, at this machine's calls or signed elsewhere, on top of the
    // circle or backdated onto its own enrolment; and the key it tried to enrol adds nothing.
    #[test]
    fn p935_c_the_paper_key_cannot_remove_bind_or_enrol_wherever_it_hangs_the_entry() {
        let (home, laptop, t) = (id(1), id(2), id(9));
        let ((key, _), (second, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, key.key(), 2).unwrap());
        let on_enrolment = c.heads();
        assert!(c.add(&home, laptop.key(), "Laptop", 3).unwrap());
        let p = key.identity();
        assert_eq!(
            c.remove(p, &laptop.key(), vec![], 4),
            Err(CircleError::NotAMember)
        );
        assert_eq!(c.enroll(p, second.key(), 4), Err(CircleError::NotAMember));
        assert_eq!(c.bind(p, "dp", 4), Err(CircleError::NotAMember));
        let device = || CircleOp::Device {
            device: "dp".into(),
        };
        let enrolled = forge(p, on_enrolment.clone(), enrol_op(&second), 4);
        let late = [
            forge(p, on_enrolment.clone(), rm(&laptop), 4),
            forge(p, on_enrolment, device(), 4),
            signed(&c, p, rm(&home), 5),
            signed(&c, p, device(), 5),
            forge(second.identity(), vec![hash(&enrolled)], add_op(&t, "T"), 6),
            enrolled,
        ];
        let end = every_arrival(&c, &late, &|d| {
            assert_eq!(
                keys(d).len(),
                2,
                "the paper key removed or added a computer"
            );
            assert!(!d.was_removed(&laptop.key()) && !d.was_removed(&home.key()));
            assert!(!d.is_member(&t.key()) && !d.is_member(&key.key()));
            assert!(
                d.device_key("dp").is_none() && d.binds.iter().all(|(_, k)| *k != key.key()),
                "the paper key named a device"
            );
            assert_eq!(
                d.papers.iter().map(|p| p.key).collect::<Vec<_>>(),
                vec![key.key()],
                "the paper key enrolled another"
            );
        });
        // Positive control: the add of a computer counts.
        let mut end = end;
        assert!(end.recover(&key, id(3).key(), "Phone", 7).unwrap());
        same_every_order(&end);
    }

    // (d) An honest person who lost every computer: the paper alone adds a new one, which is a member like any
    // other: it removes the lost ones, names its device and replaces the paper key.
    #[test]
    fn p935_d_with_every_computer_lost_the_paper_key_adds_one_that_removes_the_lost_ones() {
        let (home, laptop, new) = (id(1), id(2), id(5));
        let ((key, code), (second, _)) = (paper(7), paper(8));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, key.key(), 2).unwrap());
        assert!(c.add(&home, laptop.key(), "Laptop", 3).unwrap());
        assert!(c.bind(&laptop, "dl", 4).unwrap());
        drop(key);
        let mut on_new = Circle::from_entries(c.entries()).unwrap();
        let typed = RecoveryKey::from_code(&code).expect("the code reads back");
        assert!(on_new.recover(&typed, new.key(), "New", 10).unwrap());
        assert!(on_new.is_member(&new.key()));
        assert!(on_new.remove(&new, &home.key(), vec![], 11).unwrap());
        assert!(on_new.remove(&new, &laptop.key(), vec![], 12).unwrap());
        assert_eq!(keys(&on_new), vec![new.key()]);
        assert!(on_new.was_removed(&home.key()) && on_new.was_removed(&laptop.key()));
        // 935 round 2, rule 2a (before it the paper key outlived its enroller): the removal of Home saw the enrolment
        // Home signed and retires it. The computer the sheet added stays, and enrols the next sheet.
        assert!(on_new.recovery().is_none() && on_new.papers().is_empty());
        assert!(on_new.bind(&new, "dn", 13).unwrap());
        assert!(on_new.enroll(&new, second.key(), 14).unwrap());
        assert_eq!(on_new.recovery().map(|r| r.key), Some(second.key()));
        assert_eq!(
            on_new.recover(&typed, id(6).key(), "Old sheet", 15),
            Err(CircleError::NotAMember)
        );
        same_every_order(&on_new);
    }

    // (e) W4 as the design file states it: "the paper key's enrolment must not rest on a computer's add that a thief
    // saw, or the same backdated removal voids it."
    #[test]
    fn p935_e_w4_an_enrolment_resting_on_an_add_a_thief_saw_goes_with_the_backdated_removal() {
        let (home, t, new) = (id(1), id(9), id(5));
        let (p, _) = paper(7);
        // Home enrols after T joined, so T can sign on what it saw without the enrolment.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let saw = c.heads();
        assert!(c.enroll(&home, p.key(), 3).unwrap());
        let on_enrolment = vec![c.papers[0].entry.clone()];
        assert!(c.remove(&home, &t.key(), vec![], 4).unwrap());
        let late = [
            forge(&t, saw, rm(&home), 5),
            forge(p.identity(), on_enrolment, add_op(&new, "New"), 6),
            signed(&c, p.identity(), add_op(&new, "New"), 7),
        ];
        let end = every_arrival(&c, &late, &|d| assert!(!d.is_member(&t.key())));
        assert!(
            keys(&end).is_empty() && end.recovery().is_none(),
            "the backdated removal of its enroller voids the enrolment and what the paper key added"
        );
        assert_eq!(
            end.clone().recover(&p, new.key(), "New", 8),
            Err(CircleError::NotAMember)
        );
        same_every_order(&end);

        // Control: enrolled before T joined. T's add stands on the enrolment, so every removal T signs that counts
        // has seen it and rule C does not void it. 935 round 2, rule 2a (before it the paper key was the way back
        // here): that removal of Home saw the enrolment Home signed and retires it, as an honest removal retires a
        // thief's. The circle ends empty and without a paper key (downtime, pairing anew), never the thief's.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p.key(), 2).unwrap());
        assert!(c.add(&home, t.key(), "T", 3).unwrap());
        let saw = c.heads();
        assert!(c.remove(&home, &t.key(), vec![], 4).unwrap());
        // Without its own add among its ancestors T's removal does not count at all.
        c.merge(&[forge(&t, vec![c.id().to_string()], rm(&home), 5)])
            .unwrap();
        assert!(c.is_member(&home.key()));
        c.merge(&[forge(&t, saw, rm(&home), 5)]).unwrap();
        assert!(
            keys(&c).is_empty(),
            "the accepted cost: the thief empties the circle"
        );
        assert!(c.recovery().is_none() && c.papers().is_empty());
        assert_eq!(
            c.recover(&p, new.key(), "New", 6),
            Err(CircleError::NotAMember)
        );
        assert!(keys(&c).is_empty() && !c.is_member(&t.key()));
        same_every_order(&c);
    }

    // Not settled by the design file ("935 port"): two computers that each enrol a paper key without seeing the
    // other. Both stand, as two adds would, until a replacement that saw both.
    #[test]
    fn p935_two_enrolments_that_did_not_see_each_other_both_stand_until_the_next_replacement() {
        let (home, laptop) = (id(1), id(2));
        let ((p1, _), (p2, _), (p3, _)) = (paper(7), paper(8), paper(6));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, laptop.key(), "Laptop", 2).unwrap());
        let mut on_laptop = c.clone();
        assert!(c.enroll(&home, p1.key(), 3).unwrap());
        assert!(on_laptop.enroll(&laptop, p2.key(), 3).unwrap());
        c.merge(on_laptop.entries()).unwrap();
        assert!(c.is_paper(&p1.key()) && c.is_paper(&p2.key()));
        assert!(c.recover(&p1, id(3).key(), "Phone", 4).unwrap());
        assert!(c.recover(&p2, id(4).key(), "Tablet", 5).unwrap());
        assert!(c.enroll(&laptop, p3.key(), 6).unwrap());
        assert_eq!(
            c.papers.iter().map(|p| p.key).collect::<Vec<_>>(),
            vec![p3.key()]
        );
        assert_eq!(keys(&c).len(), 4);
        same_every_order(&c);
    }

    // ---- rev935: takeover probes. Paste inside `mod tests` of
    // crates/seq-peer/src/circle.rs. Fixed throwaway seeds only (`id(n)`, `paper(n)`), no real key.
    // A test named `rev935_takeover_*` asserts the property the owner requires; it FAILS while the hole is open.

    // G (HIGH, in the fold). The clash rule (an `Add{k}` does not count on top of a COUNTED enrolment of k) makes an
    // add that sleeps: it is void while the enrolment under it counts, and it counts once that enrolment is voided.
    // A removed computer voids it with a backdated removal, long after the honest side removed every computer it
    // could see and replaced the paper key. Y was never a member before, so nobody could remove it.
    #[test]
    fn rev935_takeover_g_a_sleeping_add_wakes_when_the_enrolment_under_it_is_voided() {
        let (home, t, x, y) = (id(1), id(2), id(3), id(4));
        let ((ph, _), (ph2, _)) = (paper(50), paper(51));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, ph.key(), 1).unwrap());
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        // T, a member not yet found out: adds a second computer X; X enrols Y as a paper key; T adds Y on top of it.
        let a_x = forge(&t, vec![a_t.clone()], add_op(&x, "X"), 3);
        let e_y = forge(&x, vec![hash(&a_x)], CircleOp::Recovery { key: y.key() }, 4);
        let a_y = forge(&t, vec![hash(&e_y)], add_op(&y, "Y"), 5);
        c.merge(&[a_x.clone(), e_y.clone(), a_y.clone()]).unwrap();
        assert!(
            c.is_member(&x.key()) && !c.is_member(&y.key()),
            "premise: X is a member, Y's add sleeps"
        );
        // The honest side: removes T and X, cannot remove Y (it is no member), replaces the paper key.
        assert!(c.remove(&home, &t.key(), vec![], 6).unwrap());
        assert!(c.remove(&home, &x.key(), vec![], 7).unwrap());
        assert_eq!(c.remove(&home, &y.key(), vec![], 8), Ok(false));
        assert!(c.enroll(&home, ph2.key(), 9).unwrap());
        assert_eq!(keys(&c), vec![home.key()], "premise: Home is alone");
        assert_eq!(
            c.papers.iter().map(|p| p.key).collect::<Vec<_>>(),
            vec![ph2.key()],
            "premise: the one paper key is the new honest one"
        );
        // The removed T backdates a removal of X that saw X's add and not X's enrolment of Y.
        let wake = forge(&t, vec![hash(&a_x)], rm(&x), 10);
        c.merge(&[wake]).unwrap();
        same_every_order(&c);
        assert!(
            !c.is_member(&y.key()),
            "TAKEOVER (G): a removed computer's backdated removal put its key Y among the members: {:?}",
            keys(&c).len()
        );
    }

    // A (MEDIUM, the API). Two enrolments that did not see each other both stand and `recovery()` shows only the later
    // in the fold's order. A computer that is still a member hangs its own paper key low (on its add alone), under an
    // honest enrolment that is deeper. After its removal `recovery()` still shows the honest key, enrolled by Home,
    // so the rule "ask for a new paper key when was_removed(&paper.by)" never fires, and its paper key adds.
    #[test]
    fn rev935_takeover_a_a_removed_computers_paper_key_hides_under_the_honest_one() {
        let (home, t, x) = (id(1), id(2), id(3));
        let ((ph0, _), (ph1, _), (pt, _)) = (paper(50), paper(51), paper(52));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, ph0.key(), 1).unwrap());
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        // Later the person prints a new sheet (a replacement): deeper than T's add.
        assert!(c.bind(&home, "dh", 3).unwrap());
        assert!(c.enroll(&home, ph1.key(), 4).unwrap());
        let e_t = forge(&t, vec![a_t.clone()], enrol_op(&pt), 5);
        c.merge(std::slice::from_ref(&e_t)).unwrap();
        assert!(c.is_paper(&pt.key()), "premise: both enrolments stand");
        assert!(c.remove(&home, &t.key(), vec![], 6).unwrap());
        let r = c.recovery().unwrap().clone();
        assert!(
            r.key == ph1.key() && r.by == home.key() && !c.was_removed(&r.by),
            "premise: the public surface shows the honest key only, nothing to ask"
        );
        // The removed computer's paper key adds X, on its enrolment alone.
        let add = forge(pt.identity(), vec![hash(&e_t)], add_op(&x, "X"), 7);
        c.merge(&[add]).unwrap();
        same_every_order(&c);
        assert!(
            !c.is_member(&x.key()),
            "TAKEOVER (A): after T's removal its paper key added a computer; recovery() never showed that key"
        );
    }

    // C (MEDIUM, the same hole with the stolen OLD sheet). T, still a member, enrols the OLD paper key again beside the
    // honest replacement. "A replaced paper key never adds" is then false for the person: the old sheet adds.
    #[test]
    fn rev935_takeover_c_the_old_sheet_enrolled_again_beside_its_replacement_adds_after_the_removal(
    ) {
        let (home, t, x) = (id(1), id(2), id(3));
        let ((pold, _), (pnew, _)) = (paper(50), paper(51));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, pold.key(), 1).unwrap());
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.bind(&home, "dh", 3).unwrap());
        assert!(c.enroll(&home, pnew.key(), 4).unwrap());
        assert!(
            !c.is_paper(&pold.key()),
            "premise: the old sheet is replaced"
        );
        let again = forge(&t, vec![a_t.clone()], enrol_op(&pold), 5);
        c.merge(std::slice::from_ref(&again)).unwrap();
        assert!(c.remove(&home, &t.key(), vec![], 6).unwrap());
        let r = c.recovery().unwrap().clone();
        assert!(
            r.key == pnew.key() && !c.was_removed(&r.by),
            "premise: recovery() shows the new honest key"
        );
        let add = forge(pold.identity(), vec![hash(&again)], add_op(&x, "X"), 7);
        c.merge(&[add]).unwrap();
        same_every_order(&c);
        assert!(
            !c.is_member(&x.key()),
            "TAKEOVER (C): the replaced OLD sheet added a computer after T's removal"
        );
    }

    // B (MEDIUM, the API). `enroll` names its signer's add and then at most 15 enrolments; heads come last and get no
    // room. With more than 15 enrolments standing, the honest replacement leaves the rest, says `Ok(true)`, and
    // `recovery()` shows the new honest key.
    #[test]
    fn rev935_takeover_b_an_honest_replacement_leaves_enrolments_past_the_fifteenth() {
        let (home, t, x) = (id(1), id(2), id(3));
        let ((ph, _), (ph2, _), (pt, _)) = (paper(50), paper(51), paper(52));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, ph.key(), 1).unwrap());
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        // T, still a member: 20 enrolments of its paper key, none seeing another, tied under two entries of its own.
        let es: Vec<Signed> = (0..20)
            .map(|i| forge(&t, vec![a_t.clone()], enrol_op(&pt), 100 + i))
            .collect();
        let tie1 = forge(
            &t,
            es[..16].iter().map(hash).collect(),
            CircleOp::Device {
                device: "dt".into(),
            },
            130,
        );
        let mut ps: Vec<String> = es[16..].iter().map(hash).collect();
        ps.push(hash(&tie1));
        let tie2 = forge(
            &t,
            ps,
            CircleOp::Device {
                device: "dt2".into(),
            },
            131,
        );
        c.merge(&es).unwrap();
        c.merge(&[tie1, tie2]).unwrap();
        assert!(c.remove(&home, &t.key(), vec![], 200).unwrap());
        // 935 round 2, rule 2a (as written by the review: recovery() showed T's key, by a removed computer): the
        // removal saw T's 20 enrolments and retires them all; they had replaced Home's first sheet, so none stands.
        assert!(
            c.recovery().is_none() && c.was_removed(&t.key()),
            "premise: the removal retired every enrolment T signed"
        );
        assert_eq!(c.enroll(&home, ph2.key(), 201), Ok(true));
        let r = c.recovery().unwrap().clone();
        assert!(
            r.key == ph2.key() && r.by == home.key(),
            "premise: recovery() shows the new honest key"
        );
        let left: Vec<String> = c
            .papers
            .iter()
            .filter(|p| p.key == pt.key())
            .map(|p| p.entry.clone())
            .collect();
        if let Some(e) = left.first() {
            let add = forge(pt.identity(), vec![e.clone()], add_op(&x, "X"), 300);
            c.merge(&[add]).unwrap();
        }
        same_every_order(&c);
        assert!(
            !c.is_member(&x.key()),
            "TAKEOVER (B): after removal AND replacement the removed computer's paper key added a computer; {} of its enrolments were left",
            left.len()
        );
    }

    // E. What choice A costs, observed (no takeover asserted beyond the last line of each part; read the REV935 lines).
    #[test]
    fn rev935_cost_e_what_choice_a_costs() {
        let (home, t, n, n2, y) = (id(1), id(2), id(5), id(6), id(4));
        let ((p, _), (pold, _), (pnew, _), (pt, _)) = (paper(70), paper(71), paper(72), paper(73));
        // 1. Honest recovery: enrolled at founding, every honest computer lost, T still a member.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p.key(), 1).unwrap());
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.recover(&p, n.key(), "New", 3).unwrap());
        let a_n = c.adds[&n.key()][0].clone();
        assert!(c.remove(&n, &t.key(), vec![], 4).unwrap());
        assert!(c.remove(&n, &home.key(), vec![], 5).unwrap());
        assert_eq!(
            keys(&c),
            vec![n.key()],
            "honest recovery: the new computer is alone"
        );
        same_every_order(&c);
        // T backdates a removal of New that saw New's add (it counts in its own history): both go.
        let r1 = forge(&t, vec![a_n.clone()], rm(&n), 6);
        c.merge(&[r1]).unwrap();
        eprintln!(
            "REV935 E1 after T's backdated Remove(New): members={} paper_stands={}",
            keys(&c).len(),
            c.recovery().is_some()
        );
        assert!(!c.is_member(&t.key()));
        // The paper key adds a second computer, now on top of T's removal.
        let again = c.recover(&p, n2.key(), "New2", 7);
        eprintln!(
            "REV935 E2 second recover: {:?} members={}",
            again,
            keys(&c).len()
        );
        if let Some(a) = c.adds.get(&n2.key()).and_then(|v| v.first()).cloned() {
            let r2 = forge(&t, vec![a], rm(&n2), 8);
            c.merge(&[r2]).unwrap();
        }
        eprintln!(
            "REV935 E3 after T's Remove(New2): New2 member={}",
            c.is_member(&n2.key())
        );
        // Choice A: T's backdated Recovery (void as an enrolment) still retires the paper key and voids the add.
        let rt = forge(&t, vec![a_t.clone()], enrol_op(&pt), 9);
        c.merge(&[rt]).unwrap();
        eprintln!(
            "REV935 E4 after T's backdated Recovery: New2 member={} members={} honest_paper_stands={} thief_paper={}",
            c.is_member(&n2.key()),
            keys(&c).len(),
            c.is_paper(&p.key()),
            c.is_paper(&pt.key())
        );
        assert!(!c.is_member(&t.key()) && !c.is_paper(&pt.key()));
        same_every_order(&c);

        // 2. The OLD sheet alone (with the entry hashes): it takes out a computer added after T's removal, and Home.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, pold.key(), 1).unwrap());
        let e_old = c.papers[0].entry.clone();
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        assert!(c.remove(&home, &t.key(), vec![], 3).unwrap());
        assert!(c.add(&home, n.key(), "Later", 4).unwrap());
        let a_later = c.adds[&n.key()][0].clone();
        assert!(c.enroll(&home, pnew.key(), 5).unwrap());
        let a_y = forge(pold.identity(), vec![e_old.clone()], add_op(&y, "Y"), 6);
        let r_y = forge(&y, vec![hash(&a_y), a_later.clone()], rm(&n), 7);
        let r_h = forge(&y, vec![hash(&a_y)], rm(&home), 8);
        c.merge(&[a_y, r_y, r_h]).unwrap();
        eprintln!(
            "REV935 E5 old sheet, no computer: Y member={} Later member={} Home member={} new_paper_stands={}",
            c.is_member(&y.key()),
            c.is_member(&n.key()),
            c.is_member(&home.key()),
            c.is_paper(&pnew.key())
        );
        same_every_order(&c);
        assert!(
            !c.is_member(&y.key()),
            "TAKEOVER (E5): the old sheet's key is a member"
        );
    }

    fn rev935_shuffle(v: &mut [Signed], seed: &mut u64) {
        for i in (1..v.len()).rev() {
            v.swap(i, rv3_next(seed, i + 1));
        }
    }

    // D. Random search: honest Home, a thief computer T (and X, Y that it may add), the thief's own paper key, the
    // stolen OLD sheet, the honest NEW sheet. Before it is found out the thief signs up to 8 entries on any parents.
    // Then Home removes every other computer and replaces the paper key. Then the thief signs up to 8 more, and each
    // of its paper keys adds Y on every enrolment of that key. Never: a thief key among the members, or a paper key
    // that is not the new honest one. Every set is folded at once and in 4 shuffled one-by-one arrivals.
    #[test]
    fn rev935_takeover_d_random_thief_with_a_computer_and_the_old_sheet() {
        let (home, t, x, y) = (id(1), id(2), id(3), id(4));
        let ((pold, _), (pt, _), (pnew, _)) = (paper(60), paper(61), paper(62));
        let bad = [t.key(), x.key(), y.key()];
        let mut seed = 935u64;
        let (mut judged, mut struck, mut planted, mut control) = (0usize, 0usize, 0usize, 0usize);
        let (mut emptied, mut orders, mut breaks, mut unreplaced) =
            (0usize, 0usize, 0usize, 0usize);
        let mut first = String::new();
        let entry = |all: &[Signed], seed: &mut u64, at: i64| -> (Signed, String) {
            let who = rv3_next(seed, 4);
            let by: &Identity = [&t, &x, pold.identity(), pt.identity()][who];
            let ps: Vec<usize> = (0..1 + rv3_next(seed, 3))
                .map(|_| rv3_next(seed, all.len()))
                .collect();
            let roll = rv3_next(seed, 12);
            let (op, what) = match roll {
                0 => (add_op(&x, "X"), "Add X"),
                1 | 2 => (add_op(&y, "Y"), "Add Y"),
                3 => (add_op(&t, "T"), "Add T"),
                4 | 5 => (rm(&home), "Remove Home"),
                6 => (rm(&x), "Remove X"),
                7 => (rm(&t), "Remove T"),
                8 => (enrol_op(&pt), "Enrol PT"),
                9 => (enrol_op(&pold), "Enrol POLD"),
                10 => (CircleOp::Recovery { key: y.key() }, "Enrol Y"),
                _ => (
                    CircleOp::Device {
                        device: "dz".into(),
                    },
                    "Device dz",
                ),
            };
            let line = format!(
                "#{} {}: {} on {:?}",
                all.len(),
                ["T", "X", "POLD", "PT"][who],
                what,
                ps
            );
            let parents = ps.iter().map(|&p| hash(&all[p])).collect();
            (forge(by, parents, op, at), line)
        };
        for round in 0..3000 {
            let mut log: Vec<String> = vec![];
            let mut c = Circle::found(&home, "Home", 1);
            assert!(c.enroll(&home, pold.key(), 1).unwrap());
            assert!(c.add(&home, t.key(), "T", 2).unwrap());
            let mut all = c.entries().to_vec();
            for i in 0..rv3_next(&mut seed, 9) {
                let (s, line) = entry(&all, &mut seed, 10 + i as i64);
                all.push(s);
                log.push(line);
            }
            let mut c = Circle::from_entries(&all).unwrap();
            planted +=
                usize::from(keys(&c).len() > 2 || c.papers.iter().any(|p| p.key != pold.key()));
            // The honest side: Home removes every other computer, then replaces the paper key.
            for pass in 0..4 {
                let others: Vec<KeyId> =
                    keys(&c).into_iter().filter(|k| *k != home.key()).collect();
                for k in others {
                    let _ = c.remove(&home, &k, vec![], 50 + pass);
                }
            }
            let c0 = c.clone();
            if keys(&c) != vec![home.key()] || c.enroll(&home, pnew.key(), 60) != Ok(true) {
                struck += 1;
                continue;
            }
            log.push(format!(
                "-- {} entries after removal and replacement",
                c.entries().len()
            ));
            if c.papers.iter().any(|p| p.key != pnew.key()) {
                unreplaced += 1;
                if first.is_empty() {
                    first = format!(
                        "round {round}: the replacement left a paper key\n{}",
                        log.join("\n")
                    );
                }
                continue;
            }
            let mut more = c.entries().to_vec();
            for i in 0..1 + rv3_next(&mut seed, 8) {
                let (s, line) = entry(&more, &mut seed, 100 + i as i64);
                more.push(s);
                log.push(line);
            }
            // Directed: each thief paper key adds Y on every enrolment of that key (sorted, so the run repeats).
            let mut enrolments: Vec<(String, bool)> = c
                .parsed
                .iter()
                .filter_map(|(h, (_, e))| match &e.op {
                    CircleOp::Recovery { key } if *key == pold.key() => Some((h.clone(), true)),
                    CircleOp::Recovery { key } if *key == pt.key() => Some((h.clone(), false)),
                    _ => None,
                })
                .collect();
            enrolments.sort();
            for (h, old) in &enrolments {
                let by = if *old { pold.identity() } else { pt.identity() };
                more.push(forge(by, vec![h.clone()], add_op(&y, "Y"), 200));
            }
            // Control: without the replacement, the old sheet's directed add does put Y in.
            if let Some(e) = c0.papers.iter().find(|p| p.key == pold.key()) {
                let mut d = c0.clone();
                d.merge(&[forge(
                    pold.identity(),
                    vec![e.entry.clone()],
                    add_op(&y, "Y"),
                    200,
                )])
                .unwrap();
                control += usize::from(d.is_member(&y.key()));
            }
            let end = Circle::from_entries(&more).unwrap();
            let state = |c: &Circle| (keys(c), c.papers.clone(), c.removed.clone());
            for _ in 0..4 {
                let mut v = more[1..].to_vec();
                rev935_shuffle(&mut v, &mut seed);
                let mut d = Circle::from_entries(&more[..1]).unwrap();
                for s in &v {
                    d.merge(std::slice::from_ref(s)).unwrap();
                }
                assert!(
                    state(&d) == state(&end),
                    "round {round}: an arrival order folded differently\n{}",
                    log.join("\n")
                );
                orders += 1;
            }
            judged += 1;
            emptied += usize::from(keys(&end).is_empty());
            let inside = bad.iter().any(|k| end.is_member(k))
                || end.papers.iter().any(|p| p.key != pnew.key());
            if inside {
                breaks += 1;
                if first.is_empty() {
                    first = format!(
                        "round {round}: thief members {:?}, paper keys not the new one {}\n{}",
                        ["T", "X", "Y"]
                            .iter()
                            .zip(&bad)
                            .filter(|(_, k)| end.is_member(k))
                            .map(|(n, _)| *n)
                            .collect::<Vec<_>>(),
                        end.papers.iter().filter(|p| p.key != pnew.key()).count(),
                        log.join("\n")
                    );
                }
            }
        }
        eprintln!(
            "REV935 D judged={judged} struck={struck} planted={planted} control={control} emptied={emptied} orders={orders} unreplaced={unreplaced} breaks={breaks}"
        );
        if !first.is_empty() {
            eprintln!("REV935 D first: {first}");
        }
        assert!(
            judged > 300 && control > 100 && planted > 50,
            "the search has no teeth: judged {judged} control {control} planted {planted}"
        );
        assert_eq!(breaks + unreplaced, 0, "TAKEOVER (D): {first}");
    }

    // ---- 935 round 2 (design 945-circle-rule.md, "security review at 20ffcf92a is BLOCK"): rules 2a and 2c ----

    // 2a. A counted removal of a computer retires the enrolments that computer signed and the removal saw. In every
    // arrival order: once T is removed its sheets add nothing, and the honest sheet stays and adds.
    #[test]
    fn r2_a_removal_retires_the_enrolments_its_target_signed_that_it_saw() {
        let (home, t, x, x2) = (id(1), id(2), id(3), id(4));
        let ((ph, _), (pt, _), (pt2, _)) = (paper(80), paper(81), paper(82));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.enroll(&home, ph.key(), 3).unwrap());
        let base = c.clone();
        // T, a member, enrols its own sheet beside the honest one; Home removes T having seen that enrolment.
        let e_t = forge(&t, vec![a_t.clone()], enrol_op(&pt), 4);
        c.merge(std::slice::from_ref(&e_t)).unwrap();
        assert!(
            c.is_paper(&pt.key()) && c.is_paper(&ph.key()),
            "premise: both sheets stand while T is a member"
        );
        assert!(c.remove(&home, &t.key(), vec![], 5).unwrap());
        let removal = c.entries().last().unwrap().clone();
        let sheets = |c: &Circle| c.papers().iter().map(|p| p.key).collect::<Vec<_>>();
        assert_eq!(sheets(&c), vec![ph.key()]);
        // Late: T's sheet adds on its enrolment and at the heads. A second sheet T enrols beside its removal (rule C
        // voids that one) adds too.
        let e_t2 = forge(&t, vec![a_t.clone()], enrol_op(&pt2), 6);
        let late = [
            e_t.clone(),
            removal,
            forge(pt.identity(), vec![hash(&e_t)], add_op(&x, "X"), 7),
            signed(&c, pt.identity(), add_op(&x, "X"), 8),
            forge(pt2.identity(), vec![hash(&e_t2)], add_op(&x2, "X2"), 9),
            e_t2,
        ];
        let end = every_arrival(&base, &late, &|d| {
            // Before the removal arrives T is a member and its sheet adds, as any member's does.
            if d.was_removed(&t.key()) {
                assert!(
                    !d.is_member(&x.key()) && !d.is_member(&x2.key()),
                    "a removed computer's paper key added a computer"
                );
                assert!(
                    !d.is_paper(&pt.key()) && !d.is_paper(&pt2.key()),
                    "a removed computer's paper key stands"
                );
            }
        });
        assert_eq!(keys(&end), vec![home.key()]);
        assert_eq!(sheets(&end), vec![ph.key()]);
        same_every_order(&end);
        // Positive control: the honest sheet, which T did not sign, still adds.
        let mut end = end;
        assert!(end.recover(&ph, id(5).key(), "New", 10).unwrap());
    }

    // 2a, control: an enrolment T signed that the removal did NOT see. Beside the removal, on an add the removal saw,
    // rule C voids it (the test above, `pt2`). On an add of T the removal did not see either, T is still a member and
    // its sheet stands; it is retired by a replacement that names it, or by a second removal that sees it.
    #[test]
    fn r2_an_enrolment_a_removal_did_not_see_goes_with_a_replacement_or_a_second_removal() {
        let (home, t, x) = (id(1), id(2), id(3));
        let ((ph2, _), (pt, _)) = (paper(83), paper(84));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        // A second add of T and T's enrolment on it, neither seen by the first removal.
        let a_t2 = forge(&home, vec![c.id().to_string()], add_op(&t, "T"), 3);
        let e_t = forge(&t, vec![hash(&a_t2)], enrol_op(&pt), 4);
        assert!(c.remove(&home, &t.key(), vec![], 5).unwrap());
        c.merge(&[a_t2, e_t.clone()]).unwrap();
        assert!(
            c.is_member(&t.key()) && c.is_paper(&pt.key()),
            "the first removal saw neither: T and its sheet stand"
        );
        // A replacement that names the enrolment retires it, with T still a member.
        let mut d = c.clone();
        assert_eq!(d.enroll(&home, ph2.key(), 6), Ok(true));
        assert!(d.is_member(&t.key()) && !d.is_paper(&pt.key()));
        same_every_order(&d);
        // A second removal that sees it retires it, and what the sheet signs afterwards counts for nothing.
        assert!(c.remove(&home, &t.key(), vec![], 6).unwrap());
        assert!(c.papers().is_empty() && c.recovery().is_none());
        let on_enrolment = forge(pt.identity(), vec![hash(&e_t)], add_op(&x, "X"), 7);
        let on_heads = signed(&c, pt.identity(), add_op(&x, "X"), 8);
        c.merge(&[on_enrolment, on_heads]).unwrap();
        assert!(!c.is_member(&x.key()) && !c.is_paper(&pt.key()));
        assert_eq!(keys(&c), vec![home.key()]);
        same_every_order(&c);
    }

    // 2c. More enrolments stand than one entry names: `enroll` says so (as `remove` says `StillMember`), retires those
    // another computer signed before the caller's own, and the same call again ends with the new sheet alone.
    #[test]
    fn r2_enroll_reports_a_paper_key_left_standing_and_retires_other_signers_first() {
        let (home, t) = (id(1), id(2));
        let ((ph, _), (ph2, _), (pt, _)) = (paper(85), paper(86), paper(87));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.enroll(&home, ph.key(), 3).unwrap());
        // T, still a member: 15 enrolments of its sheet, deeper than Home's, none seeing another or Home's.
        let tie = forge(
            &t,
            vec![a_t],
            CircleOp::Device {
                device: "dt".into(),
            },
            4,
        );
        let es: Vec<Signed> = (0..15)
            .map(|i| forge(&t, vec![hash(&tie)], enrol_op(&pt), 10 + i))
            .collect();
        c.merge(&[tie]).unwrap();
        c.merge(&es).unwrap();
        assert_eq!(c.papers().len(), 16);
        assert_eq!(
            c.papers()[0].by,
            home.key(),
            "premise: in the fold's order Home's own enrolment comes first"
        );
        assert_eq!(c.enroll(&home, ph2.key(), 30), Err(CircleError::OtherPaper));
        assert!(
            c.papers().iter().all(|p| p.by == home.key()),
            "the other computer's enrolments are retired before the caller's own"
        );
        assert!(c.is_paper(&ph.key()) && c.is_paper(&ph2.key()));
        assert_eq!(c.enroll(&home, ph2.key(), 31), Ok(true));
        assert!(c.papers().iter().all(|p| p.key == ph2.key()));
        assert_eq!(c.recovery().map(|r| r.key), Some(ph2.key()));
        assert_eq!(c.enroll(&home, ph2.key(), 32), Ok(false));
        same_every_order(&c);
    }

    // ---- rev935b: takeover probes, round 2. Paste inside `mod tests` of
    // crates/seq-peer/src/circle.rs (before its last brace). Fixed made-up seeds only (`id(n)`, `paper(n)`).
    // Run: cargo test -p seq-peer --lib -- circle::tests::rev935b_ --nocapture   (read the REV935B lines)

    fn rev935b_next(seed: &mut u64, m: usize) -> usize {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as usize) % m.max(1)
    }

    fn rev935b_state(c: &Circle) -> String {
        format!(
            "members={:?} papers={:?}",
            c.members().map(|m| m.name.clone()).collect::<Vec<_>>(),
            c.papers()
                .iter()
                .map(|p| format!("{:02x}{:02x}", p.key.0[0], p.key.0[1]))
                .collect::<Vec<_>>()
        )
    }

    /// F1. The thief holds T (a member, not yet found out) and a copy of the person's sheet P, enrolled after T
    /// joined. T adds P's KEY as a computer ("Printer") beside the enrolment, and mints heads below the enrolment's
    /// hash. `papers()` leaves out an enrolled key that is a member, so `enroll` neither names that enrolment nor
    /// counts it for `alone`. Order 0: remove T, remove the printer, enrol the new sheet. Order 1: remove T, enrol the
    /// new sheet, remove the printer. Returns what `enroll` said, whether the old sheet stands at the end, and
    /// whether the old sheet then added a computer.
    fn rev935b_f1(order: u8) -> (Result<bool, CircleError>, bool, bool) {
        let (home, t, y) = (id(1), id(2), id(9));
        let ((p, _), (p2, _)) = (paper(90), paper(91));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.enroll(&home, p.key(), 3).unwrap());
        let e = c.papers()[0].entry.clone();
        let a_p = forge(
            &t,
            vec![a_t.clone()],
            CircleOp::Add {
                key: p.key(),
                name: "Printer".into(),
                via: Via::Pair,
                headless: false,
            },
            4,
        );
        c.merge(std::slice::from_ref(&a_p)).unwrap();
        eprintln!(
            "REV935B f1/{order} T added the sheet's key as a computer: {}",
            rev935b_state(&c)
        );
        // Heads the sheet's key signs as a computer, each below the enrolment's hash.
        let mut junk = vec![];
        let mut at = 1000i64;
        while junk.len() < 40 {
            assert!(at < 400_000, "could not grind 40 heads below the enrolment");
            let s = forge(
                p.identity(),
                vec![hash(&a_p)],
                CircleOp::Device { device: "j".into() },
                at,
            );
            at += 1;
            if hash(&s) < e {
                junk.push(s);
            }
        }
        c.merge(&junk).unwrap();
        let r_t = c.remove(&home, &t.key(), vec![], 2000);
        let r_e;
        let r_p;
        if order == 0 {
            r_p = c.remove(&home, &p.key(), vec![], 2001);
            r_e = c.enroll(&home, p2.key(), 2002);
        } else {
            r_e = c.enroll(&home, p2.key(), 2001);
            eprintln!(
                "REV935B f1/{order} right after enroll said {r_e:?}: {}",
                rev935b_state(&c)
            );
            r_p = c.remove(&home, &p.key(), vec![], 2002);
        }
        eprintln!(
            "REV935B f1/{order} remove T {r_t:?}, remove printer {r_p:?}, enroll {r_e:?}: {}",
            rev935b_state(&c)
        );
        let stands = c.is_paper(&p.key());
        c.merge(&[forge(p.identity(), vec![e.clone()], add_op(&y, "Y"), 3000)])
            .unwrap();
        eprintln!(
            "REV935B f1/{order} after the old sheet signs an add on its enrolment: {} ({} entries)",
            rev935b_state(&c),
            c.entries().len()
        );
        same_every_order(&c);
        (r_e, stands, c.is_member(&y.key()))
    }

    #[test]
    fn rev935b_f1_control_removals_first_then_enrol_retires_the_sheet_made_a_computer() {
        let (r, stands, y) = rev935b_f1(0);
        assert!(
            r == Ok(true) && !stands && !y,
            "removals first: enroll {r:?}, old sheet stands {stands}, added a computer {y}"
        );
    }

    #[test]
    fn rev935b_f1_enroll_says_ok_true_while_a_sheet_made_a_computer_stands_hidden() {
        let (r, stands, y) = rev935b_f1(1);
        assert!(
            !(r == Ok(true) && (stands || y)),
            "TAKEOVER (F1): enroll said Ok(true); after the printer was removed the replaced sheet stood ({stands}) and added a computer ({y})"
        );
    }

    /// The ancestors-only clash as a weapon: observed, nothing asserted but the fold's promise.
    #[test]
    fn rev935b_clash_costs_observed() {
        let (home, w, k, k2, n) = (id(1), id(20), id(21), id(22), id(23));
        let ((p, _), (p2, _)) = (paper(92), paper(93));
        // (i) A key that was never a member signs Recovery{k}; the honest add of k comes after it.
        let mut c = Circle::found(&home, "Home", 1);
        let root = c.id().to_string();
        let stored = c.merge(&[forge(
            &w,
            vec![root.clone()],
            CircleOp::Recovery { key: k.key() },
            2,
        )]);
        let held = c.entries().len();
        let r = c.add(&home, k.key(), "K", 3);
        let r2 = c.add(&home, k.key(), "K", 4);
        eprintln!(
            "REV935B clash (i): merge of a stranger's Recovery{{k}} {stored:?} ({held} entries held); honest add of k {r:?}, again {r2:?}, member {}, entries {}",
            c.is_member(&k.key()),
            c.entries().len()
        );
        same_every_order(&c);
        // (ii) A member that is removed and added again.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, k2.key(), "K2", 2).unwrap());
        c.merge(&[forge(
            &w,
            vec![root.clone()],
            CircleOp::Recovery { key: k2.key() },
            3,
        )])
        .unwrap();
        let still = c.is_member(&k2.key());
        let rm2 = c.remove(&home, &k2.key(), vec![], 4);
        let r = c.add(&home, k2.key(), "K2", 5);
        eprintln!(
            "REV935B clash (ii): k2 a member after the stranger's Recovery{{k2}} {still}; removed {rm2:?}; added again {r:?}, member {}",
            c.is_member(&k2.key())
        );
        same_every_order(&c);
        // (iii) The honest recovery of a key named before, and of a fresh key.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p.key(), 2).unwrap());
        c.merge(&[forge(
            &w,
            vec![root.clone()],
            CircleOp::Recovery { key: n.key() },
            3,
        )])
        .unwrap();
        let r = c.recover(&p, n.key(), "New", 4);
        let r_fresh = c.recover(&p, id(24).key(), "New2", 5);
        eprintln!(
            "REV935B clash (iii): the sheet adds the key named before {r:?}; a fresh key {r_fresh:?}; {}",
            rev935b_state(&c)
        );
        same_every_order(&c);
        // (iv) The other way: a stranger's Add{sheet key}, then the same sheet enrolled again after a replacement.
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p.key(), 2).unwrap());
        c.merge(&[forge(
            &w,
            vec![root.clone()],
            CircleOp::Add {
                key: p.key(),
                name: "S".into(),
                via: Via::Pair,
                headless: false,
            },
            3,
        )])
        .unwrap();
        let stands = c.is_paper(&p.key());
        let r_new = c.enroll(&home, p2.key(), 4);
        let r_back = c.enroll(&home, p.key(), 5);
        eprintln!(
            "REV935B clash (iv): the sheet stands after the stranger's add {stands}; replaced {r_new:?}; the first sheet enrolled again {r_back:?}; {}",
            rev935b_state(&c)
        );
        same_every_order(&c);
    }

    /// Rule 2a for the person who holds only the sheet (enrolled at founding, before T joined): observed.
    #[test]
    fn rev935b_cost_2a_what_the_person_with_only_the_sheet_sees() {
        let (home, t, n, n2) = (id(1), id(2), id(5), id(6));
        let ((p, _), (p2, _)) = (paper(94), paper(95));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.enroll(&home, p.key(), 2).unwrap());
        assert!(c.add(&home, t.key(), "T", 3).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        let base = c.clone();
        // No thief entry: the sheet adds N, N removes T and Home, N enrols a new sheet.
        let r1 = c.recover(&p, n.key(), "N", 4);
        let r2 = c.remove(&n, &t.key(), vec![], 5);
        let s_mid = rev935b_state(&c);
        let r3 = c.remove(&n, &home.key(), vec![], 6);
        let s_after = rev935b_state(&c);
        let r4 = c.enroll(&n, p2.key(), 7);
        eprintln!(
            "REV935B 2a (no thief entry): recover {r1:?}; remove T {r2:?} [{s_mid}]; remove Home {r3:?} [{s_after}]; new sheet {r4:?} [{}]",
            rev935b_state(&c)
        );
        same_every_order(&c);
        // The thief's one entry: T removes Home on T's own add (it saw the founding enrolment).
        let back = forge(&t, vec![a_t.clone()], rm(&home), 8);
        // Thief AFTER the whole recovery and the new sheet.
        let mut after = c.clone();
        after.merge(std::slice::from_ref(&back)).unwrap();
        eprintln!(
            "REV935B 2a (thief after recovery and new sheet): {}; the new sheet then adds {:?}",
            rev935b_state(&after),
            after.clone().recover(&p2, n2.key(), "N2", 9)
        );
        same_every_order(&after);
        assert!(!after.is_member(&t.key()), "the thief is a member");
        // Thief FIRST (T not yet removed by anyone).
        let mut first = base.clone();
        first.merge(std::slice::from_ref(&back)).unwrap();
        eprintln!(
            "REV935B 2a (thief first, T never removed): {}; the sheet then adds {:?}",
            rev935b_state(&first),
            first.clone().recover(&p, n.key(), "N", 9)
        );
        // The same thief under decided case 1 alone: one backdated Recovery instead of the removal.
        let mut first_b = base.clone();
        first_b
            .merge(&[forge(
                &t,
                vec![a_t.clone()],
                CircleOp::Recovery { key: id(30).key() },
                8,
            )])
            .unwrap();
        eprintln!(
            "REV935B case 1 (thief first, one Recovery of a junk key): {}; the sheet then adds {:?}",
            rev935b_state(&first_b),
            first_b.clone().recover(&p, n.key(), "N", 9)
        );
    }

    /// B, nearest variant: 40 enrolments by a computer that is still a member and adds more between the calls.
    #[test]
    fn rev935b_b_forty_enrolments_by_a_member_that_races_enroll() {
        let (home, t, x) = (id(1), id(2), id(3));
        let ((ph, _), (ph2, _), (pt, _)) = (paper(96), paper(97), paper(98));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.enroll(&home, ph.key(), 3).unwrap());
        let mut all_t: Vec<Signed> = (0..40)
            .map(|i| forge(&t, vec![a_t.clone()], enrol_op(&pt), 100 + i))
            .collect();
        c.merge(&all_t).unwrap();
        let (mut calls, mut last, mut max_parents, mut max_body) = (0, Ok(false), 0usize, 0usize);
        for round in 0..12 {
            last = c.enroll(&home, ph2.key(), 200 + round);
            calls += 1;
            let s = c.entries().last().unwrap();
            let (_, _, e) = open(s).unwrap();
            max_parents = max_parents.max(e.parents.len());
            max_body = max_body.max(s.body.len());
            if last == Ok(true) {
                break;
            }
            if round < 2 {
                let more: Vec<Signed> = (0..3)
                    .map(|i| forge(&t, vec![a_t.clone()], enrol_op(&pt), 300 + 10 * round + i))
                    .collect();
                c.merge(&more).unwrap();
                all_t.extend(more);
            }
        }
        eprintln!(
            "REV935B b: {} enrolments by T; enroll called {calls} times, last {last:?}; most parents {max_parents}, longest body {max_body}; {}",
            all_t.len(),
            rev935b_state(&c)
        );
        assert_eq!(last, Ok(true));
        assert!(c.papers().iter().all(|p| p.key == ph2.key()));
        let adds: Vec<Signed> = all_t
            .iter()
            .map(|e| forge(pt.identity(), vec![hash(e)], add_op(&x, "X"), 500))
            .collect();
        c.merge(&adds).unwrap();
        assert!(
            !c.is_member(&x.key()) && !c.is_paper(&pt.key()),
            "an enrolment `enroll` left behind after Ok(true) added a computer"
        );
        assert!(max_parents <= MAX_PARENTS && max_body <= MAX_BODY);
        same_every_order(&c);
    }

    /// G, nearest variants: the add of a key on top of an enrolment that is void from the start, and an add and an
    /// enrolment of one key in sibling branches joined later. After the clean-up nothing wakes, in every arrival order.
    #[test]
    fn rev935b_g_variants_never_wake_an_add() {
        let (home, t, x, w, y, z, v) = (id(1), id(2), id(3), id(4), id(5), id(6), id(7));
        let (ph, _) = paper(99);
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        assert!(c.add(&t, x.key(), "X", 3).unwrap());
        let a_x = c.adds[&x.key()][0].clone();
        let a_t = c.adds[&t.key()][0].clone();
        let e_y = forge(
            &x,
            vec![a_x.clone()],
            CircleOp::Recovery { key: y.key() },
            4,
        );
        let add_y = forge(&t, vec![a_x.clone()], add_op(&y, "Y"), 5);
        let tie = forge(
            &t,
            vec![hash(&e_y), hash(&add_y)],
            CircleOp::Device {
                device: "tie".into(),
            },
            6,
        );
        let e_z = forge(
            &w,
            vec![a_t.clone()],
            CircleOp::Recovery { key: z.key() },
            7,
        );
        let add_z = forge(&t, vec![hash(&e_z), a_t.clone()], add_op(&z, "Z"), 8);
        c.merge(&[e_y.clone(), add_y.clone(), tie, e_z, add_z])
            .unwrap();
        eprintln!("REV935B g: before the clean-up {}", rev935b_state(&c));
        for _ in 0..6 {
            let others: Vec<KeyId> = keys(&c).into_iter().filter(|k| *k != home.key()).collect();
            for k in others {
                let _ = c.remove(&home, &k, vec![], 20);
            }
        }
        let mut r = c.enroll(&home, ph.key(), 30);
        if r == Err(CircleError::OtherPaper) {
            r = c.enroll(&home, ph.key(), 31);
        }
        eprintln!(
            "REV935B g: after the clean-up, enroll {r:?}: {}",
            rev935b_state(&c)
        );
        assert_eq!(keys(&c), vec![home.key()]);
        assert_eq!(r, Ok(true));
        let late = [
            forge(&t, vec![a_x.clone()], rm(&x), 40),
            forge(&y, vec![hash(&e_y)], add_op(&v, "V"), 41),
            forge(&y, vec![hash(&add_y)], add_op(&v, "V"), 42),
            forge(&t, vec![hash(&e_y)], add_op(&y, "Y"), 43),
            forge(&z, vec![a_t.clone()], add_op(&v, "V"), 44),
        ];
        let bad = [t.key(), x.key(), y.key(), z.key(), v.key(), w.key()];
        let end = every_arrival(&c, &late, &|d| {
            assert!(
                bad.iter().all(|k| !d.is_member(k) && !d.is_paper(k)),
                "an attacker key came back: {}",
                rev935b_state(d)
            );
        });
        same_every_order(&end);
    }

    /// Random search. One honest computer (Home), the thief's computer T, its helper X, a key that was never a member
    /// (W), keys the thief wants in (Y1, Y2), the stolen old sheet, the thief's own sheet, the honest sheet. After
    /// the honest clean-up (remove every other member, then `enroll` a new sheet until `Ok(true)`) and up to 6 more
    /// attacker entries on any parents, in 4 arrival orders one entry at a time and once whole and reversed: no
    /// attacker key is a member or a paper key. `enrol` false is the control with teeth: no new sheet, and an
    /// attacker key must be seen ending as a member.
    fn rev935b_search(rounds: usize, enrol: bool) -> (usize, usize, usize, usize, String) {
        let (home, t, x, w, y1, y2) = (id(1), id(2), id(3), id(4), id(5), id(6));
        let ((pold, _), (ph, _), (ph2, _), (pt, _)) =
            (paper(111), paper(112), paper(113), paper(114));
        let bad = [
            t.key(),
            x.key(),
            w.key(),
            y1.key(),
            y2.key(),
            pold.key(),
            pt.key(),
        ];
        let signers: [&Identity; 6] = [&t, &x, &w, pold.identity(), pt.identity(), &t];
        let early = [
            t.key(),
            x.key(),
            w.key(),
            y1.key(),
            y2.key(),
            pold.key(),
            pt.key(),
            ph.key(),
            home.key(),
        ];
        let later = [
            t.key(),
            x.key(),
            w.key(),
            y1.key(),
            y2.key(),
            pold.key(),
            pt.key(),
            ph.key(),
            home.key(),
            ph2.key(),
        ];
        let entry = |pool: &[Signed], targets: &[KeyId], seed: &mut u64, at: i64| -> Signed {
            let by = signers[rev935b_next(seed, signers.len())];
            let k = targets[rev935b_next(seed, targets.len())];
            let op = match rev935b_next(seed, 9) {
                0..=2 => CircleOp::Add {
                    key: k,
                    name: "A".into(),
                    via: Via::Pair,
                    headless: false,
                },
                3 | 4 => CircleOp::Recovery { key: k },
                5 => CircleOp::Remove {
                    key: home.key(),
                    seen: vec![],
                },
                6 => CircleOp::Remove {
                    key: k,
                    seen: vec![],
                },
                7 => CircleOp::Add {
                    key: bad[3 + rev935b_next(seed, 2)],
                    name: "Y".into(),
                    via: Via::Pair,
                    headless: false,
                },
                _ => CircleOp::Device {
                    device: format!("d{}", rev935b_next(seed, 3)),
                },
            };
            let n = 1 + rev935b_next(seed, 3);
            let mut parents: Vec<String> = (0..n)
                .map(|_| hash(&pool[rev935b_next(seed, pool.len())]))
                .collect();
            parents.sort();
            parents.dedup();
            forge(by, parents, op, at)
        };
        let bad_in = |c: &Circle| bad.iter().any(|k| c.is_member(k) || c.is_paper(k));
        let bad_member = |c: &Circle| bad.iter().any(|k| c.is_member(k));
        let (mut judged, mut orders, mut skipped, mut breaks) = (0usize, 0usize, 0usize, 0usize);
        let mut first = String::new();
        let mut seed = 0x935bu64;
        for round in 0..rounds {
            let mut c = Circle::found(&home, "Home", 1);
            let setup = rev935b_next(&mut seed, 4);
            if setup.is_multiple_of(2) {
                assert!(c.enroll(&home, pold.key(), 2).unwrap());
            }
            assert!(c.add(&home, t.key(), "T", 3).unwrap());
            if setup % 2 == 1 {
                assert!(c.enroll(&home, pold.key(), 4).unwrap());
            }
            if setup < 2 {
                assert!(c.enroll(&home, ph.key(), 5).unwrap());
            }
            if rev935b_next(&mut seed, 2) == 0 {
                assert!(c.add(&t, x.key(), "X", 6).unwrap());
            }
            let mut at = 20i64;
            let mut held: Vec<Signed> = vec![];
            for _ in 0..rev935b_next(&mut seed, 9) {
                let mut pool = c.entries().to_vec();
                pool.extend(held.iter().cloned());
                at += 1;
                let s = entry(&pool, &early, &mut seed, at);
                if rev935b_next(&mut seed, 3) == 0 {
                    held.push(s);
                } else {
                    c.merge(std::slice::from_ref(&s)).unwrap();
                }
            }
            // The honest clean-up, on what Home holds.
            if !c.is_member(&home.key()) {
                skipped += 1;
                continue;
            }
            for _ in 0..12 {
                let others: Vec<KeyId> =
                    keys(&c).into_iter().filter(|k| *k != home.key()).collect();
                if others.is_empty() {
                    break;
                }
                for k in others {
                    at += 1;
                    let _ = c.remove(&home, &k, vec![], at);
                }
            }
            if keys(&c) != vec![home.key()] {
                skipped += 1;
                continue;
            }
            let mut clean = !enrol;
            if enrol {
                for _ in 0..12 {
                    at += 1;
                    match c.enroll(&home, ph2.key(), at) {
                        Ok(true) => {
                            clean = true;
                            break;
                        }
                        Err(CircleError::OtherPaper) => {}
                        _ => break,
                    }
                }
            }
            if !clean {
                skipped += 1;
                continue;
            }
            judged += 1;
            let mut broke = if enrol && bad_in(&c) {
                Some(format!("right after the clean-up: {}", rev935b_state(&c)))
            } else {
                None
            };
            let mut late = held.clone();
            for _ in 0..rev935b_next(&mut seed, 7) {
                let mut pool = c.entries().to_vec();
                pool.extend(late.iter().cloned());
                at += 1;
                late.push(entry(&pool, &later, &mut seed, at));
            }
            let mut ends: Vec<(Vec<KeyId>, Vec<Paper>)> = vec![];
            for o in 0..4 {
                let mut v = late.clone();
                if o > 0 {
                    for i in (1..v.len()).rev() {
                        let j = rev935b_next(&mut seed, i + 1);
                        v.swap(i, j);
                    }
                }
                let mut d = c.clone();
                for s in &v {
                    d.merge(std::slice::from_ref(s)).unwrap();
                    let hit = if enrol { bad_in(&d) } else { bad_member(&d) };
                    if hit && broke.is_none() {
                        broke = Some(format!("arrival order {o}: {}", rev935b_state(&d)));
                    }
                }
                orders += 1;
                ends.push((keys(&d), d.papers.clone()));
            }
            let mut whole = c.entries().to_vec();
            whole.extend(late.iter().cloned());
            whole.reverse();
            let d = Circle::from_entries(&whole).unwrap();
            orders += 1;
            ends.push((keys(&d), d.papers.clone()));
            if ends.iter().any(|e| *e != ends[0]) {
                breaks += 1;
                if first.is_empty() || !first.contains("folded differently") {
                    first =
                        format!("round {round} setup {setup}: arrival orders folded differently");
                }
            } else if let Some(b) = broke {
                breaks += 1;
                if first.is_empty() {
                    first = format!("round {round} setup {setup}: {b}");
                }
            }
        }
        (judged, orders, skipped, breaks, first)
    }

    #[test]
    fn rev935b_search_after_the_clean_up_no_attacker_key_is_a_member_or_a_paper_key() {
        let (judged, orders, skipped, breaks, first) = rev935b_search(1200, true);
        let (cj, _, cs, cb, cfirst) = rev935b_search(300, false);
        eprintln!(
            "REV935B search: {judged} sets judged, {orders} arrival orders, {skipped} skipped, {breaks} breaks [{first}]; control without the new sheet: {cj} judged, {cs} skipped, {cb} with an attacker member [{cfirst}]"
        );
        assert!(cb > 0, "the control found nothing: the search has no teeth");
        assert_eq!(breaks, 0, "{first}");
    }

    // 935 round 3 (round 2 review, F1). A key enrolled AND added as a computer, neither entry seeing the other: its
    // enrolment is listed, marked as a computer's, and `recovery` (the last that is not a computer) passes it by.
    // `enroll` counts it (`OtherPaper` while one stands) and retires it, so once the computer is removed the old sheet
    // adds nothing. In every arrival order.
    #[test]
    fn r3_an_enrolled_key_that_is_also_a_computer_is_listed_marked_and_retired_by_enroll() {
        let (home, t, y) = (id(1), id(2), id(9));
        let ((p, _), (p2, _)) = (paper(96), paper(97));
        let mut base = Circle::found(&home, "Home", 1);
        assert!(base.add(&home, t.key(), "T", 2).unwrap());
        let a_t = base.adds[&t.key()][0].clone();
        // T, still a member, holds a copy of sheet P: it adds P's key as a computer and enrols it 16 times (one more
        // than an entry names), no entry seeing another.
        let a_p = forge(
            &t,
            vec![a_t.clone()],
            CircleOp::Add {
                key: p.key(),
                name: "Printer".into(),
                via: Via::Pair,
                headless: false,
            },
            3,
        );
        let es: Vec<Signed> = (0..16)
            .map(|i| forge(&t, vec![a_t.clone()], enrol_op(&p), 10 + i))
            .collect();
        let late = [a_p.clone(), es[0].clone(), es[1].clone()];
        let mut c = every_arrival(&base, &late, &|c| {
            let held = es
                .iter()
                .filter(|e| c.parsed.contains_key(&hash(e)))
                .count();
            let computer = c.is_member(&p.key());
            assert_eq!(
                c.papers().len(),
                held,
                "an enrolment that stands is not listed"
            );
            assert!(
                c.papers()
                    .iter()
                    .all(|q| q.key == p.key() && q.computer == computer),
                "a listed key is marked a computer exactly when it is one"
            );
            assert_eq!(c.recovery().is_some(), held > 0 && !computer);
        });
        c.merge(&es[2..]).unwrap();
        assert!(c.is_member(&p.key()) && c.papers().len() == 16);
        assert!(c.papers().iter().all(|q| q.computer) && c.recovery().is_none());
        // More stand than one entry names: the new sheet is enrolled, and `enroll` says one of the others is left.
        assert_eq!(c.enroll(&home, p2.key(), 30), Err(CircleError::OtherPaper));
        assert_eq!(
            c.papers()
                .iter()
                .map(|q| (q.key, q.computer))
                .collect::<Vec<_>>(),
            vec![(p.key(), true), (p2.key(), false)]
        );
        assert_eq!(c.recovery().map(|r| r.key), Some(p2.key()));
        assert_eq!(c.enroll(&home, p2.key(), 31), Ok(true));
        assert!(c.papers().iter().all(|q| q.key == p2.key() && !q.computer));
        // The computer goes. The old sheet then signs an add on each of its enrolments, on its own add and on the
        // heads: none counts.
        assert_eq!(c.remove(&home, &p.key(), vec![], 32), Ok(true));
        let mut adds: Vec<Signed> = es
            .iter()
            .chain([&a_p])
            .enumerate()
            .map(|(i, e)| forge(p.identity(), vec![hash(e)], add_op(&y, "Y"), 40 + i as i64))
            .collect();
        adds.push(signed(&c, p.identity(), add_op(&y, "Y"), 60));
        c.merge(&adds).unwrap();
        assert_eq!(
            c.entries().len(),
            40,
            "premise: every add of the old sheet was taken"
        );
        assert!(
            !c.is_member(&y.key()) && !c.is_paper(&p.key()),
            "the replaced sheet added a computer"
        );
        assert_eq!(c.recovery().map(|r| r.key), Some(p2.key()));
        same_every_order(&c);
    }

    // ---- rev935c: takeover probes, round 3. Paste inside `mod tests` of
    // crates/seq-peer/src/circle.rs (before its last brace). Fixed made-up seeds only (`id(n)`, `paper(n)`).
    // Run: cargo test -p seq-peer --lib -- rev935c --nocapture   (read the REV935C lines)

    /// N1 (F1's neighbour). `enroll` answers `Ok(false)` for two different facts: "this key is the one paper key
    /// already" (the end state holds) and "this key is a computer" (nothing was done, whatever else stands). The
    /// thief holds T (a member, not yet removed) and a copy of the person's sheet P. T enrols 16 throwaway keys beside
    /// each other, so Home's first `enroll(P2)` names 15 of them (its own enrolment of P sorts last) and says
    /// `OtherPaper`. With `race`, T then adds P2's PUBLIC key (now in the log) as a computer beside its enrolment.
    /// Home calls `enroll(P2)` again, as the doc says. Then the person removes T and the unknown computer, and the old
    /// sheet signs an add. Returns what `enroll` said each time, whether another key's enrolment stood when it last
    /// said `Ok`, and whether the old sheet added a computer.
    fn rev935c_n1(race: bool) -> (Vec<Result<bool, CircleError>>, bool, bool) {
        let (home, t, y) = (id(1), id(2), id(9));
        let ((p, _), (p2, _)) = (paper(94), paper(95));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, t.key(), "T", 2).unwrap());
        let a_t = c.adds[&t.key()][0].clone();
        assert!(c.enroll(&home, p.key(), 3).unwrap());
        let e_p = c.papers()[0].entry.clone();
        let throw: Vec<Signed> = (0..16u8)
            .map(|i| {
                forge(
                    &t,
                    vec![a_t.clone()],
                    CircleOp::Recovery {
                        key: id(100 + i).key(),
                    },
                    10 + i as i64,
                )
            })
            .collect();
        c.merge(&throw).unwrap();
        assert_eq!(c.papers().len(), 17, "P and 16 throwaway enrolments stand");
        let mut said = vec![c.enroll(&home, p2.key(), 100)];
        eprintln!(
            "REV935C n1/{race} first enroll said {:?}: {} papers stand, old sheet stands {}",
            said[0],
            c.papers().len(),
            c.is_paper(&p.key())
        );
        if race {
            c.merge(&[forge(
                &t,
                vec![a_t.clone()],
                CircleOp::Add {
                    key: p2.key(),
                    name: "Printer".into(),
                    via: Via::Pair,
                    headless: false,
                },
                101,
            )])
            .unwrap();
            eprintln!(
                "REV935C n1/{race} T added the NEW sheet's key as a computer: member {}, papers {:?}, recovery() is the new sheet {}",
                c.is_member(&p2.key()),
                c.papers().iter().map(|q| (q.key == p2.key(), q.computer)).collect::<Vec<_>>(),
                c.recovery().is_some_and(|q| q.key == p2.key())
            );
            same_every_order(&c);
        }
        for n in 0..8 {
            if said.last() != Some(&Err(CircleError::OtherPaper)) {
                break;
            }
            said.push(c.enroll(&home, p2.key(), 102 + n));
        }
        let others =
            said.last().is_some_and(|r| r.is_ok()) && c.papers().iter().any(|q| q.key != p2.key());
        eprintln!(
            "REV935C n1/{race} enroll said {said:?}; another key's enrolment stands at that Ok: {others}; old sheet stands {}",
            c.is_paper(&p.key())
        );
        let r_t = c.remove(&home, &t.key(), vec![], 200);
        let r_pr = c.remove(&home, &p2.key(), vec![], 201);
        eprintln!(
            "REV935C n1/{race} remove T {r_t:?}, remove the printer {r_pr:?}: members {:?}, {} papers, old sheet stands {}, recovery() is the new sheet {}",
            c.members().map(|m| m.name.clone()).collect::<Vec<_>>(),
            c.papers().len(),
            c.is_paper(&p.key()),
            c.recovery().is_some_and(|q| q.key == p2.key())
        );
        // Round 4 contract: `Clash` told the person the new sheet was NOT enrolled. With the unknown computer gone
        // they print a fresh sheet and enrol it until it stands alone; only then is the old one retired.
        if said.last() == Some(&Err(CircleError::Clash)) {
            let (p3, _) = paper(77);
            let mut again = c.enroll(&home, p3.key(), 210);
            for n in 0..8 {
                if again != Err(CircleError::OtherPaper) {
                    break;
                }
                again = c.enroll(&home, p3.key(), 211 + n);
            }
            assert_eq!(
                again,
                Ok(true),
                "a fresh sheet stands alone once the unknown computer is gone"
            );
        }
        c.merge(&[forge(p.identity(), vec![e_p.clone()], add_op(&y, "Y"), 300)])
            .unwrap();
        eprintln!(
            "REV935C n1/{race} after the old sheet signs an add on its enrolment: members {:?} ({} entries)",
            c.members().map(|m| m.name.clone()).collect::<Vec<_>>(),
            c.entries().len()
        );
        same_every_order(&c);
        (said, others, c.is_member(&y.key()))
    }

    #[test]
    fn rev935c_n1_control_without_the_race_the_second_enroll_retires_the_old_sheet() {
        let (said, others, y) = rev935c_n1(false);
        assert_eq!(said, vec![Err(CircleError::OtherPaper), Ok(true)]);
        assert!(
            !others && !y,
            "control: others stand {others}, old sheet added a computer {y}"
        );
    }

    #[test]
    fn rev935c_n1_enroll_refuses_a_new_key_made_a_computer_and_a_fresh_sheet_retires_the_old_one() {
        let (said, others, y) = rev935c_n1(true);
        assert_eq!(
            said,
            vec![Err(CircleError::OtherPaper), Err(CircleError::Clash)]
        );
        assert!(
            !(others || y),
            "TAKEOVER (N1): enroll said {said:?}; at its last Ok another key's enrolment stood ({others}); after the thief and the unknown computer were removed the replaced sheet added a computer ({y})"
        );
    }

    /// Attack 1, "void now, counted later": over random logs (computers and sheets signing adds, removals and
    /// enrolments on random parents), an enrolment that does not stand in a prefix of the fold's order (void or
    /// retired there) never stands in the whole log. Control: enrolments that stand in a prefix and not in the whole
    /// log exist (the generator makes enrolments that count and are later retired or voided).
    #[test]
    fn rev935c_an_enrolment_that_does_not_stand_never_stands_later() {
        let comps = [id(1), id(2), id(3), id(4)];
        let ((pa, _), (pb, _)) = (paper(96), paper(97));
        let signers: Vec<&Identity> = comps.iter().chain([pa.identity(), pb.identity()]).collect();
        let all_keys: Vec<KeyId> = signers.iter().map(|s| s.key()).collect();
        let (mut judged, mut breaks, mut control, mut stood) = (0u32, 0u32, 0u32, 0u32);
        for run in 0..600u64 {
            let mut seed = 0x935c_0000 + run;
            let root = Circle::found(&comps[0], "Home", 1);
            let mut all: Vec<Signed> = root.entries().to_vec();
            let mut hs: Vec<String> = all.iter().map(hash).collect();
            let n = 6 + rev935b_next(&mut seed, 16);
            for i in 0..n {
                let by = if rev935b_next(&mut seed, 3) == 0 {
                    signers[0]
                } else {
                    signers[rev935b_next(&mut seed, signers.len())]
                };
                let mut parents: Vec<String> = vec![];
                for _ in 0..1 + rev935b_next(&mut seed, 3) {
                    let h = hs[rev935b_next(&mut seed, hs.len())].clone();
                    if !parents.contains(&h) {
                        parents.push(h);
                    }
                }
                let k = all_keys[rev935b_next(&mut seed, all_keys.len())];
                let op = match rev935b_next(&mut seed, 5) {
                    0 | 1 => CircleOp::Add {
                        key: k,
                        name: format!("n{i}"),
                        via: Via::Pair,
                        headless: false,
                    },
                    2 => CircleOp::Remove {
                        key: k,
                        seen: vec![],
                    },
                    _ => CircleOp::Recovery { key: k },
                };
                let s = forge(by, parents, op, 10 + i as i64);
                hs.push(hash(&s));
                all.push(s);
            }
            let full = Circle::from_entries(&all).unwrap();
            let by_hash: HashMap<String, Signed> =
                all.iter().map(|s| (hash(s), s.clone())).collect();
            let order = full.order();
            let stand_full: HashSet<String> =
                full.papers().iter().map(|q| q.entry.clone()).collect();
            for cut in 1..order.len() {
                let part: Vec<Signed> = order[..cut].iter().map(|h| by_hash[h].clone()).collect();
                let c = Circle::from_entries(&part).unwrap();
                let stand: HashSet<String> = c.papers().iter().map(|q| q.entry.clone()).collect();
                for h in &order[..cut] {
                    if !matches!(c.parsed[h].1.op, CircleOp::Recovery { .. }) {
                        continue;
                    }
                    if stand.contains(h) {
                        stood += 1;
                        if !stand_full.contains(h) {
                            control += 1;
                        }
                    } else {
                        judged += 1;
                        if stand_full.contains(h) {
                            breaks += 1;
                        }
                    }
                }
            }
        }
        eprintln!(
            "REV935C monotone: judged {judged} (enrolment not standing in a prefix), breaks {breaks}; standing in a prefix {stood}, of which gone in the whole log {control} (control)"
        );
        assert!(judged > 0 && control > 0, "the search judged nothing");
        assert_eq!(breaks, 0, "an enrolment that did not stand stands later");
    }

    fn by_account(c: &mut Circle, by: &Identity, k: &Identity, name: &str, at: i64) {
        assert_eq!(
            c.add_as(by, k.key(), name, Via::Account, false, at),
            Ok(true)
        );
    }

    fn seen_of(c: &Circle) -> Vec<KeyId> {
        c.members()
            .map(|m| m.key)
            .filter(|k| c.is_seen(k))
            .collect()
    }

    /// A computer the person's account added waits to be seen: a computer that is itself seen says so, or the paper
    /// key does. One a code added, or that founded the circle, is seen from the start, and saying so again adds no
    /// entry, so the 128-entry cap is spent only on account adds.
    #[test]
    fn an_account_add_is_seen_only_when_a_seen_computer_or_the_paper_key_says_so() {
        let (home, laptop, desk, tablet) = (id(1), id(2), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        assert!(c.add(&home, laptop.key(), "Laptop", 2).unwrap());
        by_account(&mut c, &home, &desk, "Desk PC", 3);
        assert!(c.is_member(&desk.key()), "a member all the same");
        assert_eq!(seen_of(&c), sorted(&[home.key(), laptop.key()]));
        let n = c.entries().len();
        assert_eq!(c.see(&laptop, &home.key(), 4), Ok(false));
        assert_eq!(c.see(&laptop, &laptop.key(), 4), Ok(false));
        assert_eq!(c.see(&laptop, &id(9).key(), 4), Ok(false), "not a member");
        assert_eq!(c.entries().len(), n, "no entry for what is seen already");
        // A computer that waits itself cannot say another is seen, and one it signs anyway counts for nothing.
        by_account(&mut c, &home, &tablet, "Tablet", 5);
        assert_eq!(c.see(&desk, &tablet.key(), 6), Err(CircleError::NotAMember));
        let its = c.adds[&tablet.key()].clone();
        let forged = forge(&desk, its, CircleOp::Seen { key: tablet.key() }, 6);
        assert!(c.merge(&[forged]).unwrap());
        assert!(!c.is_seen(&tablet.key()));
        // The laptop says the desk is seen; the paper key says the tablet is.
        assert_eq!(c.see(&laptop, &desk.key(), 7), Ok(true));
        assert!(c.is_seen(&desk.key()));
        let mut c2 = Circle::found(&home, "Home", 1);
        c2.merge(c.entries()).unwrap();
        let (key, _) = paper(7);
        assert!(c2.enroll(&home, key.key(), 8).unwrap());
        by_account(&mut c2, &home, &id(5), "Phone", 9);
        assert_eq!(c2.see(key.identity(), &id(5).key(), 10), Ok(true));
        assert!(c2.is_seen(&id(5).key()));
        same_every_order(&c);
        same_every_order(&c2);
    }

    fn sorted(k: &[KeyId]) -> Vec<KeyId> {
        let mut v = k.to_vec();
        v.sort();
        v
    }

    /// A seen is for the add it saw and stands while its signer does. A `Seen` is a leaf that no removal can name, so
    /// the signer removed, what it said goes with it and the computer waits again; what it added by a code while seen
    /// stays seen. The computer removed and added by the account again waits again.
    #[test]
    fn a_seen_holds_while_its_signer_stands_and_a_code_add_outlives_it() {
        let (home, laptop, desk, tablet) = (id(1), id(2), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        by_account(&mut c, &home, &desk, "Desk PC", 3);
        assert_eq!(c.see(&laptop, &desk.key(), 4), Ok(true));
        assert_eq!(c.add(&laptop, tablet.key(), "Tablet", 5), Ok(true));
        assert!(c.remove(&home, &laptop.key(), vec![], 6).unwrap());
        assert_eq!(seen_of(&c), sorted(&[home.key(), tablet.key()]));
        assert!(c.is_member(&desk.key()), "the desk waits again");
        same_every_order(&c);
        assert_eq!(c.see(&home, &desk.key(), 7), Ok(true));
        assert!(c.remove(&home, &desk.key(), vec![], 8).unwrap());
        by_account(&mut c, &home, &desk, "Desk PC", 9);
        assert!(
            !c.is_seen(&desk.key()),
            "the earlier seen saw the earlier add"
        );
        assert_eq!(c.see(&home, &desk.key(), 10), Ok(true));
        same_every_order(&c);
    }

    /// A computer that waits to be seen passes its wait on: one it adds by a code waits too, and says nothing that
    /// counts, so it cannot vouch for the computer that added it. Seeing the first later does not see the second: each
    /// is seen on its own.
    #[test]
    fn a_code_add_by_a_computer_that_waits_waits_too() {
        let (home, desk, tablet) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        by_account(&mut c, &home, &desk, "Desk PC", 2);
        assert_eq!(c.add(&desk, tablet.key(), "Tablet", 3), Ok(true));
        assert!(c.is_member(&tablet.key()));
        assert_eq!(
            seen_of(&c),
            vec![home.key()],
            "the tablet waits with the desk"
        );
        // On the tablet's own add, so it rests on its signer's add as every entry must.
        let on = c.adds[&tablet.key()].clone();
        let vouch = forge(&tablet, on, CircleOp::Seen { key: desk.key() }, 4);
        assert!(c.merge(&[vouch]).unwrap());
        assert!(
            !c.is_seen(&desk.key()),
            "a computer that waits vouches for nobody"
        );
        same_every_order(&c);
        assert_eq!(c.see(&home, &desk.key(), 5), Ok(true));
        assert_eq!(seen_of(&c), sorted(&[home.key(), desk.key()]));
        assert_eq!(c.see(&home, &tablet.key(), 6), Ok(true));
        assert_eq!(seen_of(&c), sorted(&[home.key(), desk.key(), tablet.key()]));
        // Seen now, the desk vouches: a computer it adds by a code is seen, and its word sees the account's add.
        let (phone, mini) = (id(4), id(5));
        assert_eq!(c.add(&desk, phone.key(), "Phone", 7), Ok(true));
        by_account(&mut c, &home, &mini, "Mini", 8);
        assert_eq!(c.see(&desk, &mini.key(), 9), Ok(true));
        assert!(c.is_seen(&phone.key()) && c.is_seen(&mini.key()));
        same_every_order(&c);
    }

    /// The computer a removed one names as its remover is the signer of the removal that counted and took it out:
    /// never a removal that does not count (here a stranger's, which removes nobody), whatever order entries came in.
    #[test]
    fn the_remover_named_is_the_one_whose_removal_took_the_computer_out() {
        let (home, desk, stranger) = (id(1), id(2), id(7));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, desk.key(), "Desk PC", 2).unwrap();
        let void = signed(&c, &stranger, rm(&desk), 3);
        assert!(c.merge(&[void]).unwrap());
        assert!(
            c.is_member(&desk.key()),
            "a stranger's removal does not count"
        );
        assert_eq!(c.remover_of(&desk.key()), None);
        assert_eq!(c.remove(&home, &desk.key(), vec![], 4), Ok(true));
        assert_eq!(c.remover_of(&desk.key()), Some(home.key()));
        let all = c.entries().to_vec();
        let mut back = Circle::found(&home, "Home", 1);
        back.merge(&all.iter().rev().cloned().collect::<Vec<_>>())
            .unwrap();
        assert_eq!(
            back.remover_of(&desk.key()),
            Some(home.key()),
            "in every order"
        );
    }

    /// A computer that waits gets no paper standing from an enrolment of its own key: that enrolment does not count
    /// (a computer's key is never a paper key), so a `Seen` of itself on top of it sees nothing. Control: the paper key
    /// a seen computer enrolled sees it.
    #[test]
    fn a_computer_that_waits_is_not_seen_through_an_enrolment_of_its_own_key() {
        let (home, desk) = (id(1), id(2));
        let mut c = Circle::found(&home, "Home", 1);
        by_account(&mut c, &home, &desk, "Desk PC", 2);
        let on = c.adds[&desk.key()].clone();
        let own = forge(&desk, on, CircleOp::Recovery { key: desk.key() }, 3);
        let under = hash(&own);
        assert!(c.merge(&[own]).unwrap());
        assert!(!c.is_paper(&desk.key()), "it does not count");
        let said = forge(&desk, vec![under], CircleOp::Seen { key: desk.key() }, 4);
        assert!(c.merge(&[said]).unwrap());
        assert!(!c.is_seen(&desk.key()), "no standing from it");
        same_every_order(&c);
        let (sheet, _) = paper(9);
        assert!(c.enroll(&home, sheet.key(), 5).unwrap());
        assert_eq!(c.see(sheet.identity(), &desk.key(), 6), Ok(true));
        same_every_order(&c);
    }

    /// A key a computer that waits enrolled is a paper key all the same, but its enrolment vouches for nothing: what
    /// that key says sees nobody, the computer that enrolled it included. An enrolment vouches when a computer the
    /// person had seen signed it. Controls: the person's sheet, enrolled again by home, sees the desk; and a sheet the
    /// desk enrols once home has seen it sees an account's add.
    #[test]
    fn a_paper_key_a_computer_that_waits_enrolled_sees_nobody() {
        let (home, desk, phone) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        by_account(&mut c, &home, &desk, "Desk PC", 2);
        let (held, _) = paper(8);
        assert_eq!(c.enroll(&desk, held.key(), 3), Ok(true));
        assert!(c.is_paper(&held.key()), "an enrolment that counts");
        let said = signed(&c, held.identity(), CircleOp::Seen { key: desk.key() }, 4);
        assert!(c.merge(&[said]).unwrap());
        assert!(
            !c.is_seen(&desk.key()),
            "the key it enrolled vouches for nobody"
        );
        same_every_order(&c);
        let (sheet, _) = paper(9);
        assert_eq!(c.enroll(&home, sheet.key(), 5), Ok(true));
        assert_eq!(c.see(sheet.identity(), &desk.key(), 6), Ok(true));
        same_every_order(&c);
        // Home says so too, so the desk stays seen once its own enrolment below retires the sheet.
        let by_home = signed(&c, &home, CircleOp::Seen { key: desk.key() }, 7);
        assert!(c.merge(&[by_home]).unwrap());
        let (next, _) = paper(10);
        assert_eq!(c.enroll(&desk, next.key(), 8), Ok(true));
        assert!(c.is_seen(&desk.key()));
        by_account(&mut c, &home, &phone, "Phone", 9);
        assert_eq!(c.see(next.identity(), &phone.key(), 10), Ok(true));
        same_every_order(&c);
    }

    /// A server (no screen) adds nobody because the account listed it: its account add does not open, on any member.
    /// Its add after a typed code and the pairing number counts, as any computer's does.
    #[test]
    fn a_server_s_account_add_admits_nobody_and_its_typed_code_add_does() {
        let (home, server, desk) = (id(1), id(2), id(3));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, server.key(), "Build Box", 2).unwrap();
        assert!(c
            .add_as(&server, desk.key(), "Desk PC", Via::Account, true, 3)
            .is_err());
        let op = CircleOp::Add {
            key: desk.key(),
            name: "Desk PC".into(),
            via: Via::Account,
            headless: true,
        };
        let forged = signed(&c, &server, op, 3);
        assert!(!c.merge(&[forged]).unwrap(), "it does not open");
        assert!(!c.is_member(&desk.key()));
        assert_eq!(
            c.add_as(&server, desk.key(), "Desk PC", Via::Pair, true, 4),
            Ok(true)
        );
        assert!(c.is_member(&desk.key()) && c.is_seen(&desk.key()));
    }

    /// A computer still on 0.2.2 reads what this one writes: a code's add is the bytes it wrote before, an account's
    /// add parses there as an add, and no entry rests on a `seen` it cannot read, so what comes after one still counts
    /// there: the members it folds are the same.
    #[test]
    fn a_computer_on_an_older_build_reads_every_entry_but_seen_and_never_waits_on_one() {
        #[derive(Deserialize)]
        #[serde(tag = "op", rename_all = "snake_case")]
        #[allow(dead_code)]
        enum Old {
            Found {
                name: String,
            },
            Add {
                key: KeyId,
                name: String,
            },
            Remove {
                key: KeyId,
                #[serde(default)]
                seen: Vec<Mark>,
            },
            Device {
                device: String,
            },
            Recovery {
                key: KeyId,
            },
        }
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct OldEntry {
            parents: Vec<String>,
            at: i64,
            op: Old,
        }
        let (home, laptop, desk, tablet) = (id(1), id(2), id(3), id(4));
        let mut c = Circle::found(&home, "Home", 1);
        c.add(&home, laptop.key(), "Laptop", 2).unwrap();
        let pair_add = c.entries().last().unwrap().body.clone();
        by_account(&mut c, &home, &desk, "Desk PC", 3);
        assert_eq!(c.see(&laptop, &desk.key(), 4), Ok(true));
        c.add(&home, tablet.key(), "Tablet", 5).unwrap();
        c.bind(&desk, "dd", 6).unwrap();
        assert!(c.remove(&home, &laptop.key(), vec![], 7).unwrap());
        assert!(!pair_add.contains("via") && !pair_add.contains("headless"));
        let is_seen_entry = |s: &Signed| matches!(open(s), Some((_, _, e)) if matches!(e.op, CircleOp::Seen { .. }));
        let seens: HashSet<String> = c
            .entries()
            .iter()
            .filter(|s| is_seen_entry(s))
            .map(hash)
            .collect();
        assert_eq!(seens.len(), 1, "control: the seen is there");
        for s in c.entries() {
            let old = crate::json_from_str::<OldEntry>(&s.body);
            assert_eq!(old.is_err(), seens.contains(&hash(s)), "{}", s.body);
            let e = open(s).unwrap().2;
            assert!(e.parents.iter().all(|p| !seens.contains(p)), "{}", s.body);
        }
        let older: Vec<Signed> = (c.entries().iter())
            .filter(|s| !is_seen_entry(s))
            .cloned()
            .collect();
        assert_eq!(keys(&Circle::from_entries(&older).unwrap()), keys(&c));
    }
}
