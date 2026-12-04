//! Inviting a friend to a shared workspace, over the friend link only ([`crate::social`]).
//!
//! A shared workspace is a team ([`crate::team`]) whose signed first entry names an id that starts with
//! [`WORKSPACE_TEAM_PREFIX`]; the computer that shared it owns the team and is its host. Three signed frames carry an
//! invite between two friends' machines, each under its own domain and always signed by the machine that sends it:
//! - [`WsInvite`], from the host to one friend's machine;
//! - [`WsAnswer`], from that machine: `seen` once the invite is stored there, `decline`, `accept` with that machine's
//!   own signed enrollment into the team, or `closed` once a close is stored there;
//! - [`WsClosed`], from the host: the invite was withdrawn, declined or expired.
//!
//! What arrives is held to sizes and plain lines here, and the expiry a sender wrote is capped by this computer's
//! clock, so no friend can pin an invite open.
use crate::id::{Identity, KeyId};
use crate::team::{Signed, Team, TeamRole};
use serde::{Deserialize, Serialize};

const INVITE_DOMAIN: &[u8] = b"seq-peer/v1/ws-invite\n";
const ANSWER_DOMAIN: &[u8] = b"seq-peer/v1/ws-answer\n";
const CLOSED_DOMAIN: &[u8] = b"seq-peer/v1/ws-closed\n";

pub const WORKSPACE_TEAM_PREFIX: &str = "ws-";
/// The longest an invite stays open on the machine it reaches, whatever its sender wrote.
pub const WS_INVITE_TTL_MS: i64 = 7 * 24 * 3600 * 1000;
/// How far two friends' clocks may disagree for a stamp in a frame.
pub const WS_SKEW_MS: i64 = 60_000;
/// The largest signed body of any of the three frames.
pub const MAX_WS_BODY: usize = 2048;

/// A team is a shared workspace when the id its signed first entry names starts with [`WORKSPACE_TEAM_PREFIX`]. Both
/// machines read it from the chain, so they agree.
pub fn is_workspace_team(team: &Team) -> bool {
    team.id.starts_with(WORKSPACE_TEAM_PREFIX)
}

/// 32 lowercase hex characters: an invite id, or what follows the prefix in a workspace team id.
fn hex32(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn random_hex32() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| format!("no OS randomness: {e}"))?;
    Ok(crate::id::hex(&b))
}

/// A fresh invite id from the OS random source.
pub fn new_invite_id() -> Result<String, String> {
    random_hex32()
}

/// A fresh id for a workspace team, from the OS random source and never a local workspace's id.
pub fn new_workspace_team_id() -> Result<String, String> {
    Ok(format!("{WORKSPACE_TEAM_PREFIX}{}", random_hex32()?))
}

pub fn workspace_team_id_ok(id: &str) -> bool {
    id.strip_prefix(WORKSPACE_TEAM_PREFIX).is_some_and(hex32)
}

fn open_body<T: for<'de> Deserialize<'de>>(s: &Signed, from: &KeyId, domain: &[u8]) -> Option<T> {
    if s.key != *from || s.body.len() > MAX_WS_BODY || !s.check(domain) {
        return None;
    }
    crate::json_from_str(&s.body).ok()
}

fn sign<T: Serialize>(id: &Identity, domain: &[u8], body: &T) -> Signed {
    Signed::make(id, domain, crate::json_to_string(body).unwrap_or_default())
}

/// The host's invite of one friend's machine into a workspace team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WsInvite {
    pub id: String,
    pub team: String,
    /// The workspace's name as its host calls it.
    pub name: String,
    pub role: TeamRole,
    pub to: KeyId,
    pub created_at: i64,
    pub expires_at: i64,
}

impl WsInvite {
    pub fn sign(&self, id: &Identity) -> Signed {
        sign(id, INVITE_DOMAIN, self)
    }

    /// An invite `from` sent to `me`, read at `now`: signed by the sender, for this machine, a member or admin role, a
    /// plain name, well-formed ids, not stamped ahead of this clock, and still open. Its expiry is capped at
    /// [`WS_INVITE_TTL_MS`] from now.
    pub fn open(s: &Signed, from: &KeyId, me: &KeyId, now: i64) -> Option<WsInvite> {
        let mut i: WsInvite = open_body(s, from, INVITE_DOMAIN)?;
        i.expires_at = i.expires_at.min(now.saturating_add(WS_INVITE_TTL_MS));
        let ok = i.to == *me
            && matches!(i.role, TeamRole::Member | TeamRole::Admin)
            && hex32(&i.id)
            && workspace_team_id_ok(&i.team)
            && crate::social::plain_line(&i.name, crate::social::MAX_NAME_CHARS)
            && i.created_at <= now.saturating_add(WS_SKEW_MS)
            && i.expires_at > now;
        ok.then_some(i)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WsAnswerKind {
    /// The invite is stored on the invitee's machine.
    Seen,
    Decline,
    /// A yes: the answer carries the invitee machine's enrollment request ([`crate::team::TeamLog::enroll_request`]).
    Accept,
    /// A [`WsClosed`] is stored on the invitee's machine.
    Closed,
}

/// The invitee's machine's answer to one invite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WsAnswer {
    pub id: String,
    pub kind: WsAnswerKind,
    pub at: i64,
    /// With `accept` only: the enrollment, signed by the machine that answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enroll: Option<Signed>,
}

impl WsAnswer {
    pub fn sign(&self, id: &Identity) -> Signed {
        sign(id, ANSWER_DOMAIN, self)
    }

    /// An answer `from` signed; an `accept` carries an enrollment `from` signed too, and nothing else does.
    pub fn open(s: &Signed, from: &KeyId) -> Option<WsAnswer> {
        let a = open_body::<WsAnswer>(s, from, ANSWER_DOMAIN)?;
        let enroll_ok = match (&a.kind, &a.enroll) {
            (WsAnswerKind::Accept, Some(e)) => e.key == *from,
            (WsAnswerKind::Accept, None) | (_, Some(_)) => false,
            (_, None) => true,
        };
        (hex32(&a.id) && enroll_ok).then_some(a)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WsWhy {
    Withdrawn,
    Declined,
    Expired,
}

/// The host closes one invite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WsClosed {
    pub id: String,
    pub why: WsWhy,
    pub at: i64,
}

impl WsClosed {
    pub fn sign(&self, id: &Identity) -> Signed {
        sign(id, CLOSED_DOMAIN, self)
    }

    pub fn open(s: &Signed, from: &KeyId) -> Option<WsClosed> {
        open_body::<WsClosed>(s, from, CLOSED_DOMAIN).filter(|c| hex32(&c.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::{
        DeviceKind, DeviceLink, Friend, Profile, Social, SocialEvent, SocialFrame,
    };
    use crate::team::{TeamLog, TeamOp};

    const SINCE: i64 = 1_000_000;
    const NOW: i64 = 2_000_000;
    const ID: &str = "0123456789abcdef0123456789abcdef";
    const TEAM: &str = "ws-fedcba9876543210fedcba9876543210";

    fn who(seed: u8) -> Identity {
        Identity::from_seed(&[seed; 32])
    }

    fn friend(key: KeyId, name: &str) -> Friend {
        Friend {
            key,
            person_id: name.to_lowercase(),
            name: name.into(),
            since: SINCE,
            addr: None,
        }
    }

    /// Bo, with Ana as a friend since [`SINCE`].
    fn bo_with_ana() -> (Social, Identity, Identity) {
        let (ana, bo) = (who(1), who(2));
        let mut s = Social::new(bo.clone(), Profile::new("Bo", 1), None).unwrap();
        s.add_friend(friend(ana.key(), "Ana"));
        (s, ana, bo)
    }

    fn invite(to: &Identity) -> WsInvite {
        WsInvite {
            id: ID.into(),
            team: TEAM.into(),
            name: "Studio".into(),
            role: TeamRole::Member,
            to: to.key(),
            created_at: NOW - 10,
            expires_at: NOW + 3_600_000,
        }
    }

    fn frame(f: SocialFrame) -> Vec<u8> {
        crate::json_to_vec(&f).unwrap()
    }

    fn invite_frame(signer: &Identity, i: &WsInvite) -> Vec<u8> {
        frame(SocialFrame::WsInvite {
            invite: i.sign(signer),
        })
    }

    /// What one frame from `from` turned into on `s`.
    fn hear(s: &mut Social, from: &Identity, bytes: &[u8]) -> Vec<SocialEvent> {
        s.handle(from.key(), bytes, NOW);
        s.take_events()
    }

    /// Whether one frame from `from` was dropped on `s`.
    fn drops(s: &mut Social, from: &Identity, bytes: &[u8]) -> bool {
        matches!(hear(s, from, bytes)[..], [SocialEvent::Dropped { .. }])
    }

    type Change = fn(&mut WsInvite);

    fn with(to: &Identity, change: Change) -> WsInvite {
        let mut i = invite(to);
        change(&mut i);
        i
    }

    /// Cy's team with Bo in it, so Cy is Bo's teammate and not his friend.
    fn team_with(cy: &Identity, bo: &Identity) -> Team {
        let c = crate::consent::Consent::acknowledge(cy, 1);
        let mut log = TeamLog::create(cy, &c, "team-acme", "Acme", "cy", "Cy", 1).unwrap();
        let code_hash = crate::roster::invite_hash("k");
        let (expires_at, role) = (100, TeamRole::Member);
        let inv = TeamOp::Invite {
            code_hash,
            expires_at,
            role,
        };
        log.append(cy, &TeamLog::request(cy, "team-acme", inv, 2), 2)
            .unwrap();
        let bc = crate::consent::Consent::acknowledge(bo, 1);
        let enroll = TeamLog::enroll_request(bo, &bc, "team-acme", "bo", "Bo", "k", 3).unwrap();
        log.append(cy, &enroll, 3).unwrap();
        log.team().clone()
    }

    /// `desk` is one of this person's own computers, and is also on the friends list.
    fn own_computer(s: &mut Social, desk: &Identity) {
        s.add_friend(friend(desk.key(), "Desk"));
        let kind = DeviceKind::Computer;
        let (name, host, expires_at) = ("Desk PC".into(), false, None);
        s.link_device(DeviceLink {
            key: desk.key(),
            name,
            since: SINCE,
            host,
            kind,
            expires_at,
        });
    }

    #[test]
    fn a_friends_workspace_invite_is_taken_with_its_expiry_capped() {
        let (mut s, ana, bo) = bo_with_ana();
        let evs = hear(&mut s, &ana, &invite_frame(&ana, &invite(&bo)));
        let ok = |i: &WsInvite| i.name == "Studio" && i.expires_at == NOW + 3_600_000;
        assert!(
            matches!(&evs[..], [SocialEvent::WsInvite { from, invite }] if *from == ana.key() && ok(invite))
        );
        let far = with(&bo, |i| i.expires_at = i64::MAX);
        let evs = hear(&mut s, &ana, &invite_frame(&ana, &far));
        let capped = |i: &WsInvite| i.expires_at == NOW + WS_INVITE_TTL_MS;
        assert!(
            matches!(&evs[..], [SocialEvent::WsInvite { invite, .. }] if capped(invite)),
            "{evs:?}"
        );
    }

    #[test]
    fn a_workspace_invite_from_anyone_but_a_friend_is_dropped() {
        let (mut s, ana, bo) = bo_with_ana();
        let (eve, cy, desk) = (who(9), who(3), who(4));
        assert!(
            !drops(&mut s, &ana, &invite_frame(&ana, &invite(&bo))),
            "control: a friend"
        );
        assert!(
            drops(&mut s, &eve, &invite_frame(&eve, &invite(&bo))),
            "a stranger"
        );
        s.set_team(&team_with(&cy, &bo));
        assert!(s.may_see(&cy.key()), "Cy is a teammate");
        assert!(
            drops(&mut s, &cy, &invite_frame(&cy, &invite(&bo))),
            "a teammate, not a friend"
        );
        own_computer(&mut s, &desk);
        assert!(
            drops(&mut s, &desk, &invite_frame(&desk, &invite(&bo))),
            "Bo's own computer"
        );
    }

    #[test]
    fn a_friends_invite_that_is_not_for_this_machine_or_not_well_formed_is_dropped() {
        let (mut s, ana, bo) = bo_with_ana();
        let cases: [(&str, Change); 11] = [
            ("for another machine", |i| i.to = who(9).key()),
            ("an owner role", |i| i.role = TeamRole::Owner),
            ("a technical staff role", |i| {
                i.role = TeamRole::TechnicalStaff
            }),
            ("a direction character", |i| {
                i.name = "Stu\u{202e}dio".into()
            }),
            ("an empty name", |i| i.name = " ".into()),
            ("expired", |i| i.expires_at = NOW),
            ("stamped far ahead", |i| i.created_at = NOW + WS_SKEW_MS + 1),
            ("older than the friendship", |i| {
                i.created_at = SINCE - WS_SKEW_MS - 1
            }),
            ("a local workspace id", |i| i.team = "main".into()),
            ("a short invite id", |i| i.id = "abc".into()),
            ("too large", |i| i.name = "n".repeat(MAX_WS_BODY)),
        ];
        for (why, change) in cases {
            assert!(
                drops(&mut s, &ana, &invite_frame(&ana, &with(&bo, change))),
                "{why}"
            );
        }
        let skewed = with(&bo, |i| i.created_at = SINCE - WS_SKEW_MS);
        assert!(
            !drops(&mut s, &ana, &invite_frame(&ana, &skewed)),
            "control: a minute of skew"
        );
        assert!(
            drops(&mut s, &ana, &invite_frame(&who(9), &invite(&bo))),
            "signed by Eve, sent by Ana"
        );
        let mut forged = invite(&bo).sign(&ana);
        forged.body = forged.body.replace("member", "admin");
        assert!(
            drops(
                &mut s,
                &ana,
                &frame(SocialFrame::WsInvite { invite: forged })
            ),
            "changed"
        );
        let body = crate::json_to_string(&invite(&bo)).unwrap();
        let invite = Signed::make(&ana, ANSWER_DOMAIN, body);
        assert!(
            drops(&mut s, &ana, &frame(SocialFrame::WsInvite { invite })),
            "another domain"
        );
    }

    #[test]
    fn answers_and_closes_come_only_from_a_friend_and_only_signed_by_it() {
        let (mut s, ana, bo) = bo_with_ana();
        let eve = who(9);
        let answer = |by: &Identity, kind| {
            let answer = WsAnswer {
                id: ID.into(),
                kind,
                at: NOW,
                enroll: None,
            }
            .sign(by);
            frame(SocialFrame::WsAnswer { answer })
        };
        let closed = |by: &Identity, why| {
            let closed = WsClosed {
                id: ID.into(),
                why,
                at: NOW,
            }
            .sign(by);
            frame(SocialFrame::WsClosed { closed })
        };
        for kind in [
            WsAnswerKind::Seen,
            WsAnswerKind::Decline,
            WsAnswerKind::Closed,
        ] {
            let evs = hear(&mut s, &ana, &answer(&ana, kind));
            assert!(
                matches!(&evs[..], [SocialEvent::WsAnswer { answer, .. }] if answer.kind == kind)
            );
        }
        for why in [WsWhy::Withdrawn, WsWhy::Declined, WsWhy::Expired] {
            let evs = hear(&mut s, &ana, &closed(&ana, why));
            assert!(
                matches!(&evs[..], [SocialEvent::WsClosed { closed, .. }] if closed.why == why)
            );
        }
        assert!(
            drops(&mut s, &eve, &answer(&eve, WsAnswerKind::Seen)),
            "a stranger's answer"
        );
        assert!(
            drops(&mut s, &eve, &closed(&eve, WsWhy::Withdrawn)),
            "a stranger's close"
        );
        assert!(
            drops(&mut s, &ana, &answer(&eve, WsAnswerKind::Seen)),
            "an answer Eve signed"
        );
        assert!(
            drops(&mut s, &ana, &closed(&bo, WsWhy::Withdrawn)),
            "a close Bo signed"
        );
        let body = format!(r#"{{"id":"{ID}","kind":"join_all","at":1}}"#);
        let answer = Signed::make(&ana, ANSWER_DOMAIN, body);
        assert!(
            drops(&mut s, &ana, &frame(SocialFrame::WsAnswer { answer })),
            "an unknown kind"
        );
        let body = format!(r#"{{"id":"{ID}","why":"moved","at":1}}"#);
        let closed = Signed::make(&ana, CLOSED_DOMAIN, body);
        assert!(
            drops(&mut s, &ana, &frame(SocialFrame::WsClosed { closed })),
            "an unknown reason"
        );
    }

    #[test]
    fn workspace_invite_frames_go_to_friends_only() {
        let (mut s, ana, bo) = bo_with_ana();
        let (cy, desk) = (who(3), who(4));
        let f = SocialFrame::WsInvite {
            invite: invite(&bo).sign(&bo),
        };
        assert_eq!(s.ws_send(ana.key(), &f), Ok(()), "control: to a friend");
        s.set_team(&team_with(&cy, &bo));
        assert!(
            s.ws_send(cy.key(), &f).is_err(),
            "a teammate who is not a friend"
        );
        own_computer(&mut s, &desk);
        assert!(
            s.ws_send(desk.key(), &f).is_err(),
            "one of this person's own computers"
        );
        let other = SocialFrame::PictureWant { hash: "h".into() };
        assert!(
            s.ws_send(ana.key(), &other).is_err(),
            "only the three frames"
        );
    }

    #[test]
    fn a_workspace_team_is_told_by_the_id_its_signed_first_entry_names() {
        let ana = who(1);
        let c = crate::consent::Consent::acknowledge(&ana, 1);
        let tid = new_workspace_team_id().unwrap();
        assert!(
            workspace_team_id_ok(&tid) && tid != new_workspace_team_id().unwrap(),
            "{tid}"
        );
        let ws = TeamLog::create(&ana, &c, &tid, "Studio", "ana", "Ana", 1).unwrap();
        assert!(is_workspace_team(
            TeamLog::from_entries(ws.entries()).unwrap().team()
        ));
        let team = TeamLog::create(&ana, &c, "team-0011", "Acme", "ana", "Ana", 1).unwrap();
        assert!(
            !is_workspace_team(team.team()),
            "control: a team is not a workspace"
        );
        let id = new_invite_id().unwrap();
        assert!(hex32(&id) && id != new_invite_id().unwrap());
    }

    /// A yes carries the enrollment of the machine that answers, signed by it; nothing else carries one.
    #[test]
    fn an_accept_carries_an_enrollment_its_sender_signed_and_nothing_else_carries_one() {
        let (mut s, ana, bo) = bo_with_ana();
        let enroll = |by: &Identity| TeamLog::request(by, TEAM, TeamOp::Leave, NOW);
        let answer = |kind, enroll: Option<Signed>| {
            let (id, at) = (ID.into(), NOW);
            let answer = WsAnswer {
                id,
                kind,
                at,
                enroll,
            }
            .sign(&ana);
            frame(SocialFrame::WsAnswer { answer })
        };
        let evs = hear(
            &mut s,
            &ana,
            &answer(WsAnswerKind::Accept, Some(enroll(&ana))),
        );
        let taken = |a: &WsAnswer| a.kind == WsAnswerKind::Accept && a.enroll.is_some();
        assert!(
            matches!(&evs[..], [SocialEvent::WsAnswer { answer, .. }] if taken(answer)),
            "{evs:?}"
        );
        let cases = [
            (
                "a yes with no enrollment",
                answer(WsAnswerKind::Accept, None),
            ),
            (
                "someone else's enrollment",
                answer(WsAnswerKind::Accept, Some(enroll(&bo))),
            ),
            (
                "an enrollment on a receipt",
                answer(WsAnswerKind::Seen, Some(enroll(&ana))),
            ),
        ];
        for (why, f) in cases {
            assert!(drops(&mut s, &ana, &f), "{why}");
        }
    }
}
