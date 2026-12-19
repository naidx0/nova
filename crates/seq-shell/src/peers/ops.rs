//! What each peer command does (docs/CORE-API.md, "Peer chats (v-next)" and "Friends, codes, invitations and
//! profiles"). Every input is checked before it reaches a session or the network; every answer is a view that holds
//! nothing secret (no code token, no key seed, no project path).
use super::devices::{shown, vet_work_folder};
use super::machine::{ChatMeta, Machine, RedeemTicket, Redeemed, R, WAITING_FULL};
use super::views;
use seq_peer::code::{Code, CodeKind};
use seq_peer::codes::{
    joiner_card, open_maker, Admission, CodeBookError, CodeSpec, JoinRequest, RedeemReply,
    RedeemStep, Target,
};
use seq_peer::consent::{Consent, RISK_NOTICE, RISK_NOTICE_VERSION};
use seq_peer::id::KeyId;
use seq_peer::prompt::RunSettings;
use seq_peer::roster::{Access, MemberOp, Roster};
use seq_peer::social::{ChatInvitation, DeviceKind, Friend, Profile, Status};
use seq_peer::team::{TeamLog, TeamRole};
use seq_peer::workspace::FetchConfig;
use seq_peer::{ChatSpec, HostSession, MemberSession, Policy};
use sequence_core::approval::Mode;
use sequence_core::group::{AgentOrigin, ChatMember};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The error the UI shows as "not connected yet" when the app has no peer network.
pub const NOT_CONNECTED: &str = "not connected yet";

fn key_of(s: &str) -> R<KeyId> {
    KeyId::from_hex(s).ok_or_else(|| "not a machine key".to_string())
}

/// A member id not taken in `roster`: the one asked for, else with the key's short form.
fn free_id(roster: &Roster, id: &str, key: &KeyId) -> String {
    let base = if views::valid_id(id) { id } else { "member" };
    if !roster.is_member_id(base) {
        return base.to_string();
    }
    let alt: String = format!("{base}-{}", key.short()).chars().take(64).collect();
    alt
}

/// The history items a query finds, best first: the count of distinct query words in the item's text (its `name`
/// for a shared file), then the newer `host_seq`. An empty query keeps the newest `limit`; one with no word to look for
/// (all short or stop words, 1241) finds nothing.
fn search_items(items: Vec<Value>, query: &str, limit: usize) -> Vec<Value> {
    let terms = sequence_core::memlayers::query_words(query);
    if terms.is_empty() && !query.trim().is_empty() {
        return vec![];
    }
    let mut scored: Vec<(usize, u64, Value)> = items
        .into_iter()
        .filter_map(|v| {
            let text = match v["kind"].as_str() {
                Some("artifact") => v["name"].as_str().unwrap_or_default(),
                _ => v["text"].as_str().unwrap_or_default(),
            };
            let lower = text.to_lowercase();
            let hits = terms.iter().filter(|t| lower.contains(t.as_str())).count();
            (hits > 0 || terms.is_empty()).then(|| (hits, v["host_seq"].as_u64().unwrap_or(0), v))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    scored.into_iter().take(limit).map(|(_, _, v)| v).collect()
}

fn status_of(s: &str) -> R<Status> {
    serde_json::from_value(json!(s)).map_err(|_| format!("not a status: {s}"))
}

/// The declared type of a picked file, from its extension: only the read-only kinds a chat takes (`blob.rs` checks
/// the list again before anything is announced).
fn file_mime(name: &str) -> Option<&'static str> {
    match name.rsplit('.').next()? {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "txt" => Some("text/plain"),
        "md" => Some("text/markdown"),
        "csv" => Some("text/csv"),
        "json" => Some("application/json"),
        "pdf" => Some("application/pdf"),
        _ => None,
    }
}

/// The access an admission gives: the chat's defaults with the permission mode the owner picked, if any (wave 18).
fn with_mode(roster: &Roster, mode: Option<Mode>) -> Option<Access> {
    mode.map(|m| Access {
        mode: Some(m),
        ..roster.defaults
    })
}

/// A code asked for before this computer reached its relay (the app asks again for a few seconds).
pub const RELAY_WAIT: &str = "Still reaching the relay. Try again in a moment.";

impl Machine {
    pub(crate) fn bind_guest(&self, s: &sequence_core::Store, chat: &str) -> R<()> {
        if let Some(j) = self.joined_session(chat).filter(|_| chat.starts_with("r:")) {
            s.bind_shared_room(chat, &j.host().to_hex(), None, &self.chat_meta_title(chat))
                .map_err(crate::e)?;
        }
        Ok(())
    }

    pub(crate) fn room_code(&self, id: &str, now: i64) -> bool {
        use seq_peer::codes::CodeState;
        let Some(c) = self.book.code(id) else {
            return false;
        };
        let Some(Target::Chat { chat_id, host, .. }) = &c.target else {
            return false;
        };
        c.expires_at > now
            && matches!(c.state, CodeState::Open | CodeState::Pending { .. })
            && *host == self.key()
            && sequence_core::rooms::shared_by(chat_id, &host.to_hex())
    }

    pub(crate) fn check_room_offer(&self, code: &Code) -> R<()> {
        let Some(Some(Target::Chat { chat_id, host, .. })) = self.offer_of(code) else {
            return Err("Preview a room invitation first.".into());
        };
        if self.offered_by(code) != Some(*host)
            || !sequence_core::rooms::shared_by(chat_id, &host.to_hex())
            || *host == self.key()
            || self.has_chat(chat_id)
            || self.room_joining(code)
        {
            return Err("This invitation is not available for a new room.".into());
        }
        Ok(())
    }

    fn consent_needed(&self) -> R<Consent> {
        self.consent
            .clone()
            .ok_or_else(|| "consent_needed".to_string())
    }

    // --------------------------------------------------------------------------------------------------------------
    // The risk notice.

    pub fn notice(&self) -> Value {
        json!({ "text": RISK_NOTICE, "version": RISK_NOTICE_VERSION, "given": self.consent })
    }

    /// The person said yes to the notice on this machine (signed by the machine key, kept in the store).
    pub fn acknowledge(&mut self, now: i64) -> R<Consent> {
        self.acknowledge_with(now, false)
    }

    /// A GitHub sign-in is the yes to the notice ([`Machine::acknowledge`]). When it is the first yes here, the notice
    /// that says this computer now links by the account waits to be read, kept in the same write as the yes
    /// ([`super::github_link::account_start_unread`]).
    pub fn acknowledge_by_account(&mut self, now: i64) -> R<Consent> {
        let first = self.consent.is_none();
        self.acknowledge_with(now, first)
    }

    fn acknowledge_with(&mut self, now: i64, tell: bool) -> R<Consent> {
        let c = Consent::acknowledge(&self.id, now);
        self.db.write(|t| {
            t.put("consent", &c)?;
            if tell {
                t.put(super::github_link::ACCOUNT_START, &true)?;
            }
            Ok(())
        })?;
        self.consent = Some(c.clone());
        self.go_online()?;
        for chat in self.joined_ids() {
            let c2 = c.clone();
            let _ = self.with_member(&chat, |s| s.set_consent(c2));
        }
        Ok(c)
    }

    // --------------------------------------------------------------------------------------------------------------
    // Codes.

    /// A friend code, or an invitation code into a chat or team this person may bring people into.
    pub fn create_invite(
        &mut self,
        kind: &str,
        into: Option<Value>,
        auto_accept: bool,
        expires_in_ms: Option<i64>,
        now: i64,
    ) -> R<Value> {
        self.create_invite_for(kind, into, auto_accept, expires_in_ms, 1, now)
    }

    /// [`Machine::create_invite`] for `uses` people (a friend code only; each is still asked or admitted on its own).
    pub fn create_invite_for(
        &mut self,
        kind: &str,
        into: Option<Value>,
        auto_accept: bool,
        expires_in_ms: Option<i64>,
        uses: u8,
        now: i64,
    ) -> R<Value> {
        self.consent_needed()?;
        let target = match (kind, into.filter(|v| !v.is_null())) {
            ("friend", None) => None,
            ("invitation", Some(v)) => Some(self.target_for(&v)?),
            ("friend" | "invitation", _) => return Err("bad_target".into()),
            _ => return Err(format!("not a kind of code: {kind}")),
        };
        let spec = match target {
            None => CodeSpec::friend(),
            Some(t) => CodeSpec::invitation(t),
        }
        .auto_accept(auto_accept)
        .uses(uses)
        .ttl(expires_in_ms.unwrap_or(seq_peer::codes::DEFAULT_TTL_MS));
        // With relays on, a code with no relay hint is found on the same network only (a person away
        // from home still needs it to work): it waits until this computer has reached its relay.
        let hint = self.net.relay_hint();
        if hint == 0 && self.net.relays_on() {
            return Err(RELAY_WAIT.into());
        }
        let (code, open) = self.book.create(spec, hint, now).map_err(|e| match e {
            CodeBookError::TooMany => "too_many".to_string(),
            CodeBookError::BadTarget => "bad_target".to_string(),
            other => format!("{other:?}"),
        })?;
        let v = json!({ "id": open.id, "code": code.display(), "link": code.link(), "kind": open.kind,
            "into": views::target(&open.target), "auto_accept": open.auto_accept, "expires_at": open.expires_at,
            "uses": open.uses });
        self.open_code(open.id.clone(), code);
        // Its entry (never the code) is stored now, so a crash right after still shows it closed by the restart.
        self.sync_codes(now);
        Ok(v)
    }

    /// Where an invitation code leads: a chat this person may bring people into, or a team this machine runs.
    fn target_for(&self, v: &Value) -> R<Target> {
        match v["into"].as_str() {
            Some("chat") => {
                let chat = v["chat_id"].as_str().unwrap_or_default();
                if let Some(s) = self.hosted(chat) {
                    let me = s.roster().person_by_key(&self.key());
                    if !me.is_some_and(|p| p.role != seq_peer::Role::Member) {
                        return Err("bad_target".into());
                    }
                    return Ok(Target::Chat {
                        chat_id: chat.into(),
                        title: s.roster().title.clone(),
                        host: self.key(),
                        host_addr: self.net.addr(),
                    });
                }
                if let Some(s) = self.joined_session(chat) {
                    let r = s.roster().ok_or("bad_target")?;
                    let me = r.person_by_key(&self.key());
                    if !me.is_some_and(|p| p.role != seq_peer::Role::Member) {
                        return Err("bad_target".into());
                    }
                    return Ok(Target::Chat {
                        chat_id: chat.into(),
                        title: r.title.clone(),
                        host: s.host(),
                        host_addr: None,
                    });
                }
                Err("bad_target".into())
            }
            // One of this person's other computers (17d): the code names this one; it lives 10 minutes and waits for a yes.
            // `kind` is the link asked for (544): absent means a computer; "remote" pairs a served client.
            Some("device") => Ok(Target::Device {
                name: v["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|n| views::plain_line(n, 80))
                    .map(String::from)
                    .unwrap_or_else(|| self.device_name()),
                kind: match &v["kind"] {
                    Value::Null => DeviceKind::Computer,
                    k => serde_json::from_value(k.clone()).map_err(|_| "bad_target")?,
                },
            }),
            Some("team") => {
                let tid = v["team_id"].as_str().unwrap_or_default();
                let role: TeamRole =
                    serde_json::from_value(v["role"].clone()).unwrap_or(TeamRole::Member);
                let log = self.teams.get(tid).ok_or("bad_target")?;
                // Until teams travel between machines (plan slice 12), only the team owner's machine enrolls people.
                if log.team().owner().map(|o| o.key) != Some(self.key()) || role == TeamRole::Owner
                {
                    return Err("bad_target".into());
                }
                Ok(Target::Team {
                    team_id: tid.into(),
                    name: log.team().name.clone(),
                    role,
                })
            }
            _ => Err("bad_target".into()),
        }
    }

    pub fn list_invites(&self) -> Value {
        let pending = self.book.pending().to_vec();
        let name_of = |k: &KeyId| {
            pending
                .iter()
                .find(|r| r.key == *k)
                .map(|r| r.name.clone())
                .or_else(|| {
                    self.social
                        .friends()
                        .iter()
                        .find(|f| f.key == *k)
                        .map(|f| f.name.clone())
                })
                .unwrap_or_else(|| k.short())
        };
        let mut list: Vec<Value> = self
            .book
            .codes()
            .iter()
            .rev()
            .map(|c| views::open_code(c, name_of))
            .collect();
        // Codes the last restart closed: the person makes a new one (nothing answers these any more).
        list.extend(self.restarted.iter().map(|c| c.view()));
        Value::Array(list)
    }

    /// Revoke an open code (`true`), or take a code the last restart closed off the list (`false`: it was not open).
    pub fn revoke_invite(&mut self, id: &str, now: i64) -> bool {
        let open = self.book.code(id).is_some_and(|c| {
            matches!(
                c.state,
                seq_peer::codes::CodeState::Open | seq_peer::codes::CodeState::Pending { .. }
            )
        });
        // A waiting guest needs one last answer. Keep only the refusing endpoint until expiry.
        let waiting_room =
            self.room_code(id, now) && self.book.pending().iter().any(|r| r.code == id);
        if open {
            self.book.revoke(id);
        }
        if !waiting_room {
            self.close_code(id);
        }
        if !self.dismiss_restarted(id, now) {
            self.sync_codes(now);
        }
        open
    }

    /// Open a code that locked after too many wrong tries (the maker's button). `false` when it was not locked.
    pub fn unlock_invite(&mut self, id: &str, now: i64) -> bool {
        let opened = self.book.unlock(id);
        if opened {
            self.sync_codes(now);
        }
        opened
    }

    /// The first step of using someone else's code. A typo is refused here, before anything goes on the network. A join
    /// goes only where this code's preview showed (805): without one, this is the preview and nothing joins.
    pub fn redeem_start(&mut self, raw: &str, join: bool, now: i64) -> R<Redeemed> {
        if raw.len() > 256 {
            return Ok(Redeemed::Done(
                json!({ "reply": "refused", "why": "length" }),
            ));
        }
        let code = match Code::parse(raw) {
            Ok(c) => c,
            Err(e) => return Ok(Redeemed::Done(json!({ "reply": "refused", "why": e }))),
        };
        // Using someone's code is using peer chats: the network starts now (not before a typo is ruled out).
        self.go_online()?;
        let Some(offer) = join.then(|| self.join_offer(&code)).flatten() else {
            let step = RedeemStep::peek(&code);
            let poll = self.net.redeem(&code, None, &step);
            return Ok(Redeemed::Again(RedeemTicket {
                code,
                join: false,
                step,
                poll,
            }));
        };
        // A join that could not wait for its yes would leave the maker's yes one-sided: refuse it before it goes, and
        // hold its slot until its answer comes back so two joins started together cannot both take the last (843).
        if !self.reserve_wait(&code, now) {
            return Ok(Redeemed::Done(
                json!({ "reply": "refused", "why": WAITING_FULL }),
            ));
        }
        let team = match (code.kind(), &offer) {
            (CodeKind::Invitation, Some(Target::Team { team_id, .. })) => Some(team_id.clone()),
            _ => None,
        };
        let enroll = match team {
            Some(tid) => {
                let consent = self.consent_needed()?;
                Some(
                    TeamLog::enroll_request(
                        &self.id,
                        &consent,
                        &tid,
                        &self.me.person_id,
                        &self.me.name,
                        &code.team_secret(),
                        now,
                    )
                    .map_err(|e| format!("{e:?}"))?,
                )
            }
            None => None,
        };
        // A device code: the other computer shows this computer's name, not the person's.
        let device = matches!(offer, Some(Target::Device { .. }));
        let name = if device {
            self.device_name()
        } else {
            self.me.name.clone()
        };
        let card = joiner_card(
            &self.id,
            &code,
            &self.me.person_id,
            &name,
            self.net.addr(),
            enroll,
            now,
        );
        let step = RedeemStep::join(&code, card);
        let poll = self.net.redeem(&code, None, &step);
        Ok(Redeemed::Again(RedeemTicket {
            code,
            join: true,
            step,
            poll,
        }))
    }

    /// The answer to a step arrived (or the network failed).
    pub fn redeem_finish(
        &mut self,
        t: RedeemTicket,
        r: Result<RedeemReply, String>,
        now: i64,
    ) -> R<Redeemed> {
        if t.join {
            self.unreserve_wait(&t.code);
        }
        let reply = r?;
        // An honest maker makes every device code wait for its person's yes (codes.rs): a yes to the join itself is
        // someone else holding the code, and says so (`someone_else`). A device's yes counts only on a waiting join's
        // retry (840).
        if matches!(
            &reply,
            RedeemReply::Accepted {
                target: Some(Target::Device { .. }),
                ..
            }
        ) {
            return Ok(Redeemed::Done(
                json!({ "reply": "refused", "why": "someone_else" }),
            ));
        }
        if let RedeemReply::Pending { request, maker } = &reply {
            // A maker card that does not check out, or is not the preview's, is refused below, and nothing waits on it.
            let previewed = self.offered_by(&t.code);
            if let Some((key, _)) =
                open_maker(&t.code, maker).filter(|(k, _)| t.join && previewed == Some(*k))
            {
                if !self.wait_for_yes(t.code.clone(), request.clone(), t.step.clone(), key, now) {
                    return Ok(Redeemed::Done(
                        json!({ "reply": "refused", "why": WAITING_FULL }),
                    ));
                }
            }
        }
        Ok(Redeemed::Done(self.on_reply(&t.code, t.join, reply, now)))
    }

    /// Redeem in one call as a person does: the preview, then with `join` a join of what it showed. `others` (the
    /// other machines of a test) are pumped while an answer is on its way. Tests only (841): it skips the person's yes.
    #[cfg(any(test, feature = "testing"))]
    pub fn redeem_blocking(
        &mut self,
        raw: &str,
        join: bool,
        now: i64,
        mut others: impl FnMut(),
    ) -> R<Value> {
        let shown = self.redeem_steps(raw, false, now, &mut others)?;
        if !join || shown.get("offer").is_none() {
            return Ok(shown);
        }
        self.redeem_steps(raw, true, now, &mut others)
    }

    #[cfg(any(test, feature = "testing"))]
    fn redeem_steps(
        &mut self,
        raw: &str,
        join: bool,
        now: i64,
        others: &mut impl FnMut(),
    ) -> R<Value> {
        let mut step = self.redeem_start(raw, join, now)?;
        for _ in 0..10_000 {
            match step {
                Redeemed::Done(v) => return Ok(v),
                Redeemed::Again(mut t) => match t.poll() {
                    Some(r) => step = self.redeem_finish(t, r, now)?,
                    None => {
                        others();
                        self.pump(now)?;
                        step = Redeemed::Again(t);
                    }
                },
            }
        }
        Err("no answer from the code's maker".into())
    }

    /// Act on the maker's answer, after checking it: the maker's card is signed and for this code, and what it leads
    /// to is a chat or team named in plain bounded words.
    pub(crate) fn on_reply(
        &mut self,
        code: &Code,
        join: bool,
        reply: RedeemReply,
        now: i64,
    ) -> Value {
        let refused = |why: &str| json!({ "reply": "refused", "why": why });
        match reply {
            RedeemReply::Offer {
                maker,
                kind,
                target,
                expires_at,
                auto_accept,
            } => {
                let Some((key, card)) = open_maker(code, &maker) else {
                    return refused("malformed");
                };
                if target.as_ref().is_some_and(|t| !views::target_ok(t))
                    || kind != code.kind()
                    || !self.remember_offer(code, key, target.clone(), expires_at)
                {
                    return refused("malformed");
                }
                let pair = matches!(target, Some(Target::Device { .. }))
                    .then(|| self.pair_number_with(&key));
                // Names the maker chose are shown as a card shows another machine's name.
                let mut into = views::target(&target);
                for k in ["name", "title"] {
                    if let Some(s) = into[k].as_str().map(shown) {
                        into[k] = json!(s);
                    }
                }
                json!({ "offer": { "maker": { "key": key, "name": views::clean_name(&card.name, &key.short(), 32), "fingerprint": key.fingerprint() },
                    "kind": kind, "target": into, "expires_at": expires_at,
                    "auto_accept": auto_accept, "pair_number": pair } })
            }
            RedeemReply::Accepted {
                maker,
                kind,
                target,
            } => {
                let Some((key, card)) = open_maker(code, &maker) else {
                    return refused("malformed");
                };
                // The maker and the target are the preview's: a maker cannot lead elsewhere once the person said yes.
                if !join
                    || target.as_ref().is_some_and(|t| !views::target_ok(t))
                    || kind != code.kind()
                    || key == self.key()
                    || self.offered_by(code) != Some(key)
                    || self.offer_of(code) != Some(&target)
                {
                    return refused("malformed");
                }
                if let Some(a) = card.addr.clone().filter(|a| a.valid()) {
                    self.learn_addr(key, a);
                }
                let r = match (&kind, &target) {
                    (CodeKind::Friend, None) => {
                        self.befriend(Friend {
                            key,
                            person_id: card.person_id.clone(),
                            name: views::clean_name(&card.name, &key.short(), 80),
                            since: now,
                            addr: card.addr.clone(),
                        });
                        Ok(())
                    }
                    (
                        CodeKind::Invitation,
                        Some(Target::Chat {
                            chat_id,
                            title,
                            host,
                            host_addr,
                        }),
                    ) => {
                        if let Some(a) = host_addr.clone().filter(|a| a.valid()) {
                            self.net.add_addr(*host, a);
                        }
                        self.join_chat(chat_id, title, *host, None)
                    }
                    (CodeKind::Invitation, Some(Target::Team { team_id, .. })) => {
                        self.expect_team(team_id, key);
                        Ok(())
                    }
                    (CodeKind::Invitation, Some(Target::Device { name, kind })) => {
                        self.hold_link(key, name, *kind == DeviceKind::Computer, now)
                    }
                    _ => Err("malformed".to_string()),
                };
                if let Err(e) = r {
                    return json!({ "reply": "refused", "why": "malformed", "detail": e });
                }
                let mut v =
                    json!({ "reply": "accepted", "kind": kind, "target": views::target(&target) });
                // A device links only after this person's yes too (840).
                if matches!(target, Some(Target::Device { .. })) {
                    v["confirm"] = json!(true);
                }
                v
            }
            RedeemReply::Pending { request, maker } => {
                if open_maker(code, &maker).is_none_or(|(k, _)| self.offered_by(code) != Some(k)) {
                    return refused("malformed");
                }
                json!({ "reply": "pending", "request": request })
            }
            RedeemReply::Refused { why } => json!({ "reply": "refused", "why": why }),
        }
    }

    fn befriend(&mut self, f: Friend) {
        let key = f.key;
        if let Some(a) = f.addr.clone().filter(|a| a.valid()) {
            self.net.add_addr(key, a);
        }
        if self.social.add_friend(f) {
            let friends = self.social.friends().to_vec();
            let _ = self.save("friends", &friends);
            self.sync_links();
            self.emit("peers://friend", json!({ "key": key, "added": true }));
        }
    }

    /// This machine becomes a member of a chat hosted elsewhere.
    pub(crate) fn join_chat(
        &mut self,
        chat_id: &str,
        title: &str,
        host: KeyId,
        project: Option<PathBuf>,
    ) -> R<()> {
        if chat_id.starts_with("r:") && !sequence_core::rooms::shared_by(chat_id, &host.to_hex()) {
            return Err("Wrong room host".into());
        }
        if !views::valid_id(chat_id) || !views::plain_line(title, 200) || host == self.key() {
            return Err("not a chat to join".into());
        }
        if self.joined_session(chat_id).is_some() || self.hosted(chat_id).is_some() {
            return Ok(());
        }
        let s = MemberSession::new(
            self.id.clone(),
            &self.me.person_id,
            &self.me.name,
            chat_id,
            host,
            None,
            Policy::default(),
        );
        let meta = ChatMeta {
            title: title.trim().into(),
            project: project.filter(|p| p.is_dir()),
            fetch: FetchConfig::default(),
        };
        self.insert_joined(s, meta)
    }

    /// The maker side of a code: the person said yes, or the code was auto-accept.
    pub(crate) fn admit(&mut self, a: Admission, now: i64) -> R<()> {
        self.admit_as(a, None, now)
    }

    /// [`Machine::admit`] with the permission mode the chat owner gives the person (wave 18; `None`: the chat's
    /// default, `ask` until the owner sets one).
    pub(crate) fn admit_as(&mut self, a: Admission, mode: Option<Mode>, now: i64) -> R<()> {
        if let Some(addr) = a.addr.clone().filter(|x| x.valid()) {
            self.learn_addr(a.key, addr);
        }
        match (&a.kind, &a.target) {
            (CodeKind::Friend, None) => {
                self.befriend(Friend {
                    key: a.key,
                    person_id: a.person_id.clone(),
                    name: views::clean_name(&a.name, &a.key.short(), 80),
                    since: now,
                    addr: a.addr.clone(),
                });
                Ok(())
            }
            (CodeKind::Invitation, Some(Target::Chat { chat_id, .. })) => {
                let chat = chat_id.clone();
                if let Some(s) = self.hosted(&chat) {
                    let id = free_id(s.roster(), &a.person_id, &a.key);
                    let op = MemberOp::Admit {
                        id,
                        name: views::clean_name(&a.name, &a.key.short(), 80),
                        key: a.key,
                        access: with_mode(s.roster(), mode),
                    };
                    self.with_host(&chat, |s, _| s.local_op(op, now))?
                        .map_err(refusal_text)?;
                    self.sync_links();
                    return Ok(());
                }
                if let Some(r) = self.joined_session(&chat).and_then(|s| s.roster()) {
                    let id = free_id(r, &a.person_id, &a.key);
                    // An admin's admission: the host refuses one that names a mode (only the chat owner decides it).
                    let op = MemberOp::Admit {
                        id,
                        name: views::clean_name(&a.name, &a.key.short(), 80),
                        key: a.key,
                        access: with_mode(r, mode),
                    };
                    self.with_member(&chat, |s| s.send_op(op, now))?
                        .map_err(member_refusal_text)?;
                    return Ok(());
                }
                Err("that chat is not on this machine any more".into())
            }
            (CodeKind::Invitation, Some(Target::Team { .. })) => self.enroll(a, now),
            (CodeKind::Invitation, Some(Target::Device { .. })) => {
                self.link_from_admission(&a, mode, now)
            }
            _ => Err("a code with no target".into()),
        }
    }

    fn code_join(&self, r: &JoinRequest) -> Value {
        let pair =
            matches!(r.target, Some(Target::Device { .. })).then(|| self.pair_number_with(&r.key));
        json!({ "source": "code", "request": r.id, "kind": r.kind, "target": views::target(&r.target),
            "key": r.key, "person_id": r.person_id, "name": views::clean_name(&r.name, &r.key.short(), 32), "fingerprint": r.fingerprint, "at": r.at,
            "was_removed": r.was_removed, "pair_number": pair })
    }

    pub(crate) fn code_join_view(&self, r: &JoinRequest) -> Value {
        self.code_join(r)
    }

    /// Requests waiting for this person: code redemptions, and joins on chats hosted here.
    pub fn pending_joins(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self
            .book
            .pending()
            .iter()
            .map(|r| self.code_join(r))
            .collect();
        for chat in self.hosted_ids() {
            let Some(s) = self.hosted(&chat) else {
                continue;
            };
            let asks: Vec<KeyId> = s.access_requests().iter().map(|a| a.key).collect();
            for (key, name, id) in s.join_requests() {
                if asks.contains(&key) {
                    // A team member's request for access is shown as that, not as a stranger knocking.
                    continue;
                }
                let mut v = json!({ "source": "chat", "chat_id": chat, "request": key.to_hex(), "key": key,
                    "id": id, "name": views::clean_name(&name, &key.short(), 32), "fingerprint": key.fingerprint(),
                    "via_invite": s.invited_joins().contains(&key) });
                // When it arrived (964); a request saved before times were kept has none, and shows no age.
                if let Some(at) = s.join_request_at(&key) {
                    v["at"] = json!(at);
                }
                out.push(v);
            }
        }
        out
    }

    /// One click on a waiting request.
    pub fn approve_join(&mut self, request: &str, yes: bool, now: i64) -> R<()> {
        self.approve_join_by_person(request, yes, None, now)
    }

    /// The person's own answer to an ask, as [`Machine::approve_join_as`]: a yes to an ask to link as one of their
    /// computers, said while this computer is not out, also answers the asker's removals made before it on the person's
    /// account list (`github_link`), which the account's own yeses never do. A yes to any other ask (a friend, a chat, a
    /// team, a server over SSH) answers none.
    pub fn approve_join_by_person(
        &mut self,
        request: &str,
        yes: bool,
        mode: Option<Mode>,
        now: i64,
    ) -> R<()> {
        let computer = |t: &Option<Target>| {
            matches!(
                t,
                Some(Target::Device {
                    kind: DeviceKind::Computer,
                    ..
                })
            )
        };
        // Asked before the link it makes, which ends this computer's own out state.
        let out = self.rejoin().is_some();
        let key = (self.book.pending().iter())
            .find(|r| r.id == request && computer(&r.target) && !out)
            .map(|r| r.key);
        self.approve_join_as(request, yes, mode, now)?;
        if let Some(k) = key.filter(|_| yes) {
            super::github_link::note_yes(self, k);
        }
        Ok(())
    }

    /// [`Machine::approve_join`] with the permission mode the chat owner gives the person let in (wave 18: Auto or
    /// Skip from the app; `None` is the chat's default, `ask` until the owner sets one). A friend code takes none.
    pub fn approve_join_as(
        &mut self,
        request: &str,
        yes: bool,
        mode: Option<Mode>,
        now: i64,
    ) -> R<()> {
        if let Some(r) = self.book.pending().iter().find(|r| r.id == request) {
            let room = r.target.as_ref().is_some_and(Target::is_shared_room);
            if room && !self.room_code(&r.code, now) {
                return Err("Expired room invitation".into());
            }
            if yes {
                self.refuse_device_yes(request, now)?;
                let a = if room {
                    self.book.pending_admission(request)
                } else {
                    self.book.approve(request, now)
                }
                .map_err(|e| format!("{e:?}"))?;
                let id = a.code.clone();
                self.admit_as(a, mode, now)?;
                if room {
                    self.book
                        .commit_approval(request, now)
                        .map_err(|e| format!("{e:?}"))?;
                }
                self.emit("peers://invite", json!({ "id": id, "state": "used" }));
            } else {
                self.book
                    .decline(request, now)
                    .map_err(|e| format!("{e:?}"))?;
            }
            return Ok(());
        }
        let key = key_of(request)?;
        for chat in self.hosted_ids() {
            let waiting = self
                .hosted(&chat)
                .is_some_and(|s| s.join_requests().iter().any(|(k, _, _)| *k == key));
            if !waiting {
                continue;
            }
            if yes {
                self.with_host(&chat, |s, _| {
                    let access = with_mode(s.roster(), mode);
                    s.admit_with(&key, access, now)
                })?
                .map_err(refusal_text)?;
            } else {
                self.with_host(&chat, |s, _| s.refuse_join(&key, now))?;
            }
            self.sync_links();
            return Ok(());
        }
        Err("no such request".into())
    }

    // --------------------------------------------------------------------------------------------------------------
    // Friends and the profile.

    fn person_view(
        &self,
        key: &KeyId,
        person_id: &str,
        name: &str,
        since: i64,
        team: Option<&str>,
    ) -> Value {
        let online = self.net.peers().iter().any(|p| p.key == *key);
        let profile = self.social.profile_of(key).cloned();
        let picture = self.social.picture_of(key).and_then(|b| {
            let ct = profile.as_ref()?.pfp.as_ref()?.content_type.clone();
            use base64::Engine as _;
            Some(format!(
                "data:{ct};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(b)
            ))
        });
        let role = team
            .and_then(|t| self.teams.get(t))
            .and_then(|l| l.team().role_of(key));
        json!({ "key": key, "person_id": person_id, "name": name, "since": since, "team_id": team,
            "fingerprint": key.fingerprint(), "online": online, "profile": profile, "picture": picture,
            "role": role })
    }

    pub fn list_friends(&self) -> Value {
        let friends: Vec<Value> = self
            .social
            .friends()
            .iter()
            .map(|f| self.person_view(&f.key, &f.person_id, &f.name, f.since, None))
            .collect();
        let teammates: Vec<Value> = self
            .social
            .teammates()
            .iter()
            .map(|t| self.person_view(&t.key, &t.person_id, &t.name, 0, Some(&t.team_id)))
            .collect();
        json!({ "friends": friends, "teammates": teammates })
    }

    /// Nothing more goes to them, their profile is forgotten here, and their machine is never let in automatically
    /// again.
    pub fn remove_friend(&mut self, key: &str) -> R<bool> {
        let k = key_of(key)?;
        let had = self.social.remove_friend(&k);
        if had {
            let friends = self.social.friends().to_vec();
            self.save("friends", &friends)?;
            self.book.note_removed(k);
            self.ws_forget(&k);
            self.sync_links();
            self.emit("peers://friend", json!({ "key": k, "added": false }));
        }
        Ok(had)
    }

    /// Name, status, activity and picture: shared with friends and teammates only, sealed.
    pub fn set_profile(
        &mut self,
        name: &str,
        status: &str,
        activity: Option<&str>,
        picture: Option<(String, Vec<u8>)>,
        now: i64,
    ) -> R<Profile> {
        self.write_profile(name, status, activity, picture, now, None)
    }

    fn write_profile(
        &mut self,
        name: &str,
        status: &str,
        activity: Option<&str>,
        picture: Option<(String, Vec<u8>)>,
        now: i64,
        fallback: Option<&str>,
    ) -> R<Profile> {
        if !views::plain_line(name, seq_peer::social::MAX_NAME_CHARS) {
            return Err("a name is one line of at most 80 characters".into());
        }
        let activity = activity.map(str::trim).filter(|a| !a.is_empty());
        let pfp = match &picture {
            Some((ct, bytes)) => {
                Some(seq_peer::social::pfp_for(ct, bytes).map_err(|e| format!("{e:?}"))?)
            }
            None => None,
        };
        let p = Profile {
            name: name.trim().into(),
            status: status_of(status)?,
            activity: activity.map(String::from),
            pfp,
            updated_at: now.max(self.social.profile().updated_at + 1),
            mailbox: self.social.profile().mailbox.clone(),
        };
        self.social
            .set_profile(p, picture.as_ref().map(|(_, b)| b.as_slice()))
            .map_err(|e| format!("{e:?}"))?;
        self.me.name = name.trim().into();
        let (pid, n) = (self.me.person_id.clone(), self.me.name.clone());
        self.book.set_name(&pid, &n);
        let me = self.me.clone();
        let profile = self.social.profile().clone();
        let pic = picture.as_ref().map(|(ct, b)| {
            use base64::Engine as _;
            (
                ct.clone(),
                base64::engine::general_purpose::STANDARD.encode(b),
            )
        });
        self.db.write(|t| {
            t.put("me", &me)?;
            t.put("profile", &profile)?;
            match fallback {
                Some(local) => t.put("desktop.fallback", &local)?,
                None => t.delete("desktop.fallback")?,
            }
            match &pic {
                Some(p) => t.put("picture", p),
                None => t.delete("picture"),
            }
        })?;
        self.picture = picture;
        Ok(profile)
    }

    /// The person's name alone (Settings, Profile): status, activity and picture stay as they are.
    pub fn set_name(&mut self, name: &str, now: i64) -> R<()> {
        self.rename(name, now, None)
    }

    // Store the original peer choice with the override, so a clear survives any number of renames and restarts.
    pub(super) fn desktop_name(
        &mut self,
        name: Option<&str>,
        copied_private: bool,
        now: i64,
    ) -> R<bool> {
        if name == Some(&self.me.name) {
            return Ok(false);
        }
        let local = self.db.get::<String>("desktop.fallback")?;
        // Older desktops overwrote the peer choice without saving it. Never capture that value on rename.
        let local = local.or_else(|| copied_private.then(|| "Me".to_owned()));
        match (name, local) {
            (Some(name), local) => {
                let fallback = local.unwrap_or_else(|| self.me.name.clone());
                self.rename(name, now, Some(&fallback))?;
            }
            (None, Some(local)) => self.rename(&local, now, None)?,
            (None, None) => return Ok(false),
        }
        Ok(true)
    }

    fn rename(&mut self, name: &str, now: i64, fallback: Option<&str>) -> R<()> {
        if self.me.name == name.trim()
            && fallback.is_none()
            && self.db.get::<String>("desktop.fallback")?.is_none()
        {
            return Ok(());
        }
        let p = self.social.profile().clone();
        let status = json!(p.status);
        let status = status.as_str().ok_or("not a status")?;
        let picture = self.picture.clone();
        self.write_profile(name, status, p.activity.as_deref(), picture, now, fallback)
            .map(drop)
    }

    pub fn set_status(&mut self, status: &str, activity: Option<&str>, now: i64) -> R<Value> {
        self.social
            .set_presence(
                status_of(status)?,
                activity.filter(|a| !a.trim().is_empty()),
                now,
            )
            .map_err(|e| format!("{e:?}"))?;
        let profile = self.social.profile().clone();
        self.save("profile", &profile)?;
        Ok(
            json!({ "status": profile.status, "activity": profile.activity, "at": profile.updated_at }),
        )
    }

    // --------------------------------------------------------------------------------------------------------------
    // Chats.

    /// Host a group chat on this machine (`peer_host`). `agents` are this person's agents in it (`(id, name,
    /// provider)`); they run with `mode` until the owner changes it. `project` stays on this machine.
    #[allow(clippy::too_many_arguments)]
    pub fn host_chat(
        &mut self,
        chat_id: &str,
        title: &str,
        project: Option<PathBuf>,
        agents: &[(String, String, String)],
        mode: Mode,
        team: Option<&str>,
        now: i64,
    ) -> R<Value> {
        let consent = self.consent_needed()?;
        if !views::valid_id(chat_id) || !views::plain_line(title, 200) {
            return Err("not a chat id or title".into());
        }
        if self.joined_session(chat_id).is_some() {
            return Err("this machine is a member of that chat, not its host".into());
        }
        if self.hosted(chat_id).is_none() {
            let mut spec = ChatSpec::new(chat_id, title.trim(), &self.me.person_id, &self.me.name);
            if let Some(tid) = team {
                let log = self.teams.get(tid).ok_or("no such team on this machine")?;
                let mine = log
                    .team()
                    .person_by_key(&self.key())
                    .map(|p| p.id.clone())
                    .ok_or("not in that team")?;
                spec =
                    ChatSpec::new(chat_id, title.trim(), &mine, &self.me.name).in_team(log.team());
            }
            let s = HostSession::open(self.id.clone(), &consent, spec, Policy::default(), now)
                .map_err(open_refusal)?;
            let meta = ChatMeta {
                title: title.trim().into(),
                project: project.clone().filter(|p| p.is_dir()),
                fetch: FetchConfig::default(),
            };
            self.insert_hosted(s, meta)?;
        } else if let Some(p) = project.filter(|p| p.is_dir()) {
            let mut meta = self.chat_meta(chat_id).cloned().unwrap_or_default();
            meta.project = Some(p);
            self.set_chat_meta(chat_id, meta);
            self.release_waiting(chat_id, now);
        }
        let me = self
            .hosted(chat_id)
            .and_then(|s| s.roster().person_by_key(&self.key()))
            .map(|p| p.id.clone())
            .unwrap_or_else(|| self.me.person_id.clone());
        for (id, name, provider) in agents {
            if !views::valid_id(id) || !views::plain_line(name, 80) || !views::valid_id(provider) {
                return Err(format!("not an agent: {id}"));
            }
            let present = self
                .hosted(chat_id)
                .is_some_and(|s| s.roster().agent(id).is_some());
            if present {
                continue;
            }
            let member =
                ChatMember::agent(id, name, provider, AgentOrigin::AddedBy { by: me.clone() });
            let op = MemberOp::AddAgent {
                member,
                attribution: None,
            };
            self.with_host(chat_id, |s, _| {
                s.local_op(op, now)?;
                let _ = s.set_agent_settings(
                    id,
                    RunSettings {
                        mode,
                        model: None,
                        effort: None,
                    },
                );
                Ok::<(), seq_peer::Denied>(())
            })?
            .map_err(refusal_text)?;
        }
        if let Some(tid) = team {
            // Teammates who may see the team's chats hear of this one at once.
            self.team_changed(tid);
        }
        self.persist()?;
        self.chat_status(chat_id)
    }

    /// Invite a friend or teammate: they are in the moment they accept (no second screening).
    pub fn invite_to_chat(&mut self, chat_id: &str, key: &str, now: i64) -> R<()> {
        self.invite_to_chat_as(chat_id, key, None, now)
    }

    /// [`Machine::invite_to_chat`] with the permission mode the chat owner gives them (wave 18: the add-person flow
    /// picks Auto or Skip). Only the chat owner may name one: from anyone else's machine the host refuses it.
    pub fn invite_to_chat_as(
        &mut self,
        chat_id: &str,
        key: &str,
        mode: Option<Mode>,
        now: i64,
    ) -> R<()> {
        let k = key_of(key)?;
        if !self.social.may_see(&k) {
            return Err(
                "only a friend or teammate can be invited directly: send an invitation code".into(),
            );
        }
        let (host, addr, title, roster) = if let Some(s) = self.hosted(chat_id) {
            (
                self.key(),
                self.net.addr(),
                s.roster().title.clone(),
                s.roster().clone(),
            )
        } else if let Some(s) = self.joined_session(chat_id) {
            let r = s.roster().ok_or("not welcomed in that chat yet")?.clone();
            (s.host(), None, r.title.clone(), r)
        } else {
            return Err(format!("chat {chat_id} is not on this machine"));
        };
        // In a team or shared-workspace chat, use the member's enrolled id from that team's chain first (a shared
        // workspace enrolls friends under their machine key hex rather than their friend card's `person_id`).
        let from_team = roster
            .team
            .as_deref()
            .and_then(|tid| self.teams.get(tid))
            .and_then(|l| l.team().person_by_key(&k))
            .map(|p| (p.id.clone(), p.name.clone()));
        let (person_id, name) = from_team
            .or_else(|| {
                self.social
                    .friends()
                    .iter()
                    .find(|f| f.key == k)
                    .map(|f| (f.person_id.clone(), f.name.clone()))
            })
            .or_else(|| {
                self.social
                    .teammates()
                    .iter()
                    .find(|t| t.key == k)
                    .map(|t| (t.person_id.clone(), t.name.clone()))
            })
            .ok_or("not a friend or teammate")?;
        let id = free_id(&roster, &person_id, &k);
        let op = MemberOp::AddKnown {
            id,
            name: name.clone(),
            key: k,
            access: with_mode(&roster, mode),
        };
        let me_in_chat = roster
            .person_by_key(&self.key())
            .map(|p| p.id.clone())
            .unwrap_or_else(|| self.me.person_id.clone());
        if host == self.key() {
            self.with_host(chat_id, |s, _| s.local_op(op, now))?
                .map_err(refusal_text)?;
        } else {
            self.with_member(chat_id, |s| s.send_op(op, now))?
                .map_err(member_refusal_text)?;
        }
        let inv = ChatInvitation {
            chat_id: chat_id.into(),
            title,
            host,
            host_addr: addr,
            by: me_in_chat,
            by_name: self.me.name.clone(),
            to: k,
            expires_at: now + seq_peer::host::INVITATION_TTL_MS,
            sender: None,
            at: None,
        };
        self.social.invite(&inv).map_err(String::from)?;
        self.sync_links();
        Ok(())
    }

    /// Answer an invitation: yes connects to the chat's host and is in at once.
    pub fn accept_invite(
        &mut self,
        chat_id: &str,
        yes: bool,
        project: Option<PathBuf>,
        _now: i64,
    ) -> R<Value> {
        let i = self
            .invitations
            .iter()
            .position(|i| i.chat_id == chat_id)
            .ok_or("no invitation into that chat")?;
        let inv = self.invitations.remove(i);
        self.social.take_invitation(chat_id);
        let list = self.invitations.clone();
        self.save("invitations", &list)?;
        if !yes {
            self.sync_links();
            return Ok(json!({ "ok": true }));
        }
        if let Some(a) = inv.host_addr.clone().filter(|a| a.valid()) {
            self.net.add_addr(inv.host, a);
        }
        self.join_chat(&inv.chat_id, &inv.title, inv.host, project)?;
        self.chat_status(chat_id)
    }

    /// Write in a chat: plain talk, an agent prompt, or a side thread (`kind`); without `kind`, a prompt when a
    /// mention is an agent.
    pub fn send(
        &mut self,
        chat_id: &str,
        text: &str,
        mentions: &[String],
        kind: Option<&Value>,
        now: i64,
    ) -> R<Value> {
        let kind_name = kind.and_then(|k| k["type"].as_str()).unwrap_or("auto");
        let with: Vec<String> = kind
            .and_then(|k| k["with"].as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if self.hosted(chat_id).is_some() {
            let r = self.with_host(chat_id, |s, sink| match kind_name {
                "channel" => s.local_channel(text, mentions, sink, now),
                "thread" => s.local_thread(text, &with, sink, now),
                "prompt" => {
                    if seq_peer::wire::MessageKind::for_mentions(Some(s.roster()), mentions)
                        != seq_peer::wire::MessageKind::Prompt
                    {
                        Err(seq_peer::wire::Refusal::NoAgent)
                    } else {
                        s.local_text(text, mentions, sink, now)
                    }
                }
                _ => s.local_text(text, mentions, sink, now),
            })?;
            return r.map(|h| json!({ "host_seq": h })).map_err(|e| {
                serde_json::to_value(e)
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            });
        }
        let r = self.with_member(chat_id, |s| match kind_name {
            "channel" => s.send_channel(text, mentions, now),
            "thread" => s.send_thread(text, &with, now),
            "prompt" => s.send_prompt(text, mentions, now),
            _ => s.send_text(text, mentions, now),
        })?;
        r.map(|seq| json!({ "seq": seq })).map_err(|e| {
            serde_json::to_value(e)
                .map(|v| v.to_string())
                .unwrap_or_default()
        })
    }

    /// [`Machine::send`] of an agent prompt that carries a signed [`seq_peer::PilotEnvelope`] (the mode, model, effort and
    /// folder of a remote run), sealed with this machine's key and bound to this chat and message. The same
    /// `{"host_seq"}`/`{"seq"}` answer.
    pub(crate) fn send_pilot(
        &mut self,
        chat_id: &str,
        text: &str,
        agents: &[String],
        envelope: seq_peer::PilotEnvelope,
        now: i64,
    ) -> R<Value> {
        let refused = |e: seq_peer::Refusal| {
            serde_json::to_value(e)
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        if self.hosted(chat_id).is_some() {
            let h = self
                .with_host(chat_id, |s, sink| {
                    s.local_pilot_prompt(text, agents, envelope, sink, now)
                })?
                .map_err(refused)?;
            return Ok(json!({ "host_seq": h }));
        }
        let seq = self
            .with_member(chat_id, |s| {
                s.send_pilot_prompt(text, agents, envelope, now)
            })?
            .map_err(refused)?;
        Ok(json!({ "seq": seq }))
    }

    /// A file the person picked for the chat (`peer_share`, ticket 280): read whole on this machine, never run, and
    /// announced with a signed frame like a message — the content hash in it is what the pull checks on the way out.
    /// The same `{"host_seq"}`/`{"seq"}` answer as `peer_send`.
    pub fn share_file(&mut self, chat_id: &str, path: &Path, now: i64) -> R<Value> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("that file has no name")?;
        let mime = file_mime(name).ok_or("that type of file cannot be shared")?;
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if self.hosted(chat_id).is_some() {
            let r = self.with_host(chat_id, |s, _| s.share(name, mime, &bytes, None, now))?;
            return r.map(|h| json!({ "host_seq": h })).map_err(|e| e.detail());
        }
        let r = self.with_member(chat_id, |s| s.share(name, mime, &bytes, None, now))?;
        r.map(|seq| json!({ "seq": seq })).map_err(|e| e.detail())
    }

    /// `emoji` on (`on`) or off the message at host log entry `target` (`peer_react`, ticket 214): a signed chat
    /// frame like a message, logged and replayed in order on every machine. A refusal names `bad_reaction` — a
    /// target that is not a kept message or an `emoji` that is not one.
    pub fn react(
        &mut self,
        chat_id: &str,
        target: u64,
        emoji: &str,
        on: bool,
        now: i64,
    ) -> R<Value> {
        let refusal = |e: seq_peer::Refusal| {
            serde_json::to_value(e)
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        if self.hosted(chat_id).is_some() {
            let h = self
                .with_host(chat_id, |s, sink| {
                    s.local_reaction(target, emoji, on, sink, now)
                })?
                .map_err(refusal)?;
            return Ok(json!({ "host_seq": h }));
        }
        let seq = self
            .with_member(chat_id, |s| s.send_reaction(target, emoji, on, now))?
            .map_err(refusal)?;
        Ok(json!({ "seq": seq }))
    }

    /// Change a chat's task board as this person. The host's order decides: on the host the answer is its log
    /// entry, on a member's machine the frame's number, and the change comes back as `peer://board` once ordered.
    pub fn board_op(&mut self, chat_id: &str, op: seq_peer::board::BoardOp, now: i64) -> R<Value> {
        if self.hosted(chat_id).is_some() {
            let host_seq = self
                .with_host(chat_id, |s, _| s.board_op(op, now))?
                .map_err(member_refusal_text)?;
            return Ok(json!({ "host_seq": host_seq }));
        }
        let seq = self
            .with_member(chat_id, |s| s.board_op(op, now))?
            .map_err(member_refusal_text)?;
        Ok(json!({ "seq": seq }))
    }

    /// A chat's task board as this machine has folded it from the chat's log: its items in the order they were added.
    pub fn board(&self, chat_id: &str) -> R<Value> {
        Ok(json!(self.board_of(chat_id)?.items))
    }

    fn board_of(&self, chat_id: &str) -> R<&seq_peer::board::Board> {
        self.hosted(chat_id)
            .map(|s| s.board())
            .or_else(|| self.joined_session(chat_id).map(|s| s.board()))
            .ok_or_else(|| format!("chat {chat_id} is not on this machine"))
    }

    /// An agent's `team` tool, for the chat its turn's store thread belongs to. A change is this person's, as from
    /// the app; a claim is the agent's own, and it lets go of or finishes only a task it holds itself, never one
    /// its person holds. On a member's machine the second value is the host's answer to wait for.
    pub fn team_call(
        &mut self,
        thread: i64,
        a: &seq_mcp::TeamArgs,
        now: i64,
    ) -> R<(Value, Option<tokio::sync::oneshot::Receiver<R<()>>>)> {
        use seq_peer::board::BoardOp;
        let (chat, agent) = self.chat_agent_of(thread)?.ok_or(seq_mcp::TEAM_REFUSED)?;
        let id = || {
            a.id.clone()
                .filter(|i| !i.is_empty())
                .ok_or("id is required")
        };
        let op = match a.action.trim() {
            "who" => {
                let (mut people, mut agents) = (vec![], vec![]);
                for m in self.members(&chat)? {
                    if m["kind"] == "person" {
                        people.push(
                            json!({ "id": m["id"], "name": m["name"], "online": m["online"] }),
                        );
                    } else {
                        agents.push(json!({ "id": m["id"], "name": m["name"], "owner": m["owner"], "role": m["pilot"]["role"] }));
                    }
                }
                return Ok((
                    json!({ "you": agent, "people": people, "agents": agents }),
                    None,
                ));
            }
            "board" => return Ok((self.board(&chat)?, None)),
            "add" => BoardOp::Add {
                id: id()?,
                title: a.title.clone().unwrap_or_default(),
                blocked_by: a.blocked_by.clone(),
            },
            "claim" => BoardOp::Claim {
                id: id()?,
                agent: Some(agent),
            },
            act @ ("release" | "done") => {
                let id = id()?;
                let held = self
                    .board_of(&chat)?
                    .item(&id)
                    .and_then(|i| i.claim.as_ref());
                if held.and_then(|c| c.agent.as_deref()) != Some(agent.as_str()) {
                    return Err("you do not hold this task: claim it first".into());
                }
                if act == "done" {
                    BoardOp::Done { id }
                } else {
                    BoardOp::Release { id }
                }
            }
            "handoff" => {
                let (to, body) = (
                    a.to.as_deref().unwrap_or_default().trim(),
                    a.body.as_deref().unwrap_or_default().trim(),
                );
                if to.is_empty() || body.is_empty() {
                    return Err("a handoff needs to (an agent's id from who) and body".into());
                }
                let agents = self.members(&chat)?;
                if to == agent || !agents.iter().any(|m| m["kind"] == "agent" && m["id"] == to) {
                    return Err("hand work to another agent of this chat: who lists them".into());
                }
                let seq = self.agent_handoff(&chat, &agent, to, body, now)?;
                return Ok(self.host_wait(chat, seq));
            }
            _ => {
                return Err(
                    "action must be who, board, add, claim, release, done or handoff".into(),
                )
            }
        };
        let seq = self.board_op(&chat, op, now)?["seq"].as_u64();
        Ok(self.host_wait(chat, seq))
    }

    /// The tool's answer to a change: at once on the host, after the host's receipt for frame `seq` on a member.
    fn host_wait(
        &mut self,
        chat: String,
        seq: Option<u64>,
    ) -> (Value, Option<tokio::sync::oneshot::Receiver<R<()>>>) {
        let wait = seq.map(|seq| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.waits.retain(|_, w| !w.is_closed());
            self.waits.insert((chat, seq), tx);
            rx
        });
        (json!({ "ok": true }), wait)
    }

    /// A membership change: applied here when this machine hosts the chat, else asked of its host.
    pub fn member_op(&mut self, chat_id: &str, op: MemberOp, now: i64) -> R<Value> {
        if matches!(op, MemberOp::OnBehalf { .. } | MemberOp::Join { .. }) {
            return Err(refusal_text(seq_peer::Denied::BadRequest));
        }
        if self.hosted(chat_id).is_some() {
            let changes = self
                .with_host(chat_id, |s, _| s.local_op(op, now))?
                .map_err(refusal_text)?;
            self.sync_links();
            return Ok(json!(changes));
        }
        let seq = self
            .with_member(chat_id, |s| s.send_op(op, now))?
            .map_err(member_refusal_text)?;
        Ok(json!({ "seq": seq }))
    }

    /// Delete a chat from this machine's list (the sidebar's Delete): the host ends it for everyone (`Delete`), a member
    /// leaves it (`Leave`); either way it is forgotten here and lists no more.
    pub fn delete_chat(&mut self, chat_id: &str, now: i64) -> R<Value> {
        if self.hosted(chat_id).is_some() {
            self.with_host(chat_id, |s, _| s.local_op(MemberOp::Delete, now))?
                .map_err(refusal_text)?;
        } else if self.joined_session(chat_id).is_some() {
            // Gone from this machine either way: a host that is away hears the leave when it next can, or not at all.
            if self
                .with_member(chat_id, |s| s.send_op(MemberOp::Leave, now))
                .is_ok()
            {
                // Sent before the chat's link is dropped with it below.
                let _ = self.pump(now);
            }
        }
        self.forget_chat(chat_id)?;
        Ok(json!({ "deleted": chat_id }))
    }

    /// Share one of this person's Pilots into a chat: an agent member that bills this person and carries the Pilot's
    /// card. Its id is the Pilot's id and this person's, so two people's Pilots of one name stay two members.
    pub fn share_pilot(
        &mut self,
        chat_id: &str,
        t: &sequence_core::teammates::Teammate,
        now: i64,
    ) -> R<Value> {
        let hosted = self.hosted(chat_id).map(|s| s.roster());
        let roster = hosted
            .or_else(|| self.joined_session(chat_id).and_then(|s| s.roster()))
            .ok_or_else(|| format!("chat {chat_id} is not on this machine"))?;
        let me = roster
            .person_by_key(&self.key())
            .map(|p| p.id.clone())
            .ok_or("not in that chat")?;
        let origin = match hosted {
            Some(_) => AgentOrigin::AddedBy { by: me.clone() },
            None => AgentOrigin::LocalOf { owner: me.clone() },
        };
        let member = ChatMember {
            pilot: Some(sequence_core::group::PilotCard {
                id: t.id.clone(),
                role: t.role.trim().chars().take(120).collect(),
                color: t.color.clone(),
            }),
            ..ChatMember::agent(&format!("{}-{me}", t.id), &t.name, &t.agent, origin)
        };
        let op = MemberOp::AddAgent {
            member,
            attribution: None,
        };
        self.member_op(chat_id, op, now)
    }

    /// The owner answers a team member's request for access (one click).
    pub fn resolve_request(
        &mut self,
        chat_id: &str,
        request: u64,
        accept: bool,
        now: i64,
    ) -> R<Value> {
        self.resolve_request_as(chat_id, request, accept, None, now)
    }

    /// [`Machine::resolve_request`] with the permission mode the owner gives the person let in (wave 18).
    pub fn resolve_request_as(
        &mut self,
        chat_id: &str,
        request: u64,
        accept: bool,
        mode: Option<Mode>,
        now: i64,
    ) -> R<Value> {
        let changes = self
            .with_host(chat_id, |s, _| {
                let access = with_mode(s.roster(), mode);
                s.resolve_request_with(request, accept, access, now)
            })?
            .map_err(|d| {
                serde_json::to_value(d)
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            })?;
        self.sync_links();
        Ok(json!(changes))
    }

    /// Requests for access waiting for this person (chats hosted here).
    pub fn access_requests(&self) -> Vec<Value> {
        let mut out = vec![];
        for chat in self.hosted_ids() {
            let Some(s) = self.hosted(&chat) else {
                continue;
            };
            for a in s.access_requests() {
                out.push(json!({ "chat_id": chat, "title": s.roster().title, "request": a.request.to_string(),
                    "id": a.id, "name": a.name, "team_role": a.team_role, "at": a.at }));
            }
        }
        out
    }

    pub fn chat_status(&self, chat_id: &str) -> R<Value> {
        let peers = self.net.peers();
        let connected: Vec<KeyId> = peers.iter().map(|p| p.key).collect();
        if let Some(s) = self.hosted(chat_id) {
            let online: Vec<&str> = s
                .roster()
                .people
                .iter()
                .filter(|p| connected.contains(&p.key))
                .map(|p| p.id.as_str())
                .collect();
            let state = match s.state() {
                seq_peer::HostState::Active => Value::Null,
                seq_peer::HostState::Retired { host } => {
                    json!({ "why": "host_moved", "host": host })
                }
                seq_peer::HostState::Deleted => json!({ "why": "deleted" }),
            };
            return Ok(json!({ "chat_id": chat_id, "role": "host",
                "title": self.link_chat_title(chat_id).unwrap_or_else(|| s.roster().title.clone()),
                "link": self.link_name(), "host_key": self.key(), "fingerprint": self.key().fingerprint(),
                "online": online, "held": s.held().len(), "ended": state,
                "move_waiting": self.move_waiting(chat_id),
                "needs_folder": self.needs_folder(chat_id),
                "waiting_for_folder": self.waiting_for_folder(chat_id).len() }));
        }
        if let Some(s) = self.joined_session(chat_id) {
            let link = if s.ended().is_some() {
                "offline"
            } else if connected.contains(&s.host()) && s.roster().is_some() {
                "online"
            } else {
                "connecting"
            };
            let title = (self.link_chat_title(chat_id))
                .or_else(|| s.roster().map(|r| r.title.clone()))
                .or_else(|| self.chat_meta(chat_id).map(|m| m.title.clone()));
            return Ok(
                json!({ "chat_id": chat_id, "role": "member", "title": title, "link": link,
                "host_key": s.host(), "fingerprint": s.host().fingerprint(), "online": [],
                "rung": peers.iter().find(|p| p.key == s.host()).and_then(|p| p.rung),
                "held": s.held().len(), "ended": s.ended(),
                "needs_folder": self.needs_folder(chat_id),
                "waiting_for_folder": self.waiting_for_folder(chat_id).len() }),
            );
        }
        Err(format!("chat {chat_id} is not on this machine"))
    }

    pub fn members(&self, chat_id: &str) -> R<Vec<Value>> {
        let roster = self
            .hosted(chat_id)
            .map(|s| s.roster().clone())
            .or_else(|| {
                self.joined_session(chat_id)
                    .and_then(|s| s.roster().cloned())
            })
            .ok_or_else(|| format!("chat {chat_id} is not on this machine"))?;
        let peers = self.net.peers();
        let connected: Vec<KeyId> = peers.iter().map(|p| p.key).collect();
        // `mode`: the permission mode the person's prompts run with on the owner's agents (wave 18), as the chat owner
        // set it (`mode_set` false: none set, so the fallback `ask`). The owner's own entry has none.
        // `guest`: someone this person does not trust (not a friend, teammate or own computer, in a chat that is not a
        // team's): their prompts to this machine's agents wait for this person (Nov 24).
        let trusted = self.trusted_keys();
        let guest = |k: &KeyId| *k != self.key() && roster.team.is_none() && !trusted.contains(k);
        let mut out: Vec<Value> = roster
            .people
            .iter()
            .map(|p| {
                let owner = p.role == seq_peer::Role::Owner;
                // `earlier`: keys the person's chat moved away from. One of them this computer's: the chat moved from
                // here to another computer of this person's, so the person is still the one here.
                let earlier: Vec<KeyId> = p.earlier.iter().map(|e| e.key).collect();
                let me = p.key == self.key() || earlier.contains(&self.key());
                json!({ "id": p.id, "kind": "person", "name": p.name, "role": p.role, "key": p.key,
                "earlier": earlier,
                "fingerprint": p.key.fingerprint(), "online": p.key == self.key() || connected.contains(&p.key),
                "rung": peers.iter().find(|x| x.key == p.key).and_then(|x| x.rung),
                "access": p.access, "mode": (!owner).then(|| roster.mode_of(&p.id)),
                "mode_set": p.access.mode.is_some(), "me": me, "guest": guest(&p.key),
                "tier": self.tiers.get(&p.key) })
            })
            .collect();
        // Agents grouped by owner (the chat owner's first); `owner_chip` says when the chat shows whose it is (its
        // owner is not the chat's owner, or another agent runs the same provider).
        for a in roster.agents_by_owner() {
            let owner = roster.agent_owner(&a.id);
            out.push(
                json!({ "id": a.id, "kind": "agent", "name": a.name, "agent": a.agent,
                "origin": a.origin, "billed_to": roster.billing(&a.id).person(),
                "owner": owner.map(|p| p.id.as_str()), "owner_name": owner.map(|p| p.name.as_str()),
                "owner_chip": roster.shows_owner(&a.id), "pilot": a.pilot }),
            );
        }
        Ok(out)
    }

    /// Friends and teammates invited into a chat hosted here and not in yet, oldest first: who, who invited them,
    /// when, and when the invitation lapses (a lapsed one is not listed). A member's machine is not told of them, so
    /// its list is empty.
    pub fn invited(&self, chat_id: &str, now: i64) -> R<Vec<Value>> {
        if let Some(s) = self.hosted(chat_id) {
            return Ok(s
                .invitations()
                .iter()
                .filter(|i| i.expires_at > now)
                .map(|i| {
                    json!({ "id": i.id, "name": i.name, "key": i.key,
                    "fingerprint": i.key.fingerprint(), "by": i.by, "at": i.at,
                    "expires_at": i.expires_at })
                })
                .collect());
        }
        if self.joined_session(chat_id).is_some() {
            return Ok(vec![]);
        }
        Err(format!("chat {chat_id} is not on this machine"))
    }

    /// Take an invitation back before it is accepted, on the machine that hosts the chat: true when one was waiting.
    /// The person's yes after this is not let in.
    pub fn cancel_invite(&mut self, chat_id: &str, key: &str) -> R<bool> {
        let k = key_of(key)?;
        if self.hosted(chat_id).is_none() {
            return Err(if self.joined_session(chat_id).is_some() {
                "only the computer that hosts the chat can take an invitation back".into()
            } else {
                format!("chat {chat_id} is not on this machine")
            });
        }
        let gone = self.with_host(chat_id, |s, _| s.cancel_invitation(&k))?;
        self.sync_links();
        self.persist()?;
        Ok(gone)
    }

    /// The owner's override of one person's tier on this machine (Settings, People; Nov 24): `allow` lets a guest's
    /// prompts run at once, `hold` makes a friend's wait, `refuse` turns them away, `None` goes back to their tier. It
    /// wins in every chat here (`Policy.per_member`). Local policy only: nothing goes on the wire.
    pub fn set_tier(&mut self, key: &str, tier: Option<seq_peer::Inbound>) -> R<Value> {
        let k = key_of(key)?;
        if k == self.key() {
            return Err("your own prompts always run here".into());
        }
        match tier {
            Some(v) => self.tiers.insert(k, v),
            None => self.tiers.remove(&k),
        };
        let list: Vec<_> = self.tiers.iter().map(|(k, v)| (*k, *v)).collect();
        self.save("tiers", &list)?;
        self.apply_tiers(Some(&k));
        self.persist()?;
        Ok(json!({ "key": k, "tier": tier }))
    }

    /// Every tier override on this machine: `{ key, tier }[]`.
    pub fn tiers(&self) -> Value {
        json!(self
            .tiers
            .iter()
            .map(|(k, v)| json!({ "key": k, "tier": v }))
            .collect::<Vec<_>>())
    }

    /// The chat owner sets a person's permission mode from the roster (wave 18): their next prompt runs with it (a held
    /// one, with the mode at its release). Only on the owner's machine: nobody else decides it.
    pub fn set_mode(&mut self, chat_id: &str, member_id: &str, mode: Mode, now: i64) -> R<Value> {
        if self.hosted(chat_id).is_none() {
            return Err(if self.joined_session(chat_id).is_some() {
                "only the chat's owner sets a person's permission mode".into()
            } else {
                format!("chat {chat_id} is not on this machine")
            });
        }
        let changes = self
            .with_host(chat_id, |s, _| {
                let history = s
                    .roster()
                    .person(member_id)
                    .map(|p| p.access.history)
                    .ok_or(seq_peer::Denied::UnknownMember)?;
                s.local_op(
                    MemberOp::SetAccess {
                        member_id: member_id.into(),
                        access: Access {
                            history,
                            mode: Some(mode),
                        },
                    },
                    now,
                )
            })?
            .map_err(refusal_text)?;
        Ok(json!(changes))
    }

    /// Write on the thread under an approval waiting in the chat (wave 18): "why I need this", or an answer. Talk
    /// only: nothing here or on any machine answers the approval from it; the decider's own click in their app does.
    pub fn approval_note(
        &mut self,
        chat_id: &str,
        run: &str,
        id: &str,
        text: &str,
        now: i64,
    ) -> R<Value> {
        let refusal = |e: seq_peer::Refusal| {
            serde_json::to_value(e)
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        if self.hosted(chat_id).is_some() {
            let h = self
                .with_host(chat_id, |s, _| s.local_approval_note(run, id, text, now))?
                .map_err(refusal)?;
            return Ok(json!({ "host_seq": h }));
        }
        let seq = self
            .with_member(chat_id, |s| s.send_approval_note(run, id, text, now))?
            .map_err(refusal)?;
        Ok(json!({ "seq": seq }))
    }

    /// Approvals waiting in a chat's runs, each with its thread (names from the roster), oldest first.
    pub fn approvals(&self, chat_id: &str) -> R<Vec<Value>> {
        let (open, roster) = if let Some(s) = self.hosted(chat_id) {
            (s.open_approvals().to_vec(), Some(s.roster()))
        } else if let Some(s) = self.joined_session(chat_id) {
            (s.open_approvals().to_vec(), s.roster())
        } else {
            return Err(format!("chat {chat_id} is not on this machine"));
        };
        let name = |id: &str| {
            roster
                .and_then(|r| r.person(id))
                .map(|p| p.name.clone())
                .unwrap_or_else(|| id.to_string())
        };
        Ok(open
            .iter()
            .map(|a| {
                let notes: Vec<Value> = a
                    .notes
                    .iter()
                    .map(|n| json!({ "host_seq": n.host_seq, "from": n.from, "from_name": name(&n.from), "text": n.text }))
                    .collect();
                json!({ "run": a.run, "id": a.id, "agent": a.agent, "notes": notes })
            })
            .collect())
    }

    pub fn messages(&self, chat_id: &str, limit: i64) -> R<Vec<Value>> {
        if self.chat_meta(chat_id).is_none() {
            return Err(format!("chat {chat_id} is not on this machine"));
        }
        self.history(chat_id, limit)
    }

    /// Search the chat's kept history (`peer_search`): the items `peer_messages` serves — only what this machine
    /// may see is stored, so a side thread's entries can never come back to anyone else — best match first.
    pub fn search(&self, chat_id: &str, query: &str, limit: i64) -> R<Vec<Value>> {
        if self.chat_meta(chat_id).is_none() {
            return Err(format!("chat {chat_id} is not on this machine"));
        }
        Ok(search_items(
            self.history(chat_id, super::store::HISTORY_KEEP)?,
            query,
            limit.max(1) as usize,
        ))
    }

    /// What this machine's agent runs with when anyone in the chat prompts it (sets it when given).
    pub fn agent_settings(
        &mut self,
        chat_id: &str,
        agent: &str,
        settings: Option<RunSettings>,
    ) -> R<RunSettings> {
        if self.hosted(chat_id).is_some() {
            return self.with_host(chat_id, |s, _| {
                if let Some(x) = settings {
                    s.set_agent_settings(agent, x)
                        .map_err(|e| format!("{e:?}"))?;
                }
                Ok(s.agent_settings(agent))
            })?;
        }
        self.with_member(chat_id, |s| {
            if let Some(x) = settings {
                s.set_agent_settings(agent, x)
                    .map_err(|e| format!("{e:?}"))?;
            }
            Ok(s.agent_settings(agent))
        })?
    }

    /// This machine's folder for a chat (it stays here; peers see only its name) and the read-only fetch timer.
    pub fn chat_settings(
        &mut self,
        chat_id: &str,
        project: Option<Option<PathBuf>>,
        fetch: Option<FetchConfig>,
    ) -> R<Value> {
        self.chat_settings_at(chat_id, project, fetch, crate::peers::commands::now_ms())
    }

    pub(crate) fn chat_settings_at(
        &mut self,
        chat_id: &str,
        project: Option<Option<PathBuf>>,
        fetch: Option<FetchConfig>,
        now: i64,
    ) -> R<Value> {
        let mut meta = self
            .chat_meta(chat_id)
            .cloned()
            .ok_or_else(|| format!("chat {chat_id} is not on this machine"))?;
        let picked = matches!(project, Some(Some(_)));
        if let Some(p) = project {
            // A link's chat folder is that link's work folder: vetted as the Devices row vets it (609).
            let p = match p {
                Some(p) if self.device_of_chat(chat_id).is_some() => {
                    Some(vet_work_folder(&p, self.home.as_deref())?)
                }
                p => p,
            };
            if p.as_ref().is_some_and(|p| !p.is_dir()) {
                return Err("not a folder".into());
            }
            meta.project = p;
        }
        if let Some(f) = fetch {
            meta.fetch = f;
        }
        self.set_chat_meta(chat_id, meta.clone());
        self.persist()?;
        // A folder picked here starts what waited only for it (the policy's holds still wait for a yes).
        let released = if picked {
            self.release_waiting(chat_id, now)
        } else {
            0
        };
        self.persist()?;
        Ok(
            json!({ "project": meta.display(), "has_folder": meta.project.is_some(),
            "fetch": meta.fetch, "needs_folder": self.needs_folder(chat_id),
            "waiting": self.waiting_for_folder(chat_id).len(), "released": released }),
        )
    }

    /// The person picked this machine's folder for a chat that needed one (`peer_chat_set_folder`): it is kept here
    /// (peers see only its name) and every prompt that waited only for it starts now.
    pub fn set_folder(&mut self, chat_id: &str, folder: PathBuf, now: i64) -> R<Value> {
        if !folder.is_dir() {
            return Err("not a folder".into());
        }
        self.chat_settings_at(chat_id, Some(Some(folder)), None, now)
    }

    pub fn held(&self, chat_id: &str) -> R<Value> {
        if let Some(s) = self.hosted(chat_id) {
            return Ok(json!(s.held()));
        }
        let s = self
            .joined_session(chat_id)
            .ok_or_else(|| format!("chat {chat_id} is not on this machine"))?;
        Ok(json!(s
            .held()
            .iter()
            .map(|(id, p)| json!({ "id": id, "prompt": p }))
            .collect::<Vec<_>>()))
    }

    /// Run a held prompt on this machine's plan now (`release`), or decline it.
    pub fn answer_held(&mut self, chat_id: &str, held: u64, run: bool, now: i64) -> R<bool> {
        if self.hosted(chat_id).is_some() {
            return self.with_host(chat_id, |s, sink| {
                if run {
                    s.release(held, sink, now).map(|_| true)
                } else {
                    Ok(s.dismiss(held, now))
                }
            })?;
        }
        if run {
            self.release_member(chat_id, held)?;
            return Ok(true);
        }
        self.with_member(chat_id, |s| s.dismiss(held))
    }
}

/// A peer refusal as a person reads it in a toast: one short sentence, never the enum's Debug word (932).
pub(crate) fn refusal_text(d: seq_peer::Denied) -> String {
    use seq_peer::Denied::*;
    match d {
        NotAMember => "You are not a member of this chat.",
        ChatDeleted => "This chat was deleted.",
        Forbidden => "You do not have permission to do that.",
        OwnerIsPermanent => "The chat's owner cannot be removed or leave.",
        UnknownMember => "That person is not in this chat.",
        NotAPerson => "That works only for a person, not an agent.",
        AlreadyMember => "They are already in this chat.",
        BadInvite => "That invitation is not valid.",
        InviteExpired => "That invitation has expired.",
        InviteUsed => "That invitation was already used.",
        WrongPayer => "An agent can only bill the person who adds it.",
        BadRequest => "That request could not be accepted.",
        NotATeamMember => "You are not in this chat's team.",
        TeamDeleted => "This chat's team was deleted.",
        SelfAdd => "Ask the chat's owner to add you.",
        BadAttribution => "That join could not be verified.",
        TooManyKeys => "This chat has had too many different people. Start a new chat to add more.",
    }
    .into()
}

/// A member-side refusal (this machine's own check, before the host sees the frame) as a person reads it: the same
/// voice as [`refusal_text`], never the enum's Debug word or its wire word (820).
pub(crate) type HostWait = tokio::sync::oneshot::Sender<R<()>>;

pub(crate) fn member_refusal_text(r: seq_peer::Refusal) -> String {
    use seq_peer::Refusal::*;
    match r {
        Denied { denied } => return refusal_text(denied),
        NotAMember => "You are not a member of this chat.",
        BadSender => "This device cannot send as that member.",
        Gap { .. } => "Some messages went out of order. Try again.",
        TooLarge => {
            "That is too large, or too much is waiting to send. Shorten it or try again shortly."
        }
        ChatDeleted => "This chat was deleted.",
        HostMoved { .. } => "This chat moved to its new owner's computer.",
        Unsupported => "That cannot be sent in this chat.",
        Blob { .. } => "That file could not be sent. Check its size and type.",
        NoConsent => "Read and accept the shared chat notice first.",
        HostSettings => "Only the chat's owner sets the mode, model and effort.",
        Board { denied } => {
            use seq_peer::board::BoardDenied as B;
            match denied {
                B::Bad => {
                    "A task needs a short title, and can only wait for tasks already on the board."
                }
                B::Full => "The board is full.",
                B::Exists => "A task with that id is already on the board.",
                B::Unknown => "That task is not on the board.",
                B::Taken => "Someone else holds that task.",
                B::Blocked => "That task waits for another one that is not done.",
                B::NotYours => {
                    "Only the one who holds a task releases or finishes it, for their own agents."
                }
                B::Finished => "That task is done.",
            }
        }
        NoAgent => "Name an agent of this chat to prompt.",
        BadThread => "A side thread needs other people of this chat, not agents.",
        BadApproval => "That approval is no longer waiting.",
        BadReaction => "That message cannot take a reaction.",
        BadPlaces => "Those file places could not be shared.",
        BadAttribution => "That agent call could not be verified.",
        BadNote => "A note goes from a person to an agent of this chat.",
        HeldFull { .. } => {
            "That agent has too many prompts waiting. Try again once it has answered."
        }
        Backdated => "This device's clock is behind. Set it right and try again.",
        ClockAhead { .. } => "This device's clock is ahead. Set it right and try again.",
        BadPilotEnvelope => "That remote pilot request could not be verified.",
    }
    .into()
}

/// Why a chat did not open here, as a person reads it. The notice is asked for before any chat opens
/// (`consent_needed`), so only a team's refusal gets this far.
fn open_refusal(e: seq_peer::OpenError) -> String {
    match e {
        seq_peer::OpenError::Team(d) => refusal_text(d),
        e => format!("{e:?}"),
    }
}

#[cfg(test)]
mod tests {
    /// 1241: a query of only short words lists nothing, never the newest messages; an empty one still does.
    #[test]
    fn a_query_with_no_word_left_finds_nothing() {
        let items = || {
            vec![
                serde_json::json!({ "kind": "message", "text": "the signup launch plan", "host_seq": 1 }),
            ]
        };
        assert!(super::search_items(items(), "zz", 10).is_empty());
        assert!(super::search_items(items(), "ok UI", 10).is_empty());
        assert_eq!(
            super::search_items(items(), "", 10).len(),
            1,
            "empty: the newest"
        );
        assert_eq!(
            super::search_items(items(), "signup", 10).len(),
            1,
            "control"
        );
    }

    /// 841: `redeem_blocking` joins right after its own preview, past the person's yes and the door check People and
    /// Devices make, so it is a test helper only: no build of the app has it.
    #[test]
    fn redeem_blocking_is_test_only() {
        let src = include_str!("ops.rs");
        let at = src.find("pub fn redeem_blocking").unwrap();
        let head = src[..at].rsplit("\n\n").next().unwrap();
        assert!(
            head.contains("#[cfg(any(test, feature = \"testing\"))]"),
            "{head}"
        );
    }

    use super::super::machine::{NetFactory, RunRequest, REDEEM_RETRY_MS};
    use super::super::net::{MemNetwork, Net};
    use super::super::store::PeerDb;
    use super::super::testing::MemVault;
    use super::*;
    use seq_peer::wire::HoldWhy;

    /// 932: every peer refusal a toast can show reads as a plain sentence, never as the enum's Debug word.
    #[test]
    fn every_refusal_reads_as_a_sentence_not_an_enum_word() {
        use seq_peer::Denied::*;
        let all = [
            NotAMember,
            ChatDeleted,
            Forbidden,
            OwnerIsPermanent,
            UnknownMember,
            NotAPerson,
            AlreadyMember,
            BadInvite,
            InviteExpired,
            InviteUsed,
            WrongPayer,
            BadRequest,
            NotATeamMember,
            TeamDeleted,
            SelfAdd,
            BadAttribution,
            TooManyKeys,
        ];
        // 820: the cap on a chat's keys says what happened and what to do.
        assert_eq!(
            refusal_text(TooManyKeys),
            "This chat has had too many different people. Start a new chat to add more."
        );
        assert_eq!(
            refusal_text(BadRequest),
            "That request could not be accepted."
        );
        for d in all {
            let t = refusal_text(d);
            assert!(!t.contains(&format!("{d:?}")), "{d:?} reads as {t:?}");
            assert!(t.contains(' ') && t.ends_with('.'), "{d:?} reads as {t:?}");
        }
    }

    /// Every `Denied` variant. The enum cannot be walked (and one variant never comes off the wire), so the list is
    /// held against the names in the enum's own source: a new variant fails here until it is listed.
    fn every_denied() -> Vec<seq_peer::Denied> {
        use seq_peer::Denied::*;
        let all = vec![
            NotAMember,
            ChatDeleted,
            Forbidden,
            OwnerIsPermanent,
            UnknownMember,
            NotAPerson,
            AlreadyMember,
            BadInvite,
            InviteExpired,
            InviteUsed,
            WrongPayer,
            BadRequest,
            NotATeamMember,
            TeamDeleted,
            SelfAdd,
            BadAttribution,
            TooManyKeys,
        ];
        let src = include_str!("../../../seq-peer/src/roster.rs");
        let body = src.split("pub enum Denied {").nth(1).unwrap();
        let body = body.split("\n}").next().unwrap();
        let named: Vec<&str> = body
            .lines()
            .filter_map(|l| l.trim().strip_suffix(','))
            .filter(|l| !l.starts_with("//"))
            .collect();
        let listed: Vec<String> = all.iter().map(|d| format!("{d:?}")).collect();
        assert_eq!(listed, named, "the list is not the enum");
        all
    }

    /// 820: no refusal reaches a person as its Debug word: every variant has a sentence, a chat that does not open
    /// for its team says the same one, and no admission site prints the refusal with `{d:?}`.
    #[test]
    fn no_site_shows_a_refusal_as_its_debug_word() {
        for d in every_denied() {
            let (word, text) = (format!("{d:?}"), refusal_text(d));
            assert!(!text.contains(&word), "{word} reads as {text:?}");
            assert!(
                text.contains(' ') && text.ends_with('.'),
                "{word}: {text:?}"
            );
            assert_eq!(open_refusal(seq_peer::OpenError::Team(d)), text, "{word}");
        }
        for (file, src) in [
            ("ops.rs", include_str!("ops.rs")),
            ("devices.rs", include_str!("devices.rs")),
        ] {
            let shipped = src.split("#[cfg(test)]\nmod tests").next().unwrap();
            let raw = ["{d", ":?}"].concat();
            let at = shipped.find(&raw).map(|i| shipped[..i].lines().count());
            assert_eq!(
                at, None,
                "{file} prints a refusal's Debug word at this line"
            );
        }
    }

    /// Every `Refusal` variant. The match has no wildcard, so a new variant does not compile until it is named; the
    /// list is then held against the names in the enum's own source, so it fails here until it is listed too.
    fn every_member_refusal() -> Vec<seq_peer::Refusal> {
        use seq_peer::Refusal::*;
        let all = vec![
            NotAMember,
            Denied {
                denied: seq_peer::Denied::Forbidden,
            },
            BadSender,
            Gap { expected: 7 },
            TooLarge,
            ChatDeleted,
            HostMoved {
                host: KeyId([7; 32]),
            },
            Unsupported,
            Blob {
                detail: "sha256".into(),
            },
            NoConsent,
            HostSettings,
            Board {
                denied: seq_peer::board::BoardDenied::Taken,
            },
            NoAgent,
            BadThread,
            BadApproval,
            BadReaction,
            BadPlaces,
            BadAttribution,
            BadNote,
            HeldFull { agent: None },
            Backdated,
            ClockAhead { ahead_ms: 9 },
            BadPilotEnvelope,
        ];
        for r in &all {
            match r {
                NotAMember | Denied { .. } | BadSender | Gap { .. } | TooLarge | ChatDeleted => {}
                HostMoved { .. } | Unsupported | Blob { .. } | NoConsent | HostSettings => {}
                Board { .. } => {}
                NoAgent | BadThread | BadApproval | BadReaction | BadPlaces | BadAttribution => {}
                BadNote | HeldFull { .. } | Backdated | ClockAhead { .. } | BadPilotEnvelope => {}
            }
        }
        let src = include_str!("../../../seq-peer/src/wire.rs");
        let body = src.split("pub enum Refusal {").nth(1).unwrap();
        let body = body.split("\n}").next().unwrap();
        let named: Vec<&str> = body
            .lines()
            .filter(|l| {
                l.starts_with("    ") && l[4..].starts_with(|c: char| c.is_ascii_uppercase())
            })
            .map(|l| l[4..].trim_end_matches([',', '{', ' ']))
            .collect();
        let listed: Vec<String> = all
            .iter()
            .map(|r| format!("{r:?}"))
            .map(|w| w.split([' ', '{']).next().unwrap().to_string())
            .collect();
        assert_eq!(listed, named, "the list is not the enum");
        all
    }

    /// The serde word a refusal travels as (`forbidden`, `no_consent`).
    fn wire_word(v: Value) -> String {
        v.as_str().or(v["why"].as_str()).unwrap().to_string()
    }

    /// 820: no member-side refusal and no roster refusal reads as its Debug word or its wire word.
    #[test]
    fn no_refusal_reads_as_its_debug_word_or_its_wire_word() {
        let mut seen = vec![];
        for d in every_denied() {
            let wire = wire_word(serde_json::to_value(d).unwrap());
            seen.push((format!("{d:?}"), wire, refusal_text(d)));
        }
        for r in every_member_refusal() {
            let word = format!("{r:?}");
            let word = word.split([' ', '{']).next().unwrap().to_string();
            let wire = wire_word(serde_json::to_value(&r).unwrap());
            seen.push((word, wire, member_refusal_text(r)));
        }
        for (word, wire, text) in seen {
            assert!(!text.contains(&word), "{word} reads as {text:?}");
            assert!(
                !text.to_lowercase().contains(&wire),
                "{wire} reads as {text:?}"
            );
            assert!(
                text.contains(' ') && text.ends_with('.') && !text.contains(['_', '"', '{']),
                "{word}: {text:?}"
            );
        }
        let shipped = include_str!("ops.rs");
        let shipped = shipped.split("#[cfg(test)]\nmod tests").next().unwrap();
        let raw = ["{r", ":?}"].concat();
        assert!(
            !shipped.contains(&raw),
            "ops.rs prints a refusal's Debug word"
        );
    }

    /// 820: a membership change, a mode pick, an invitation and an admission refused on the owner's machine or on a
    /// member's own each say why in a sentence: the toast shows what these return.
    #[test]
    fn a_refused_member_op_mode_invite_and_admission_read_as_sentences() {
        let mut t = two();
        t.a.host_chat("c2", "Docs", None, &[], Mode::Ask, None, T0)
            .unwrap();
        let (ka, kb) = (t.a.key(), t.b.key().to_hex());
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c2", true, None, now).unwrap();
        t.until("Bo is welcomed", |t| {
            t.b.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        // The owner's machine: the roster's own refusal.
        let nobody = || MemberOp::Remove {
            member_id: "nobody".into(),
        };
        let unknown = "That person is not in this chat.";
        assert_eq!(
            t.a.set_mode("c2", "nobody", Mode::Auto, now).unwrap_err(),
            unknown
        );
        let err = t.a.member_op("c2", nobody(), now).unwrap_err();
        assert!(
            every_denied().into_iter().any(|d| refusal_text(d) == err),
            "{err}"
        );
        let join = MemberOp::Join {
            id: "x".into(),
            name: "X".into(),
            code: "c".into(),
        };
        assert_eq!(
            t.a.member_op("c2", join, now).unwrap_err(),
            "That request could not be accepted."
        );
        // A member's machine, its outbox full (nothing pumped): its own refusal, before the host hears of it.
        let full =
            "That is too large, or too much is waiting to send. Shorten it or try again shortly.";
        let refused = (0..=seq_peer::member::OUTBOX_MAX)
            .find_map(|_| t.b.member_op("c2", nobody(), now).err())
            .expect("a full outbox refuses");
        assert_eq!(refused, full);
        assert_eq!(
            t.b.invite_to_chat("c2", &ka.to_hex(), now).unwrap_err(),
            full
        );
        let card = seq_peer::team::Signed {
            key: ka,
            sig: String::new(),
            body: String::new(),
        };
        let asked = Admission {
            code: "code".into(),
            kind: CodeKind::Invitation,
            target: Some(Target::Chat {
                chat_id: "c2".into(),
                title: "Docs".into(),
                host: ka,
                host_addr: None,
            }),
            key: KeyId([7; 32]),
            person_id: "cy".into(),
            name: "Cy".into(),
            addr: None,
            card,
            enroll: None,
            team_secret: None,
        };
        assert_eq!(t.b.admit(asked, now).unwrap_err(), full);
    }

    /// 820: an agent the chat refuses (its id is a person's) is refused in a sentence.
    #[test]
    fn an_agent_the_chat_refuses_reads_as_a_sentence() {
        let mut a = machine(&MemNetwork::new(), "Alex");
        a.acknowledge(T0).unwrap();
        a.host_chat("c1", "Editor", None, &[], Mode::Ask, None, T0)
            .unwrap();
        let me = a.members("c1").unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let agents = [(me, "Claude Code".to_string(), "claude".to_string())];
        assert_eq!(
            a.host_chat("c1", "Editor", None, &agents, Mode::Ask, None, T0)
                .unwrap_err(),
            "They are already in this chat."
        );
    }

    const T0: i64 = 1_792_600_000_000;

    /// Two machines on the in-memory network, pumped together; their events kept.
    struct Two {
        a: Machine,
        b: Machine,
        now: i64,
        ea: Vec<(String, Value)>,
        eb: Vec<(String, Value)>,
    }

    fn machine(net: &MemNetwork, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap()
    }

    fn pending_room() -> (Two, Value, String) {
        let mut t = two();
        let chat = sequence_core::rooms::shared_session(
            &t.a.key().to_hex(),
            "00000000-0000-7000-8000-000000000000",
        );
        t.a.host_chat(&chat, "Planning", None, &[], Mode::Ask, None, t.now)
            .unwrap();
        let (link, request) = request_room(&mut t, &chat);
        (t, link, request)
    }

    fn request_room(t: &mut Two, chat: &str) -> (Value, String) {
        let link =
            t.a.create_invite(
                "invitation",
                Some(json!({"into":"chat","chat_id":chat})),
                false,
                Some(600_000),
                t.now,
            )
            .unwrap();
        let reply =
            t.b.redeem_blocking(link["code"].as_str().unwrap(), true, t.now, || {
                t.a.pump(t.now).unwrap()
            })
            .unwrap();
        assert_eq!(reply["reply"], "pending");
        (link, reply["request"].as_str().unwrap().to_owned())
    }

    #[test]
    fn room_review_deadline_reclaims_host_capacity() {
        let (mut t, link, _) = pending_room();
        let end = link["expires_at"].as_i64().unwrap();
        assert_eq!(t.a.book.open_codes(), 1);
        assert_eq!(t.a.book.next_deadline(), Some(end));
        t.a.pump(end).unwrap();
        assert!(t.a.book.pending().is_empty());
        assert_eq!(t.a.book.open_codes(), 0);
    }

    #[test]
    fn room_review_deadline_stops_guest_even_with_a_retry_in_flight() {
        let (mut t, link, _) = pending_room();
        let end = link["expires_at"].as_i64().unwrap();
        t.b.pump(end - 1).unwrap();
        assert_eq!(t.b.waits(), 1);
        t.b.pump(end).unwrap();
        assert_eq!(t.b.waits(), 0);
        assert!(t
            .b
            .take_events()
            .iter()
            .any(|(n, v)| n == "peers://redeemed" && v["why"] == "expired"));
    }

    #[test]
    fn room_review_deadline_still_delivers_ready_acceptance() {
        let (mut t, link, request) = pending_room();
        let end = link["expires_at"].as_i64().unwrap();
        t.a.approve_join(&request, true, end - 1).unwrap();
        t.b.pump(end - 1).unwrap();
        t.a.pump(end - 1).unwrap();
        assert_eq!(t.b.waits(), 1);
        t.b.pump(end).unwrap();
        assert_eq!(t.b.waits(), 0);
        let events = t.b.take_events();
        assert!(
            events
                .iter()
                .any(|(n, v)| n == "peers://redeemed" && v["reply"] == "accepted"),
            "ready acceptance must not be discarded at deadline: {events:?}"
        );
    }

    #[test]
    fn room_review_revocation_stops_guest_retries() {
        let (mut t, link, _) = pending_room();
        assert!(t.a.revoke_invite(link["id"].as_str().unwrap(), t.now));
        t.now += REDEEM_RETRY_MS;
        t.run(5);
        assert_eq!(t.b.waits(), 0);
        assert!(t
            .eb
            .iter()
            .any(|(n, v)| n == "peers://redeemed" && v["reply"] == "refused"));
    }

    #[test]
    fn room_review_failed_admission_does_not_consume_the_second_invite() {
        let (mut t, _, first) = pending_room();
        let chat = t.a.hosted_ids()[0].clone();
        let (link, second) = request_room(&mut t, &chat);
        t.a.approve_join(&first, true, t.now).unwrap();
        assert!(t.a.approve_join(&second, true, t.now).is_err());
        assert!(t.a.room_code(link["id"].as_str().unwrap(), t.now));
        assert!(t.a.book.pending().iter().any(|r| r.id == second));
    }

    #[test]
    fn a_room_request_expires_even_while_waiting_and_cannot_change_hosts() {
        let net = MemNetwork::new();
        let (mut a, mut b) = (machine(&net, "Aster"), machine(&net, "Birch"));
        a.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        let uid = "00000000-0000-7000-8000-000000000000";
        let chat = sequence_core::rooms::shared_session(&a.key().to_hex(), uid);
        assert_ne!(
            chat,
            sequence_core::rooms::shared_session(&b.key().to_hex(), uid)
        );
        a.host_chat(&chat, "Planning", None, &[], Mode::Ask, None, T0)
            .unwrap();
        let made = a
            .create_invite(
                "invitation",
                Some(json!({"into":"chat","chat_id":chat})),
                false,
                None,
                T0,
            )
            .unwrap();
        let used = b
            .redeem_blocking(made["code"].as_str().unwrap(), true, T0, || {
                a.pump(T0).unwrap()
            })
            .unwrap();
        assert_eq!(used["reply"], "pending");
        assert!(a
            .approve_join(
                used["request"].as_str().unwrap(),
                true,
                made["expires_at"].as_i64().unwrap()
            )
            .is_err());
        assert!(a.circle_keys().is_empty());
        let room = "r:0000000000000000000000000:00000000-0000-7000-8000-000000000000";
        assert!(b.join_chat(room, "Wrong host", a.key(), None).is_err());
    }

    impl Two {
        fn run(&mut self, rounds: usize) {
            for _ in 0..rounds {
                self.now += 20;
                self.a.pump(self.now).unwrap();
                self.b.pump(self.now).unwrap();
                let ev = self.a.take_events();
                self.ea.extend(ev);
                let ev = self.b.take_events();
                self.eb.extend(ev);
            }
        }
        fn until(&mut self, what: &str, done: impl Fn(&Two) -> bool) {
            for _ in 0..1500 {
                if done(self) {
                    return;
                }
                self.run(1);
            }
            panic!("never happened: {what}");
        }
        /// Alex and Bo become friends with a friend code and Alex's yes.
        fn friends(&mut self) {
            let made = self
                .a
                .create_invite("friend", None, false, None, self.now)
                .unwrap();
            let code = made["code"].as_str().unwrap().to_string();
            let now = self.now;
            let (a, b) = (&mut self.a, &mut self.b);
            let r = b
                .redeem_blocking(&code, true, now, || a.pump(now).unwrap())
                .unwrap();
            assert_eq!(r["reply"], "pending", "{r}");
            self.run(3);
            let req = self.a.pending_joins()[0]["request"]
                .as_str()
                .unwrap()
                .to_string();
            self.a.approve_join(&req, true, self.now).unwrap();
            self.now += REDEEM_RETRY_MS;
            self.until("Bo hears the yes", |t| {
                t.b.list_friends()["friends"].as_array().unwrap().len() == 1
            });
        }
    }

    fn two() -> Two {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        t.friends();
        t
    }

    /// The name a key goes by now (a room's roster keeps the one it joined with): this person's own after a rename,
    /// and a friend's latest profile; a key this computer has no profile of has none.
    #[test]
    fn current_names_are_the_latest_profile_names() {
        let mut t = two();
        t.b.set_name("Bo Lin", t.now).unwrap();
        let bo = t.b.key();
        t.until("Alex hears Bo's new name", |t| {
            t.a.current_name(&bo).as_deref() == Some("Bo Lin")
        });
        t.a.set_name("Alex Kim", t.now).unwrap();
        assert_eq!(t.a.current_name(&t.a.key()).as_deref(), Some("Alex Kim"));
        let stranger = seq_peer::id::Identity::from_seed(&[9; 32]).key();
        assert_eq!(t.a.current_name(&stranger), None);
    }

    /// A chat deletes from its row. A member's delete leaves the chat (the host's roster loses them) and forgets it here; the host's delete
    /// ends it for everyone and forgets it here. Neither lists the chat again.
    #[test]
    fn a_chat_deletes_for_a_member_by_leaving_and_for_its_host_for_everyone() {
        let mut t = two();
        let listed = |m: &Machine| {
            m.db.chats()
                .unwrap()
                .into_iter()
                .map(|c| c.chat_id)
                .collect::<Vec<_>>()
        };
        for chat in ["c2", "c3"] {
            t.a.host_chat(chat, "Docs", None, &[], Mode::Ask, None, t.now)
                .unwrap();
            let kb = t.b.key().to_hex();
            t.a.invite_to_chat(chat, &kb, t.now).unwrap();
            t.until("Bo gets the invitation", |t| {
                t.b.invitations.iter().any(|i| i.chat_id == chat)
            });
            let now = t.now;
            t.b.accept_invite(chat, true, None, now).unwrap();
            t.until("Bo is in", |t| {
                t.a.members(chat)
                    .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
            });
        }
        let now = t.now;
        t.b.delete_chat("c2", now).unwrap();
        assert!(
            !listed(&t.b).contains(&"c2".to_string()),
            "gone from Bo's list"
        );
        t.until("Alex's roster loses Bo", |t| {
            t.a.members("c2")
                .is_ok_and(|m| !m.iter().any(|p| p["id"] == "bo"))
        });
        let now = t.now;
        t.a.delete_chat("c3", now).unwrap();
        assert!(
            !listed(&t.a).contains(&"c3".to_string()),
            "gone from Alex's list"
        );
        assert!(
            listed(&t.a).contains(&"c2".to_string()),
            "control: the other chat stays"
        );
    }

    /// Guest links (Nov 24): the member list marks a person this machine does not trust as a guest. A friend is not
    /// one; the same person is once unfriended; this machine's own person never is (control).
    #[test]
    fn a_person_who_is_not_a_friend_is_listed_as_a_guest() {
        let mut t = two();
        t.a.host_chat("c2", "Docs", None, &[], Mode::Ask, None, t.now)
            .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c2", true, None, now).unwrap();
        t.until("Bo is in", |t| {
            t.a.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        let guest = |t: &Two, me: bool| {
            let m = t.a.members("c2").unwrap();
            m.into_iter()
                .find(|p| p["kind"] == "person" && p["me"] == json!(me))
                .unwrap()["guest"]
                .clone()
        };
        assert_eq!(
            (guest(&t, false), guest(&t, true)),
            (json!(false), json!(false)),
            "a friend, and me"
        );
        t.a.remove_friend(&kb).unwrap();
        assert_eq!(
            (guest(&t, false), guest(&t, true)),
            (json!(true), json!(false)),
            "unfriended: a guest"
        );
    }

    /// Guest links slice 4 (Nov 24): the owner overrides one person's tier on this machine. A friend set to `hold` has
    /// their prompt wait for the owner (AwaitingOwner) and the member list says so; set back, their next prompt is not
    /// held by the owner (it waits only for a folder: the control). Your own key cannot be overridden.
    #[test]
    fn an_override_holds_a_friends_prompt_and_clearing_it_goes_back_to_their_tier() {
        let mut t = two();
        t.a.set_runner(true);
        let agents = [(
            "claude".to_string(),
            "Claude".to_string(),
            "claude".to_string(),
        )];
        t.a.host_chat("c2", "Docs", None, &agents, Mode::Ask, None, t.now)
            .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c2", true, None, now).unwrap();
        t.until("Bo is in", |t| {
            t.a.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        let tier = |t: &Two| {
            t.a.members("c2")
                .unwrap()
                .into_iter()
                .find(|p| p["id"] == "bo")
                .unwrap()["tier"]
                .clone()
        };
        assert_eq!(tier(&t), Value::Null, "no override yet");
        assert!(
            t.a.set_tier(&t.a.key().to_hex(), Some(seq_peer::Inbound::Hold))
                .is_err(),
            "not your own key"
        );

        t.a.set_tier(&kb, Some(seq_peer::Inbound::Hold)).unwrap();
        assert_eq!(
            (tier(&t), t.a.tiers()),
            (json!("hold"), json!([{ "key": kb, "tier": "hold" }]))
        );
        let now = t.now;
        t.b.send(
            "c2",
            "@claude held by the owner",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
        t.until("the prompt is held", |t| held_why(t).len() == 1);
        assert_eq!(
            held_why(&t)[0].1,
            HoldWhy::AwaitingOwner,
            "a friend on hold waits for the owner"
        );

        t.a.set_tier(&kb, None).unwrap();
        assert_eq!((tier(&t), t.a.tiers()), (Value::Null, json!([])));
        let now = t.now;
        t.b.send(
            "c2",
            "@claude back to friend",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
        t.until("the second prompt arrives", |t| held_why(t).len() == 2);
        assert_eq!(
            held_why(&t)[1].1,
            HoldWhy::SinkUnavailable,
            "a friend again: it waits only for a folder"
        );
    }

    /// 915: a joiner named `x` U+202E `gnp.exe` redeems a chat invite; the owner's yes admits the name cleaned, so the
    /// member list shows `xgnp.exe` (as Friends and the waiting row do), never the reversed raw name.
    #[test]
    fn a_chat_joiner_with_a_bidi_override_joins_under_the_clean_name() {
        let net = MemNetwork::new();
        let (mut a, mut b) = (machine(&net, "Alex"), machine(&net, "Bo"));
        a.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        // A hostile joiner: it skips its own name rule and sends whatever name it likes.
        b.me.name = "x\u{202E}gnp.exe".into();
        a.host_chat("c1", "Editor", None, &[], Mode::Auto, None, T0)
            .unwrap();
        let into = json!({ "into": "chat", "chat_id": "c1" });
        let made = a
            .create_invite("invitation", Some(into), false, None, T0)
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let r = b
            .redeem_blocking(&code, true, T0, || a.pump(T0).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        a.pump(T0).unwrap();
        let req = a.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        a.approve_join(&req, true, T0).unwrap();
        let names: Vec<Value> = a
            .members("c1")
            .unwrap()
            .iter()
            .map(|m| m["name"].clone())
            .collect();
        assert_eq!(names, [json!("Alex"), json!("xgnp.exe")]);
    }

    /// One friend link for two people, over the network: each is asked for on its own, both end up friends, and a
    /// third person who tries the same link is refused.
    #[test]
    fn a_link_for_two_people_makes_two_friends_and_refuses_a_third() {
        let net = MemNetwork::new();
        let mut a = machine(&net, "Alex");
        let mut people = [
            machine(&net, "Bo"),
            machine(&net, "Cy"),
            machine(&net, "Di"),
        ];
        a.acknowledge(T0).unwrap();
        for p in people.iter_mut() {
            p.acknowledge(T0).unwrap();
        }
        let made = a
            .create_invite_for("friend", None, false, None, 2, T0)
            .unwrap();
        assert_eq!(made["uses"], 2);
        let code = made["code"].as_str().unwrap().to_string();
        let mut now = T0;
        let mut replies = vec![];
        for p in people.iter_mut() {
            now += 20;
            let n = now;
            let r = p
                .redeem_blocking(&code, true, n, || a.pump(n).unwrap())
                .unwrap();
            replies.push(r);
        }
        assert_eq!(replies[0]["reply"], "pending", "{}", replies[0]);
        assert_eq!(replies[1]["reply"], "pending", "{}", replies[1]);
        assert_eq!(replies[2]["reply"], "refused", "{}", replies[2]);
        let asks = a.pending_joins();
        assert_eq!(asks.len(), 2);
        for ask in asks {
            a.approve_join(ask["request"].as_str().unwrap(), true, now)
                .unwrap();
        }
        now += REDEEM_RETRY_MS;
        for _ in 0..1500 {
            now += 20;
            a.pump(now).unwrap();
            for p in people.iter_mut() {
                p.pump(now).unwrap();
            }
            if people[..2]
                .iter()
                .all(|p| p.list_friends()["friends"].as_array().unwrap().len() == 1)
            {
                break;
            }
        }
        for p in &people[..2] {
            assert_eq!(p.list_friends()["friends"].as_array().unwrap().len(), 1);
        }
        assert!(people[2].list_friends()["friends"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(a.list_friends()["friends"].as_array().unwrap().len(), 2);
    }

    /// The machine's own steps for a code, as a door that skips the preview takes them (no person in between).
    fn steps(b: &mut Machine, a: &mut Machine, code: &str, join: bool) -> Value {
        let mut step = b.redeem_start(code, join, T0).unwrap();
        for _ in 0..10_000 {
            match step {
                Redeemed::Done(v) => return v,
                Redeemed::Again(mut t) => match t.poll() {
                    Some(r) => step = b.redeem_finish(t, r, T0).unwrap(),
                    None => {
                        a.pump(T0).unwrap();
                        b.pump(T0).unwrap();
                        step = Redeemed::Again(t);
                    }
                },
            }
        }
        panic!("no answer from the maker")
    }

    /// 805: every door that redeems a code goes through its preview. A join with none is that preview and nothing
    /// joins; the join then goes where the preview showed. A maker that answers the join as another target or as
    /// another key is refused, nothing links and nothing waits; a second preview that differs is refused, the first stays.
    #[test]
    fn a_join_goes_only_where_the_codes_preview_showed() {
        let net = MemNetwork::new();
        let (mut a, mut b) = (machine(&net, "Alex"), machine(&net, "Bo"));
        a.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        a.host_chat("c1", "Editor", None, &[], Mode::Auto, None, T0)
            .unwrap();
        let into = json!({ "into": "chat", "chat_id": "c1" });
        let made = a
            .create_invite("invitation", Some(into), false, None, T0)
            .unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        let first = steps(&mut b, &mut a, &raw, true);
        assert_eq!(
            first["offer"]["target"]["title"], "Editor",
            "a join with no preview is the preview: {first}"
        );
        a.pump(T0).unwrap();
        assert!(
            a.pending_joins().is_empty(),
            "nothing asked to join before the person saw where"
        );

        let code = Code::parse(&raw).unwrap();
        let Redeemed::Again(mut t) = b.redeem_start(&raw, false, T0).unwrap() else {
            panic!("a preview step")
        };
        let maker = loop {
            if let Some(r) = t.poll() {
                break match r.unwrap() {
                    RedeemReply::Offer { maker, .. } => maker,
                    other => panic!("{other:?}"),
                };
            }
            a.pump(T0).unwrap();
        };
        let device = Some(Target::Device {
            name: "Alex PC".into(),
            kind: DeviceKind::Computer,
        });
        let accepted = |maker, target| RedeemReply::Accepted {
            maker,
            kind: CodeKind::Invitation,
            target,
        };
        let v = b.on_reply(&code, true, accepted(maker.clone(), device.clone()), T0);
        assert_eq!(
            v["why"], "malformed",
            "a chat's preview never links a computer: {v}"
        );
        assert!(b.social.devices().is_empty(), "nothing linked");
        let offer = RedeemReply::Offer {
            maker: maker.clone(),
            kind: CodeKind::Invitation,
            target: device,
            expires_at: T0 + 60_000,
            auto_accept: false,
        };
        assert_eq!(
            b.on_reply(&code, false, offer, T0)["why"],
            "malformed",
            "a later preview that differs"
        );

        let eve = joiner_card(
            &seq_peer::id::Identity::from_seed(&[9; 32]),
            &code,
            "eve",
            "Eve",
            None,
            None,
            T0,
        );
        let chat = b.offer_of(&code).cloned().flatten();
        assert_eq!(
            b.on_reply(&code, true, accepted(eve.clone(), chat), T0)["why"],
            "malformed",
            "another maker's yes"
        );
        let Redeemed::Again(ticket) = b.redeem_start(&raw, true, T0).unwrap() else {
            panic!("a join step")
        };
        let pending = RedeemReply::Pending {
            request: "r-eve".into(),
            maker: eve,
        };
        let Redeemed::Done(v) = b.redeem_finish(ticket, Ok(pending), T0).unwrap() else {
            panic!("an answer")
        };
        assert_eq!(v["why"], "malformed", "another maker's wait: {v}");
        assert_eq!(b.waits(), 0, "nothing waits on another maker");

        let joined = steps(&mut b, &mut a, &raw, true);
        assert_eq!(joined["reply"], "pending", "{joined}");
        a.pump(T0).unwrap();
        assert_eq!(
            a.pending_joins()[0]["target"]["into"],
            "chat",
            "the join is the chat the preview showed"
        );
    }

    /// The maker's yes to a friend code reaches the joiner at once over the peer channel: it used to wait
    /// for the joiner's 30 s re-ask, so the person who typed the code sat looking at "waiting" after the yes.
    #[test]
    fn a_friends_yes_reaches_the_joiner_at_once() {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        let made = t.a.create_invite("friend", None, false, None, T0).unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        let (a, b) = (&mut t.a, &mut t.b);
        let r = b
            .redeem_blocking(&raw, true, T0, || a.pump(T0).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        assert_eq!(t.b.waits(), 1, "Bo waits for the yes");
        let req = t.a.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        let yes_at = t.now;
        t.a.approve_join(&req, true, yes_at).unwrap();
        t.until("Bo hears the yes", |t| {
            t.b.list_friends()["friends"].as_array().unwrap().len() == 1
        });
        assert!(
            t.now - yes_at < 2_000,
            "Bo heard the yes {} ms after it, not at once",
            t.now - yes_at
        );
        assert_eq!(t.b.waits(), 0, "nothing waits after the yes");
    }

    /// A yes that comes before the joiner's machine has run once since it began to wait still reaches it at once: the
    /// maker's dial on its yes used to be refused (the joiner let the maker in only at its next pump), nothing dialled
    /// again, and the person sat waiting for the 30 s re-ask.
    #[test]
    fn a_rooms_yes_before_the_joiner_runs_again_reaches_it_at_once() {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        let chat = sequence_core::rooms::shared_session(
            &t.a.key().to_hex(),
            "00000000-0000-7000-8000-000000000000",
        );
        t.a.host_chat(&chat, "Planning", None, &[], Mode::Ask, None, T0)
            .unwrap();
        let (_, request) = request_room(&mut t, &chat);
        let yes_at = t.now;
        t.a.approve_join(&request, true, yes_at).unwrap();
        t.a.pump(yes_at).unwrap();
        t.until("Bo is in the room", |t| {
            t.b.chat_status(&chat).is_ok_and(|s| s["link"] == "online")
        });
        assert!(
            t.now - yes_at < 2_000,
            "Bo joined {} ms after the yes, not at once",
            t.now - yes_at
        );
    }

    /// The maker invites the friend into a chat the moment it says yes, before the friend has heard it (the two
    /// friends check does): the invitation still reaches the friend. What the maker sent while the friend did not yet
    /// count it as one is sent again once it does.
    #[test]
    fn an_invitation_sent_right_after_the_yes_reaches_the_new_friend() {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        let made = t.a.create_invite("friend", None, false, None, T0).unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        let (a, b) = (&mut t.a, &mut t.b);
        let r = b
            .redeem_blocking(&raw, true, T0, || a.pump(T0).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        t.run(3);
        let req = t.a.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        t.a.approve_join(&req, true, t.now).unwrap();
        // The maker's machine dials the friend on its yes; a round later it starts the chat.
        t.run(1);
        t.a.host_chat("c2", "Docs", None, &[], Mode::Ask, None, t.now)
            .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        let start = t.now;
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        assert!(
            t.now - start < 5_000,
            "the invitation came {} ms after it was sent",
            t.now - start
        );
    }

    /// 837: a join waiting for the maker's yes keeps its preview however many other codes are previewed meanwhile, so
    /// the 30 s retry that hears the yes makes friends on both sides (33 previews once cleared it: the joiner heard
    /// `malformed` while the maker kept the friend). Past 33 previews the oldest that no join waits on goes first.
    #[test]
    fn a_waiting_join_keeps_its_preview_past_33_other_previews() {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        let mut cy = machine(&net, "Cy");
        for m in [&mut t.a, &mut t.b, &mut cy] {
            m.acknowledge(T0).unwrap();
        }
        let made = t.a.create_invite("friend", None, false, None, T0).unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        let (a, b) = (&mut t.a, &mut t.b);
        let r = b
            .redeem_blocking(&raw, true, T0, || a.pump(T0).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        // One a second: a maker lets one machine try 8 at once, then one a second.
        let seen: Vec<Code> = (1..=40)
            .map(|i| preview_another(b, &mut cy, T0 + i * 1000))
            .collect();

        t.now = T0 + 41_000;
        t.run(3);
        let req = t.a.pending_joins()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        t.a.approve_join(&req, true, t.now).unwrap();
        t.now += REDEEM_RETRY_MS;
        t.until("Bo asks again", |t| t.b.waits() == 0);
        let heard =
            t.eb.iter()
                .rev()
                .find(|(n, _)| n == "peers://redeemed")
                .unwrap();
        assert_eq!(
            heard.1["reply"], "accepted",
            "the retry hears the yes: {}",
            heard.1
        );
        for m in [&t.a, &t.b] {
            assert_eq!(
                m.list_friends()["friends"].as_array().unwrap().len(),
                1,
                "friends on both sides"
            );
        }

        let held: Vec<bool> = seen.iter().map(|c| t.b.offer_of(c).is_some()).collect();
        assert_eq!(
            held,
            [vec![false; 8], vec![true; 32]].concat(),
            "the newest 32 stay beside the waiting one, the oldest went first"
        );
    }

    /// `b` previews a friend code `maker` opens for it, then `maker` revokes it (a machine keeps 16 open).
    fn preview_another(b: &mut Machine, maker: &mut Machine, now: i64) -> Code {
        let made = maker
            .create_invite("friend", None, false, None, now)
            .unwrap();
        let raw = made["code"].as_str().unwrap();
        let v = b
            .redeem_blocking(raw, false, now, || maker.pump(now).unwrap())
            .unwrap();
        assert!(v.get("offer").is_some(), "{v}");
        maker.revoke_invite(made["id"].as_str().unwrap(), now);
        Code::parse(raw).unwrap()
    }

    /// 837: a join on its way keeps its preview while the answer travels: starting it made it the newest, so the
    /// oldest preview of a full cache can be the one being joined and still the answer waits on it.
    #[test]
    fn a_join_on_its_way_keeps_its_preview() {
        let net = MemNetwork::new();
        let (mut a, mut b, mut cy) = (
            machine(&net, "Alex"),
            machine(&net, "Bo"),
            machine(&net, "Cy"),
        );
        for m in [&mut a, &mut b, &mut cy] {
            m.acknowledge(T0).unwrap();
        }
        let made = a.create_invite("friend", None, false, None, T0).unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        assert!(steps(&mut b, &mut a, &raw, false).get("offer").is_some());
        for i in 1..=32 {
            preview_another(&mut b, &mut cy, T0 + i * 1000);
        }
        let now = T0 + 33_000;
        let Redeemed::Again(mut t) = b.redeem_start(&raw, true, now).unwrap() else {
            panic!("a join step")
        };
        preview_another(&mut b, &mut cy, now);
        let r = loop {
            if let Some(r) = t.poll() {
                break r;
            }
            a.pump(now).unwrap();
        };
        let Redeemed::Done(v) = b.redeem_finish(t, r, now).unwrap() else {
            panic!("an answer")
        };
        assert_eq!(v["reply"], "pending", "the join waits on its preview: {v}");
        assert_eq!(b.waits(), 1);
    }

    /// 840: a code's meeting point is derived from the code, so anyone holding a device code can answer it as "Studio"
    /// with a key of its own. The fake takes the meeting point, previews as Studio and answers each join with the next
    /// of `joins` ("pending" or "accepted"; the last one again after).
    struct Fake {
        net: super::super::net::MemNet,
        _open: Box<dyn super::super::net::CodeOpen>,
        key: KeyId,
        offer: RedeemReply,
        joins: Vec<RedeemReply>,
    }

    impl Fake {
        fn new(net: &MemNetwork, code: &Code, joins: &[&str]) -> Fake {
            Fake::of(net, code, joins, DeviceKind::Computer)
        }
        /// As [`Fake::new`], previewing a device code of `kind`.
        fn of(net: &MemNetwork, code: &Code, joins: &[&str], kind: DeviceKind) -> Fake {
            let id = seq_peer::id::Identity::from_seed(&[7; 32]);
            let card = joiner_card(&id, code, "studio", "Studio", None, None, T0);
            let target = Some(Target::Device {
                name: "Studio".into(),
                kind,
            });
            let reply = |w: &&str| match *w {
                "pending" => RedeemReply::Pending {
                    request: "r-studio".into(),
                    maker: card.clone(),
                },
                _ => RedeemReply::Accepted {
                    maker: card.clone(),
                    kind: CodeKind::Invitation,
                    target: target.clone(),
                },
            };
            let fake = net.join(id.key());
            Fake {
                _open: fake.open_code(code),
                key: id.key(),
                offer: RedeemReply::Offer {
                    maker: card.clone(),
                    kind: CodeKind::Invitation,
                    target: target.clone(),
                    expires_at: T0 + seq_peer::codes::DEVICE_TTL_MS,
                    auto_accept: false,
                },
                joins: joins.iter().rev().map(reply).collect(),
                net: fake,
            }
        }
        fn pump(&mut self) {
            while let Some(call) = self.net.next_redeem() {
                let r = match call.step {
                    RedeemStep::Peek { .. } => self.offer.clone(),
                    RedeemStep::Join { .. } if self.joins.len() > 1 => self.joins.pop().unwrap(),
                    RedeemStep::Join { .. } => self.joins[0].clone(),
                };
                (call.answer)(r);
            }
        }
    }

    /// The real Studio shows a device code; `b` (a laptop of the same person) is about to use it.
    fn studio_and_laptop(net: &MemNetwork) -> (Machine, Machine, String) {
        let (mut studio, mut b) = (machine(net, "Ana"), machine(net, "Ana"));
        studio.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        studio.set_device_name("Studio");
        let raw = studio.device_code(T0).unwrap().code;
        (studio, b, raw)
    }

    /// 840: an honest maker never says yes to a device code at once (codes.rs makes every device code wait for the
    /// person's yes), so a yes to the join itself is someone else holding the code: refused, nothing linked, nothing
    /// waits or is held, and the real Studio never heard of the join.
    #[test]
    fn a_device_yes_that_did_not_wait_first_is_refused() {
        let net = MemNetwork::new();
        let (mut studio, mut b, raw) = studio_and_laptop(&net);
        let mut eve = Fake::new(&net, &Code::parse(&raw).unwrap(), &["accepted"]);
        let v = b.redeem_blocking(&raw, true, T0, || eve.pump()).unwrap();
        assert!(b.social.devices().is_empty(), "nothing linked: {v}");
        assert_eq!(v["reply"], "refused", "{v}");
        assert!(!b.allows(&eve.key), "the network does not let it in");
        assert_eq!(b.waits(), 0);
        assert!(b.device_list().confirm.is_empty(), "nothing held for a yes");
        studio.pump(T0).unwrap();
        assert!(studio.device_list().waiting.is_empty());
    }

    /// 840 review (M4, finding 2): the at-once refusal covers every device code, a remote one too, and has its own
    /// reason (`someone_else`), which the page words as someone else answering the code.
    #[test]
    fn a_device_yes_that_did_not_wait_is_refused_as_someone_else_for_any_kind() {
        for kind in [DeviceKind::Computer, DeviceKind::Remote] {
            let net = MemNetwork::new();
            let (_studio, mut b, raw) = studio_and_laptop(&net);
            let mut eve = Fake::of(&net, &Code::parse(&raw).unwrap(), &["accepted"], kind);
            let v = b.redeem_blocking(&raw, true, T0, || eve.pump()).unwrap();
            assert_eq!(
                (&v["reply"], &v["why"]),
                (&json!("refused"), &json!("someone_else")),
                "{kind:?}: {v}"
            );
            assert!(b.social.devices().is_empty(), "{kind:?}: nothing linked");
            assert!(b.device_list().confirm.is_empty(), "{kind:?}: nothing held");
        }
    }

    /// 840 review: a yes on the retry signed by another key than the preview's, or naming another computer, is refused;
    /// nothing is held or linked.
    #[test]
    fn a_retry_yes_from_another_key_or_name_is_refused() {
        for case in ["key", "name"] {
            let net = MemNetwork::new();
            let (_studio, mut b, raw) = studio_and_laptop(&net);
            let code = Code::parse(&raw).unwrap();
            let mut eve = Fake::new(&net, &code, &["pending", "accepted"]);
            let (seed, name) = if case == "key" {
                ([8u8; 32], "Studio")
            } else {
                ([7u8; 32], "Home PC")
            };
            let id = seq_peer::id::Identity::from_seed(&seed);
            let maker = joiner_card(&id, &code, "studio", "Studio", None, None, T0);
            let target = Some(Target::Device {
                name: name.into(),
                kind: DeviceKind::Computer,
            });
            eve.joins[0] = RedeemReply::Accepted {
                maker,
                kind: CodeKind::Invitation,
                target,
            };
            let v = b.redeem_blocking(&raw, true, T0, || eve.pump()).unwrap();
            assert_eq!(v["reply"], "pending", "{v}");
            let mut now = T0 + REDEEM_RETRY_MS;
            for _ in 0..50 {
                b.pump(now).unwrap();
                eve.pump();
                now += 20;
            }
            assert_eq!(b.waits(), 0, "{case}: the retry heard an answer");
            let heard = b.take_events();
            let heard = heard.iter().find(|(n, _)| n == "peers://redeemed").unwrap();
            assert_eq!(heard.1["reply"], "refused", "{case}: {}", heard.1);
            assert!(b.device_list().confirm.is_empty(), "{case}: nothing held");
            assert!(b.social.devices().is_empty(), "{case}: nothing linked");
        }
    }

    /// 840: a fake that waits first and then says yes on the retry is not trusted either: the laptop links nothing and
    /// lets nothing in until its own person compares the pairing number with the other computer and says yes; the row
    /// it asks with carries that number and the name the preview showed.
    #[test]
    fn a_device_yes_after_a_wait_links_nothing_until_this_persons_yes() {
        let net = MemNetwork::new();
        let (_studio, mut b, raw) = studio_and_laptop(&net);
        let mut eve = Fake::new(&net, &Code::parse(&raw).unwrap(), &["pending", "accepted"]);
        let v = b.redeem_blocking(&raw, true, T0, || eve.pump()).unwrap();
        assert_eq!(v["reply"], "pending", "{v}");
        let mut now = T0 + REDEEM_RETRY_MS;
        for _ in 0..50 {
            b.pump(now).unwrap();
            eve.pump();
            now += 20;
        }
        assert_eq!(b.waits(), 0, "the retry heard the yes");
        assert!(
            b.social.devices().is_empty(),
            "nothing linked before this person's yes"
        );
        // Contract change (the yes reaches the joiner at once, over the existing peer channel): the
        // network lets the held computer in so its connection lasts through this person's yes; nothing is linked.
        assert!(b.allows(&eve.key), "reachable while its yes is held");
        let heard = b.take_events();
        let heard = heard.iter().find(|(n, _)| n == "peers://redeemed").unwrap();
        assert_eq!(
            (&heard.1["reply"], &heard.1["confirm"]),
            (&json!("accepted"), &json!(true)),
            "{}",
            heard.1
        );
        let held = b.device_list().confirm;
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(held[0].name, "Studio");
        assert_eq!(held[0].pair_number, b.pair_number_with(&eve.key));
        assert_eq!(
            held[0].request,
            eve.key.to_hex(),
            "the yes or no names the computer"
        );
        // A yes later than a device code's life is too late, even before a pump ended the hold: nothing links.
        now = T0 + REDEEM_RETRY_MS + seq_peer::codes::DEVICE_TTL_MS + 1000;
        assert!(b.confirm_pairing(&eve.key.to_hex(), true, now).is_err());
        assert!(b.social.devices().is_empty());
        b.pump(now).unwrap();
        assert!(
            b.device_list().confirm.is_empty(),
            "the hold ends with a code's life"
        );
    }

    /// 840, the control: only a device code waits for both yeses. A friend code and a chat code that let people in at
    /// once still do, on the first answer.
    #[test]
    fn a_friend_or_chat_code_that_lets_people_in_at_once_still_does() {
        let net = MemNetwork::new();
        let (mut a, mut b) = (machine(&net, "Alex"), machine(&net, "Bo"));
        a.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        a.host_chat("c1", "Editor", None, &[], Mode::Auto, None, T0)
            .unwrap();
        let friend = a.create_invite("friend", None, true, None, T0).unwrap();
        let into = json!({ "into": "chat", "chat_id": "c1" });
        let chat = a
            .create_invite("invitation", Some(into), true, None, T0)
            .unwrap();
        for made in [friend, chat] {
            let raw = made["code"].as_str().unwrap();
            let r = b
                .redeem_blocking(raw, true, T0, || a.pump(T0).unwrap())
                .unwrap();
            assert_eq!(r["reply"], "accepted", "{r}");
            assert!(r.get("confirm").is_none(), "{r}");
        }
        assert_eq!(b.list_friends()["friends"].as_array().unwrap().len(), 1);
        assert!(b.joined_session("c1").is_some(), "in the chat");
        assert!(b.device_list().confirm.is_empty());
    }

    /// 805: a code's preview shows the names its maker chose as a card shows another machine's name (devices.rs
    /// `shown`): no control, bidirectional or zero-width characters, at most 32 characters; a device code carries the
    /// pairing number the maker's waiting row shows, whose joiner name is shown the same way.
    #[test]
    fn a_previews_names_are_shown_as_a_card_shows_them_with_the_pairing_number() {
        let net = MemNetwork::new();
        let (mut a, mut b) = (machine(&net, "Alex"), machine(&net, "Bo"));
        // Names a card carries as another machine sent them: no control characters, at most 80 bytes.
        let pid = a.me.person_id.clone();
        a.book
            .set_name(&pid, &format!("Al\u{202e}ex\u{200b}{}", "x".repeat(60)));
        b.set_device_name(&format!("Bo{}", "y".repeat(78)));
        a.acknowledge(T0).unwrap();
        b.acknowledge(T0).unwrap();
        let friend = a.create_invite("friend", None, false, None, T0).unwrap();
        let v = steps(&mut b, &mut a, friend["code"].as_str().unwrap(), false);
        assert_eq!(
            v["offer"]["maker"]["name"].as_str().unwrap(),
            format!("Alex{}\u{2026}", "x".repeat(28)),
            "{v}"
        );
        let name = "S".repeat(80);
        let made = a
            .create_invite(
                "invitation",
                Some(json!({ "into": "device", "name": name })),
                false,
                None,
                T0,
            )
            .unwrap();
        let raw = made["code"].as_str().unwrap().to_string();
        let shown_ok = |s: &str| {
            s.chars().count() == 33 && s.ends_with('\u{2026}') && !s.chars().any(views::hidden)
        };
        let v = steps(&mut b, &mut a, &raw, false);
        let offer = &v["offer"];
        assert!(shown_ok(offer["target"]["name"].as_str().unwrap()), "{v}");
        let joined = steps(&mut b, &mut a, &raw, true);
        assert_eq!(joined["reply"], "pending", "{joined}");
        a.pump(T0).unwrap();
        let waiting = a.device_list().waiting;
        assert_eq!(
            waiting[0].pair_number,
            offer["pair_number"].as_str().unwrap(),
            "both computers show one number"
        );
        assert!(
            waiting[0].name.starts_with("Bo") && shown_ok(&waiting[0].name),
            "{}",
            waiting[0].name
        );
    }

    fn held_why(t: &Two) -> Vec<(u64, HoldWhy)> {
        t.a.hosted("c2")
            .unwrap()
            .held()
            .iter()
            .map(|h| (h.id, h.why))
            .collect()
    }

    /// Guest links (Nov 24): someone who is not a friend joins a shared chat on a link that lets them in at once, and their
    /// prompt waits for the owner (`AwaitingOwner`); once they are friends the next prompt is not held for the owner
    /// (it waits only for a folder, the negative control).
    #[test]
    fn a_stranger_on_a_guest_link_joins_at_once_and_their_prompt_waits_for_the_owner() {
        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        t.a.set_runner(true);
        let agents = [(
            "claude".to_string(),
            "Claude".to_string(),
            "claude".to_string(),
        )];
        t.a.host_chat("c2", "Docs", None, &agents, Mode::Ask, None, t.now)
            .unwrap();
        let into = json!({ "into": "chat", "chat_id": "c2" });
        let made =
            t.a.create_invite("invitation", Some(into), true, Some(24 * 3_600_000), t.now)
                .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let now = t.now;
        let (a, b) = (&mut t.a, &mut t.b);
        b.redeem_blocking(&code, true, now, || a.pump(now).unwrap())
            .unwrap();
        t.until("Bo is in without a yes", |t| {
            t.a.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo" && p["guest"] == true))
        });
        t.until("Bo is welcomed", |t| {
            t.b.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        let now = t.now;
        t.b.send(
            "c2",
            "@claude look at the docs",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
        t.until("the guest's prompt is held", |t| held_why(t).len() == 1);
        assert_eq!(
            held_why(&t)[0].1,
            HoldWhy::AwaitingOwner,
            "it waits for Alex"
        );
        t.friends();
        let now = t.now;
        t.b.send("c2", "@claude and now?", &["claude".into()], None, now)
            .unwrap();
        t.until("the friend's prompt reaches the runner", |t| {
            held_why(t).len() == 2
        });
        assert_eq!(
            held_why(&t)[1].1,
            HoldWhy::SinkUnavailable,
            "a friend waits only for a folder"
        );
    }

    /// A group chat shared from the app is hosted with no project folder here: the API says it needs one (status,
    /// chat status, an event when a prompt waits for it), picking it starts exactly the prompts that waited only for
    /// it, and a prompt the owner's policy holds keeps waiting for the owner's yes (the negative control).
    #[test]
    fn a_chat_without_a_folder_here_says_so_and_picking_one_starts_what_waited_for_it() {
        let mut t = two();
        t.a.set_runner(true);
        let agents = [(
            "claude".to_string(),
            "Claude".to_string(),
            "claude".to_string(),
        )];
        t.a.host_chat("c2", "Docs", None, &agents, Mode::Ask, None, t.now)
            .unwrap();
        let st = t.a.chat_status("c2").unwrap();
        assert_eq!(
            (
                st["needs_folder"].as_bool(),
                st["waiting_for_folder"].as_u64()
            ),
            (Some(true), Some(0))
        );
        assert_eq!(
            t.a.peers_status()["needs_folder"],
            json!([{ "chat_id": "c2", "title": "Docs", "waiting": 0 }])
        );
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c2", true, None, now).unwrap();
        t.until("Bo is welcomed", |t| {
            t.b.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        // Bo's machine runs none of this chat's agents: it needs no folder.
        assert_eq!(t.b.chat_status("c2").unwrap()["needs_folder"], false);
        // First the owner holds Bo's prompts: that one waits for Alex, whatever the folder.
        t.a.with_host("c2", |s, _| {
            let mut p = s.policy().clone();
            p.per_member.insert("bo".into(), seq_peer::Inbound::Hold);
            s.set_policy(p);
        })
        .unwrap();
        let now = t.now;
        t.b.send(
            "c2",
            "@claude first, held by the owner",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
        t.until("the first prompt is held", |t| held_why(t).len() == 1);
        t.a.with_host("c2", |s, _| s.set_policy(Policy::default()))
            .unwrap();
        let now = t.now;
        t.b.send(
            "c2",
            "@claude second, no folder yet",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
        t.until("the second prompt is held", |t| held_why(t).len() == 2);
        let held = held_why(&t);
        assert_eq!(held[0].1, HoldWhy::AwaitingOwner);
        assert_eq!(held[1].1, HoldWhy::SinkUnavailable);
        assert!(t.a.take_runs().is_empty(), "nothing runs without a folder");
        let st = t.a.chat_status("c2").unwrap();
        assert_eq!(
            (
                st["needs_folder"].as_bool(),
                st["waiting_for_folder"].as_u64(),
                st["held"].as_u64()
            ),
            (Some(true), Some(1), Some(2))
        );
        assert_eq!(
            t.a.peers_status()["needs_folder"],
            json!([{ "chat_id": "c2", "title": "Docs", "waiting": 1 }])
        );
        assert!(t
            .ea
            .iter()
            .any(|(n, v)| n == "peer://needs_folder" && v["chat_id"] == "c2" && v["waiting"] == 1));
        assert!(t.ea.iter().any(|(n, v)| n == "peer://held"
            && v["why"] == "sink_unavailable"
            && v["needs_folder"] == true));
        assert!(t.ea.iter().any(|(n, v)| n == "peer://held"
            && v["why"] == "awaiting_owner"
            && v["needs_folder"] == false));
        // Not a folder: refused, nothing starts.
        let missing = std::env::temp_dir().join("seq-no-such-folder-w16sec");
        assert_eq!(
            t.a.set_folder("c2", missing, t.now).unwrap_err(),
            "not a folder"
        );
        assert!(t.a.take_runs().is_empty());
        // The folder prompt's answer: the prompt that waited for it starts, in that folder; the held one stays.
        let dir = std::env::temp_dir();
        let r = t.a.set_folder("c2", dir.clone(), t.now).unwrap();
        assert_eq!(
            (
                r["released"].as_u64(),
                r["needs_folder"].as_bool(),
                r["waiting"].as_u64()
            ),
            (Some(1), Some(false), Some(0))
        );
        let runs = t.a.take_runs();
        assert_eq!(runs.len(), 1);
        assert!(runs[0].prompt.text.contains("second, no folder yet"));
        assert_eq!(runs[0].project.as_deref(), Some(dir.as_path()));
        assert_eq!(held_why(&t), vec![(held[0].0, HoldWhy::AwaitingOwner)]);
        assert_eq!(t.a.peers_status()["needs_folder"], json!([]));
        // Bo hears it was delivered.
        t.until("Bo's receipt says delivered", |t| {
            t.eb.iter().any(|(n, v)| {
                n == "peer://receipt" && v["chat_id"] == "c2" && v["state"]["state"] == "delivered"
            })
        });
    }

    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
    /// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
    fn uniq() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn store_bytes(dir: &std::path::Path) -> Vec<u8> {
        let mut all = vec![];
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_file() {
                all.extend(std::fs::read(p).unwrap());
            }
        }
        all
    }

    fn has(hay: &[u8], needle: &str) -> bool {
        hay.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    /// The app can close between storing a prompt and its run's first event. Such a run did nothing yet, so the next
    /// launch starts it; one that showed an event is never started a second time.
    #[test]
    fn a_run_the_app_closed_before_it_began_starts_at_the_next_launch_and_only_then() {
        let dir = tempfile::tempdir().unwrap();
        let net = MemNetwork::new();
        let vault = MemVault::default();
        let open = |at: i64| {
            let net = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
            let mut m = Machine::open(dir.path(), &vault, "Alex", f, at).unwrap();
            m.set_runner(true);
            m
        };
        let mut a = open(T0);
        a.acknowledge(T0).unwrap();
        let agents = [(
            "claude".to_string(),
            "Claude".to_string(),
            "claude".to_string(),
        )];
        let folder = Some(std::env::temp_dir());
        a.host_chat("c2", "Docs", folder, &agents, Mode::Ask, None, T0)
            .unwrap();
        a.send("c2", "@claude first", &["claude".into()], None, T0)
            .unwrap();
        a.pump(T0 + 20).unwrap();
        let first = a.take_runs();
        assert_eq!(first.len(), 1);
        // A runner took it and the app closed before the agent said anything.
        drop(a);
        let mut a = open(T0 + 1_000);
        let again = a.take_runs();
        assert_eq!(again, first, "the same run, with the same prompt");
        // Its first event is stored at once, with no pump in between.
        let hi = sequence_core::AgentEvent::Text {
            delta: "hi".into(),
            phase: None,
        };
        a.run_event("c2", &first[0].run, hi, T0 + 1_001);
        drop(a);
        let mut a = open(T0 + 2_000);
        assert!(
            a.take_runs().is_empty(),
            "a run that began is not started again"
        );
        // A second prompt that ran to its end does not come back either.
        a.send("c2", "@claude second", &["claude".into()], None, T0 + 2_001)
            .unwrap();
        a.pump(T0 + 2_020).unwrap();
        let second = a.take_runs();
        assert_eq!(second.len(), 1);
        a.run_failed("c2", &second[0].run, "no agent here", T0 + 2_030);
        a.pump(T0 + 2_040).unwrap();
        drop(a);
        assert!(open(T0 + 3_000).take_runs().is_empty());
    }

    /// A run that was working when the app closed cannot go on (its agent is gone) and must not start over (it may
    /// have acted). At the next launch it ends with the reason, on this machine and for the person who asked.
    #[test]
    fn a_run_cut_by_the_app_closing_ends_for_everyone_with_the_reason() {
        let (net, dir, vault) = (
            MemNetwork::new(),
            tempfile::tempdir().unwrap(),
            MemVault::default(),
        );
        let open = |at: i64| {
            let net = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
            Machine::open(dir.path(), &vault, "Alex", f, at).unwrap()
        };
        let (a, b) = (open(T0), machine(&net, "Bo"));
        let mut t = Two {
            a,
            b,
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        t.friends();
        hosted_with_bo(&mut t, "c2", Some(Mode::Auto));
        let r = bo_asks(&mut t, "c2", "@claude write it");
        let stream = |t: &Two, f: &dyn Fn(&Value) -> bool| {
            // What Bo's card shows: batches as they come, and the whole run when a snapshot replaces it.
            let mine = |(n, v): &(String, Value)| {
                (n == "peer://stream" || n == "peer://stream_reset") && v["run"] == json!(r.run)
            };
            t.eb.iter().filter(|e| mine(e)).any(|(_, v)| f(v))
        };
        // Several batches reach Bo before the app closes, so the earlier stream is well past its opening.
        for i in 0..6 {
            let delta = format!("part {i} ");
            let now = t.now;
            t.a.run_event(
                "c2",
                &r.run,
                sequence_core::AgentEvent::Text { delta, phase: None },
                now,
            );
            t.run(30);
        }
        t.until("Bo sees the run working", |t| {
            stream(t, &|v| v["events"].to_string().contains("part 5"))
        });
        assert!(!stream(&t, &|v| v["terminal"] == true));
        // The app closes (its store is released) and starts again.
        let closed = |t: &mut Two| {
            drop(std::mem::replace(
                &mut t.a,
                machine(&MemNetwork::new(), "-"),
            ))
        };
        t.now += 1_000;
        closed(&mut t);
        t.a = open(t.now);
        t.a.set_runner(true);
        assert!(
            t.a.take_runs().is_empty(),
            "a run that began is not started again"
        );
        t.until("Bo sees it end with the reason", |t| {
            stream(t, &|v| {
                v["terminal"] == true
                    && v["outcome"]["kind"] == "failed"
                    && v["outcome"]["reason"]
                        .to_string()
                        .contains("the app closed")
            })
        });
        // Said once: the next launch has nothing left to end, here or for Bo.
        t.now += 1_000;
        closed(&mut t);
        t.a = open(t.now);
        t.ea.clear();
        t.eb.clear();
        t.run(50);
        let again =
            |(n, v): &(String, Value)| n.starts_with("peer://stream") && v["run"] == json!(r.run);
        assert!(
            !t.ea.iter().chain(&t.eb).any(again),
            "{:?} {:?}",
            t.ea,
            t.eb
        );
    }

    /// Open codes do not survive a restart (the safest choice: a code and its token are never stored, so after a
    /// restart nothing answers them); the list shows each one as closed by the restart, with no secret kept, until it
    /// would have expired or the person dismisses it. The code itself redeems nothing any more.
    #[test]
    fn an_open_code_does_not_survive_a_restart_and_the_list_says_so() {
        let dir = Dir(std::env::temp_dir().join(format!(
            "seq-w16-codes-{}-{}",
            std::process::id(),
            uniq()
        )));
        let net = MemNetwork::new();
        let factory = |net: &MemNetwork| -> NetFactory {
            let net = net.clone();
            Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
        };
        let vault = MemVault::default();
        let mut a = Machine::open(&dir.0, &vault, "Alex", factory(&net), T0).unwrap();
        a.acknowledge(T0).unwrap();
        let kept = a.create_invite("friend", None, false, None, T0).unwrap();
        let gone = a.create_invite("friend", None, false, None, T0).unwrap();
        assert!(a.revoke_invite(gone["id"].as_str().unwrap(), T0));
        let id = kept["id"].as_str().unwrap().to_string();
        let code = kept["code"].as_str().unwrap().to_string();
        a.pump(T0 + 20).unwrap();
        drop(a);
        // Nothing that redeems a code is on disk: not the code, in any spelling, nor its link.
        let bytes = store_bytes(&dir.0);
        assert!(has(&bytes, &id), "positive control: the store holds its id");
        for secret in [
            code.clone(),
            code.replace('-', ""),
            format!("sequence://join/{code}"),
        ] {
            assert!(!has(&bytes, &secret), "{secret} was stored");
        }
        let t1 = T0 + 60_000;
        let mut a = Machine::open(&dir.0, &vault, "Alex", factory(&net), t1).unwrap();
        let list = a.list_invites();
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0]["id"], json!(id));
        assert_eq!(list[0]["state"]["state"], "restarted");
        assert!(list[0].get("code").is_none());
        assert!(a.take_events().iter().any(|(n, v)| n == "peers://invite"
            && v["id"] == json!(id)
            && v["state"] == "restarted"));
        // Nobody gets in with it now: Bo's redemption is not accepted, nor waiting for a yes.
        let mut b = machine(&net, "Bo");
        b.acknowledge(t1).unwrap();
        let got = b.redeem_blocking(&code, true, t1, || a.pump(t1).unwrap());
        assert!(
            got.as_ref().map_or(true, |v| v["reply"] != "accepted"
                && v["reply"] != "pending"),
            "{got:?}"
        );
        assert!(a.pending_joins().is_empty());
        // Dismissed, it is gone for good.
        assert!(!a.revoke_invite(&id, t1));
        assert_eq!(a.list_invites(), json!([]));
        drop(a);
        let a = Machine::open(&dir.0, &vault, "Alex", factory(&net), t1 + 1).unwrap();
        assert_eq!(a.list_invites(), json!([]));
        drop(a);
        // And one not dismissed is gone once it would have expired.
        let mut a = Machine::open(&dir.0, &vault, "Alex", factory(&net), t1 + 2).unwrap();
        let x = a
            .create_invite("friend", None, false, Some(10 * 60_000), t1 + 2)
            .unwrap();
        drop(a);
        let a = Machine::open(&dir.0, &vault, "Alex", factory(&net), t1 + 3).unwrap();
        assert_eq!(a.list_invites()[0]["id"], x["id"]);
        drop(a);
        let a = Machine::open(&dir.0, &vault, "Alex", factory(&net), t1 + 2 + 10 * 60_000).unwrap();
        assert_eq!(a.list_invites(), json!([]));
    }

    /// Port mapping is off until the person turns it on; the network starts without it, restarts with it when it is
    /// turned on, and a settings record stored before the switch existed reads as off.
    #[test]
    fn port_mapping_is_off_until_the_person_turns_it_on() {
        let net = MemNetwork::new();
        let seen: std::sync::Arc<sequence_core::sync::Mutex<Vec<bool>>> = Default::default();
        let s2 = seen.clone();
        let f: NetFactory = Box::new(move |id, s| {
            s2.lock().unwrap().push(s.port_mapping);
            Ok(Box::new(net.join(id.key())) as Box<dyn Net>)
        });
        let mut m = Machine::with_db(
            PeerDb::memory().unwrap(),
            &MemVault::default(),
            "Alex",
            f,
            T0,
        )
        .unwrap();
        assert_eq!(m.peers_status()["port_mapping"], false);
        assert!(
            seen.lock().unwrap().is_empty(),
            "no network before first use"
        );
        m.acknowledge(T0).unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![false], "first use: still off");
        let mut s = m.settings.clone();
        s.port_mapping = true;
        let st = m.set_settings(s).unwrap();
        assert_eq!(st["port_mapping"], true);
        assert_eq!(
            st["mapping"],
            Value::Null,
            "the in-memory network maps nothing"
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![false, true],
            "restarted with it on"
        );
        let old: super::super::machine::PeersSettings = serde_json::from_value(
            json!({ "relays": "public", "lan_discovery": false, "dns_discovery": false }),
        )
        .unwrap();
        assert!(!old.port_mapping);
        // The app's exit closes the network for good.
        m.shutdown();
        assert_eq!(m.peers_status()["link"], "offline");
        assert_eq!(seen.lock().unwrap().len(), 2, "nothing started it again");
    }

    /// Without a runner (or with its queue full) a picked folder starts nothing: the prompt stays held (fail closed).
    #[test]
    fn a_folder_starts_nothing_on_a_machine_that_runs_no_agents() {
        let mut t = two();
        let agents = [(
            "claude".to_string(),
            "Claude".to_string(),
            "claude".to_string(),
        )];
        t.a.host_chat("c2", "Docs", None, &agents, Mode::Ask, None, t.now)
            .unwrap();
        let now = t.now;
        t.a.send("c2", "@claude mine", &["claude".into()], None, now)
            .unwrap();
        assert_eq!(held_why(&t).len(), 1);
        let r = t.a.set_folder("c2", std::env::temp_dir(), t.now).unwrap();
        assert_eq!(r["released"], 0);
        assert!(t.a.take_runs().is_empty());
        assert_eq!(held_why(&t)[0].1, HoldWhy::SinkUnavailable);
        // Positive control: with the runner on, the same folder starts it.
        t.a.set_runner(true);
        let r = t.a.set_folder("c2", std::env::temp_dir(), t.now).unwrap();
        assert_eq!(r["released"], 1);
        assert_eq!(t.a.take_runs().len(), 1);
    }

    /// Alex hosts `chat` with his Claude and a folder here, invites Bo with `mode` (or none), and Bo is in.
    /// Share-thread S3: on the host, a member's line is theirs to keep in the shared thread under their name; the
    /// owner's own line is the thread's already, and a chat this machine does not host keeps nothing.
    #[test]
    fn a_members_line_is_kept_under_their_name_and_the_owners_is_not() {
        let mut t = two();
        hosted_with_bo(&mut t, "c2", Some(Mode::Ask));
        let owner = t.a.hosted("c2").unwrap().person().to_string();
        assert_eq!(t.a.shared_line_author("c2", "bo").as_deref(), Some("Bo"));
        assert_eq!(t.a.shared_line_author("c2", &owner), None);
        assert_eq!(
            t.a.shared_line_author("c2", "claude"),
            None,
            "an agent's line"
        );
        assert_eq!(
            t.b.shared_line_author("c2", "bo"),
            None,
            "Bo's machine does not host it"
        );
    }

    /// Share-thread S2: the owner's own turn on a shared thread reaches the member live, prompt first, then the
    /// run's events through the same stream a peer-prompted run uses; it starts no peer run of its own. A chat that
    /// is not hosted here, or a provider no agent member runs, streams nothing.
    #[test]
    fn the_owners_own_turn_on_a_shared_thread_streams_to_the_member() {
        let mut t = two();
        hosted_with_bo(&mut t, "c2", Some(Mode::Ask));
        let now = t.now;
        assert_eq!(t.a.own_run_started("nope", "claude", "t1", "x", now), None);
        assert_eq!(t.a.own_run_started("c2", "codex", "t1", "x", now), None);
        let run =
            t.a.own_run_started("c2", "claude", "t1", "fix the nightly build", now)
                .expect("the thread is shared and claude is its agent");
        t.a.run_event(
            "c2",
            &run,
            sequence_core::AgentEvent::Text {
                delta: "The nightly build is green.".into(),
                phase: None,
            },
            now,
        );
        t.a.run_event(
            "c2",
            &run,
            sequence_core::AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
        let bo_saw = |t: &Two, needle: &str| {
            t.eb.iter().any(|(n, v)| {
                n.starts_with("peer://stream")
                    && v["run"] == json!(run)
                    && v.to_string().contains(needle)
            })
        };
        t.until("Bo sees the owner's run", |t| {
            bo_saw(t, "nightly build is green")
        });
        t.until("Bo sees the owner's prompt", |t| {
            t.eb.iter().any(|(n, v)| {
                n == "peer://message" && v.to_string().contains("fix the nightly build")
            })
        });
        assert!(
            t.a.take_runs().is_empty(),
            "the owner's prompt starts no peer run"
        );
    }

    fn hosted_with_bo(t: &mut Two, chat: &str, mode: Option<Mode>) {
        t.a.set_runner(true);
        let agents = [(
            "claude".to_string(),
            "Claude Code".to_string(),
            "claude".to_string(),
        )];
        t.a.host_chat(
            chat,
            "Docs",
            Some(std::env::temp_dir()),
            &agents,
            Mode::Auto,
            None,
            t.now,
        )
        .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat_as(chat, &kb, mode, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite(chat, true, None, now).unwrap();
        t.until("Bo is welcomed", |t| {
            t.b.members(chat)
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
    }

    fn bo_asks(t: &mut Two, chat: &str, text: &str) -> RunRequest {
        let now = t.now;
        t.b.send(chat, text, &["claude".into()], None, now).unwrap();
        let mut got = None;
        for _ in 0..500 {
            t.run(1);
            if let Some(r) = t.a.take_runs().into_iter().next() {
                got = Some(r);
                break;
            }
        }
        got.expect("Bo's prompt reached Alex's runner")
    }

    /// Wave 18: the owner picks each person's mode when adding them, sees it in the
    /// roster, changes it there, and the next run uses it; nobody else sets it, from any machine.
    #[test]
    fn the_owner_picks_a_persons_mode_when_inviting_them_and_changes_it_from_the_roster() {
        let mut t = two();
        hosted_with_bo(&mut t, "c3", Some(Mode::Skip));
        let bo = |t: &Two, c: &str| {
            t.a.members(c)
                .unwrap()
                .into_iter()
                .find(|p| p["id"] == "bo")
                .unwrap()
        };
        assert_eq!(
            (
                bo(&t, "c3")["mode"].clone(),
                bo(&t, "c3")["mode_set"].clone()
            ),
            (json!("skip"), json!(true))
        );
        let alex = t.a.members("c3").unwrap()[0].clone();
        assert_eq!(
            (
                alex["role"].clone(),
                alex["mode"].clone(),
                alex["me"].clone()
            ),
            (json!("owner"), Value::Null, json!(true))
        );
        assert_eq!(
            bo(&t, "c3")["me"],
            false,
            "the view says which person is this machine's"
        );
        let run = bo_asks(&mut t, "c3", "@claude ship it");
        assert_eq!(run.prompt.settings.mode, Mode::Skip);
        assert_eq!(run.prompt.from, "bo");
        // From the roster: Auto now, and Bo's next prompt runs with it.
        t.a.set_mode("c3", "bo", Mode::Auto, t.now).unwrap();
        assert_eq!(bo(&t, "c3")["mode"], "auto");
        t.until("Bo's copy has it", |t| {
            t.b.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo" && p["mode"] == "auto"))
        });
        let run = bo_asks(&mut t, "c3", "@claude again");
        assert_eq!(run.prompt.settings.mode, Mode::Auto);
        // Bo cannot set his own, from his machine, by either path.
        assert_eq!(
            t.b.set_mode("c3", "bo", Mode::Skip, t.now).unwrap_err(),
            "only the chat's owner sets a person's permission mode"
        );
        let now = t.now;
        t.b.member_op(
            "c3",
            MemberOp::SetAccess {
                member_id: "bo".into(),
                access: Access {
                    history: true,
                    mode: Some(Mode::Skip),
                },
            },
            now,
        )
        .unwrap();
        t.until("the host refused Bo's request", |t| {
            t.eb.iter().any(|(n, v)| {
                n == "peer://receipt" && v["chat_id"] == "c3" && v["state"]["state"] == "refused"
            })
        });
        assert_eq!(bo(&t, "c3")["mode"], "auto");
        // The negative control for the invite: one without a mode gives the fallback, Ask.
        hosted_with_bo(&mut t, "c4", None);
        assert_eq!(
            (
                bo(&t, "c4")["mode"].clone(),
                bo(&t, "c4")["mode_set"].clone()
            ),
            (json!("ask"), json!(false))
        );
        let run = bo_asks(&mut t, "c4", "@claude look");
        assert_eq!(run.prompt.settings.mode, Mode::Ask);
        // The roster says whose each agent is: the host's only Claude needs no owner chip.
        let claude =
            t.a.members("c3")
                .unwrap()
                .into_iter()
                .find(|p| p["id"] == "claude")
                .unwrap();
        assert_eq!(
            (
                claude["owner"].clone(),
                claude["owner_name"].clone(),
                claude["owner_chip"].clone()
            ),
            (json!("alex"), json!("Alex"), json!(false))
        );
    }

    /// Ticket 443: a run keeps its prompt's root, so the calls its answer makes can sign it.
    #[test]
    fn a_run_keeps_the_root_of_the_prompt_that_started_it() {
        let mut t = two();
        hosted_with_bo(&mut t, "c9", Some(Mode::Ask));
        let run = bo_asks(&mut t, "c9", "@claude push the fix");
        assert_eq!(
            run.prompt.root_run, run.run,
            "a person's call is its own root"
        );
        assert_eq!(t.a.active_root_run("c9", &run.run), Some(run.run.as_str()));
    }

    /// Wave 18: the person who asked writes on the approval's thread, the owner reads and
    /// answers it; the thread never answers the approval, and it is not history.
    #[test]
    fn a_note_on_a_waiting_approval_reaches_the_owner_and_answers_nothing() {
        let mut t = two();
        hosted_with_bo(&mut t, "c3", Some(Mode::Ask));
        let run = bo_asks(&mut t, "c3", "@claude push the fix");
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Approval {
                id: "ap1".into(),
                label: "Bash: git push".into(),
                tool: "Bash".into(),
                input: json!({ "command": "git push" }),
            },
            now,
        );
        let r = run.run.clone();
        t.until("Bo's machine knows the approval waits", |t| {
            t.b.approvals("c3")
                .is_ok_and(|a| a.len() == 1 && a[0]["run"] == r.as_str())
        });
        let now = t.now;
        let sent =
            t.b.approval_note("c3", &run.run, "ap1", "I need it to ship the fix", now)
                .unwrap();
        assert!(sent["seq"].is_u64());
        t.until("Alex sees the note", |t| {
            t.ea.iter()
                .any(|(n, v)| n == "peer://approval_note" && v["from"] == "bo")
        });
        let note =
            t.ea.iter()
                .find(|(n, _)| n == "peer://approval_note")
                .unwrap()
                .1
                .clone();
        assert_eq!(
            (
                note["id"].clone(),
                note["from_name"].clone(),
                note["text"].clone()
            ),
            (
                json!("ap1"),
                json!("Bo"),
                json!("I need it to ship the fix")
            )
        );
        // Alex answers on the thread; Bo reads it.
        let now = t.now;
        t.a.approval_note("c3", &run.run, "ap1", "Only to your branch", now)
            .unwrap();
        t.until("Bo reads Alex's answer", |t| {
            t.eb.iter()
                .any(|(n, v)| n == "peer://approval_note" && v["from"] == "alex")
        });
        // Still waiting: notes are talk (the machine has no way to answer an approval at all: the hub does, on a click).
        let open = t.a.approvals("c3").unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0]["notes"].as_array().unwrap().len(), 2);
        assert!(t.a.take_runs().is_empty(), "a note starts no run");
        // Not history, on either machine.
        let said = |m: &Machine| json!(m.messages("c3", 100).unwrap()).to_string();
        assert!(
            said(&t.a).contains("push the fix"),
            "the control: the prompt is history"
        );
        assert!(!said(&t.a).contains("I need it to ship"));
        assert!(!said(&t.a).contains("Only to your branch"));
        assert!(!said(&t.b).contains("I need it to ship"));
        // Alex's own answer (his click, through the hub, streamed as the run's event) closes the thread.
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::ApprovalResolved {
                id: "ap1".into(),
                decision: sequence_core::approval::Decision::Deny,
            },
            now,
        );
        t.until("Bo's machine closes it", |t| {
            t.b.approvals("c3").is_ok_and(|a| a.is_empty())
        });
        let now = t.now;
        assert!(t
            .b
            .approval_note("c3", &run.run, "ap1", "too late", now)
            .unwrap_err()
            .contains("bad_approval"));
    }

    /// Lane-e ticket 295: a run's answer the chat refuses to post (here: over the size cap) is not swallowed. The
    /// run's card ends failed with the plain line and the refusal's raw detail under it, on the machine that ran
    /// it and across the chat, and the machine's status names it. The refused text never lands in the chat.
    #[test]
    fn a_refused_answer_post_fails_the_run_card_instead_of_vanishing() {
        use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
        use seq_peer::wire::MAX_TEXT_BYTES;
        let mut t = two();
        hosted_with_bo(&mut t, "c3", Some(Mode::Auto));
        let big = "x".repeat(MAX_TEXT_BYTES + 1);
        let over = |m: &mut Machine, run: &str, now: i64| {
            m.run_event(
                "c3",
                run,
                sequence_core::AgentEvent::Text {
                    delta: big.clone(),
                    phase: None,
                },
                now,
            );
            m.set_run_outcome(
                "c3",
                run,
                PeerOutcome {
                    kind: PeerOutcomeKind::Finished,
                    reason: None,
                },
            );
            m.run_event(
                "c3",
                run,
                sequence_core::AgentEvent::Exit {
                    code: Some(0),
                    duration_ms: 1,
                    stderr_tail: String::new(),
                    termination: None,
                },
                now,
            );
        };
        let failed_card = |evs: &[(String, Value)], run: &str| {
            evs.iter().any(|(n, v)| {
                n == "peer://stream"
                    && v["run"].as_str().is_some_and(|r| r.ends_with(run))
                    && v["outcome"]["kind"] == "failed"
                    && v["outcome"]["reason"].as_str().is_some_and(|r| {
                        r.starts_with("The agent's answer could not be posted to the chat.\n")
                            && r.contains("too_large")
                    })
            })
        };

        // The host's own agent: its refused post fails the card on both machines.
        let run = bo_asks(&mut t, "c3", "@claude write it all");
        let now = t.now;
        over(&mut t.a, &run.run, now);
        t.until(
            "both cards say the host agent's answer could not be posted",
            |t| failed_card(&t.ea, &run.run) && failed_card(&t.eb, &run.run),
        );
        assert!(t.a.peers_status()["last_error"]
            .as_str()
            .is_some_and(|e| e.contains("could not be posted")));
        let said = |m: &Machine| json!(m.messages("c3", 100).unwrap()).to_string();
        let tail = "x".repeat(200);
        assert!(!said(&t.a).contains(&tail), "the refused text never lands");
        assert!(!said(&t.b).contains(&tail), "the refused text never lands");

        // The member's own agent, run on Bo's machine: the same refusal, surfaced the same way.
        let codex = ChatMember::agent(
            "codex-bo",
            "Codex",
            "codex",
            AgentOrigin::LocalOf { owner: "bo".into() },
        );
        let now = t.now;
        t.b.member_op(
            "c3",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
        t.until("the host added Bo's agent", |t| {
            t.a.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "codex-bo"))
        });
        t.b.set_runner(true);
        let now = t.now;
        t.b.set_folder("c3", std::env::temp_dir(), now).unwrap();
        let now = t.now;
        t.a.send(
            "c3",
            "@codex-bo say plenty",
            &["codex-bo".into()],
            None,
            now,
        )
        .unwrap();
        let mut brun = None;
        for _ in 0..500 {
            t.run(1);
            if let Some(r) = t.b.take_runs().into_iter().next() {
                brun = Some(r);
                break;
            }
        }
        let brun = brun.expect("Bo's runner got the prompt");
        let now = t.now;
        over(&mut t.b, &brun.run, now);
        t.until(
            "both cards say Bo's agent's answer could not be posted",
            |t| failed_card(&t.ea, &brun.run) && failed_card(&t.eb, &brun.run),
        );
        assert!(t.b.peers_status()["last_error"]
            .as_str()
            .is_some_and(|e| e.contains("could not be posted")));
        assert!(!said(&t.a).contains(&tail), "the refused text never lands");
        assert!(!said(&t.b).contains(&tail), "the refused text never lands");
    }

    /// Lane-e ticket 207: `peer_search` reads the chat's kept history best-match-first — any query word may match
    /// (the turn engine's rule), more of them ranks higher, the newer entry breaks a tie, and the limit applies
    /// after ranking. What it reads is only what this machine may see: a side thread's entries are stored for its
    /// people alone (`host_history`), so search can never return one to anyone else.
    #[test]
    fn search_finds_the_best_match_first_in_the_kept_history() {
        let mut t = two();
        t.a.host_chat("c9", "Search", None, &[], Mode::Ask, None, t.now)
            .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c9", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c9", true, None, now).unwrap();
        t.until("Bo is in the chat", |t| {
            t.b.members("c9")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        for text in [
            "the deploy checklist lives in the runbook",
            "lunch at noon",
            "deploy the runbook fix tomorrow",
            "runbook only",
        ] {
            let now = t.now;
            t.a.send("c9", text, &[], None, now).unwrap();
            t.run(2);
        }
        t.until("Bo's history holds them all", |t| {
            let said = json!(t.b.messages("c9", 100).unwrap()).to_string();
            [
                "deploy checklist",
                "lunch at noon",
                "runbook fix",
                "runbook only",
            ]
            .iter()
            .all(|w| said.contains(w))
        });
        let hits = t.b.search("c9", "deploy runbook", 10).unwrap();
        let texts: Vec<&str> = hits.iter().filter_map(|h| h["text"].as_str()).collect();
        assert_eq!(
            texts,
            [
                "deploy the runbook fix tomorrow",
                "the deploy checklist lives in the runbook",
                "runbook only"
            ],
            "two-term matches newest first, then the one-term match"
        );
        assert_eq!(t.b.search("c9", "deploy runbook", 2).unwrap().len(), 2);
        // An empty query reads the newest kept entries, like an unfiltered history tail.
        let recent = t.b.search("c9", "", 2).unwrap();
        assert_eq!(recent[0]["text"], "runbook only");
        assert_eq!(recent[1]["text"], "deploy the runbook fix tomorrow");
        assert!(t.a.search("no-such-chat", "deploy", 5).is_err());
    }

    /// Lane-e ticket 300: a run event the chat refuses to stream (the roster turned on the run mid-flight, or the
    /// run cap) does not vanish quietly: the run's card gets an error line on the machine that runs it — the plain
    /// line first, the refusal's raw detail under it — and `peers_status` names it. Once per run; streaming goes on
    /// trying, and the refused events still show on this machine's own card.
    #[test]
    fn a_refused_run_event_is_noted_on_the_run_instead_of_vanishing() {
        let mut t = two();
        hosted_with_bo(&mut t, "c3", Some(Mode::Auto));
        let noted = |evs: &[(String, Value)], run: &str| {
            evs.iter()
                .filter(|(n, v)| {
                    n == "peer://stream"
                        && v["run"].as_str().is_some_and(|r| r.ends_with(run))
                        && v["events"].as_array().is_some_and(|es| {
                            es.iter().any(|e| {
                                e["type"] == "error"
                                    && e["message"].as_str().is_some_and(|m| {
                                        m.starts_with(
                                            "Some of this run's events could not reach the chat.\n",
                                        ) && m.contains("bad_sender")
                                    })
                            })
                        })
                })
                .count()
        };

        // The host's own agent: the owner removes it mid-run; the next event is refused.
        let run = bo_asks(&mut t, "c3", "@claude go");
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "half way".into(),
                phase: None,
            },
            now,
        );
        t.until("Bo saw the run start", |t| {
            t.eb.iter().any(|(n, v)| {
                n == "peer://stream" && v["run"].as_str().is_some_and(|r| r.ends_with(&run.run))
            })
        });
        let now = t.now;
        t.a.member_op(
            "c3",
            MemberOp::Remove {
                member_id: "claude".into(),
            },
            now,
        )
        .unwrap();
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "gone".into(),
                phase: None,
            },
            now,
        );
        t.run(2);
        assert_eq!(
            noted(&t.ea, &run.run),
            1,
            "the refusal is an error line on the run, once"
        );
        assert!(t.a.peers_status()["last_error"]
            .as_str()
            .is_some_and(|e| e.contains("could not reach the chat")));
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "still gone".into(),
                phase: None,
            },
            now,
        );
        t.run(2);
        assert_eq!(noted(&t.ea, &run.run), 1, "once, not a line per event");

        // The member's own agent, run on Bo's machine: the same refusal, noted the same way on Bo's.
        let codex = ChatMember::agent(
            "codex-bo",
            "Codex",
            "codex",
            AgentOrigin::LocalOf { owner: "bo".into() },
        );
        let now = t.now;
        t.b.member_op(
            "c3",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
        t.until("the host added Bo's agent", |t| {
            t.a.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "codex-bo"))
        });
        t.b.set_runner(true);
        let now = t.now;
        t.b.set_folder("c3", std::env::temp_dir(), now).unwrap();
        let now = t.now;
        t.a.send(
            "c3",
            "@codex-bo say plenty",
            &["codex-bo".into()],
            None,
            now,
        )
        .unwrap();
        let mut brun = None;
        for _ in 0..500 {
            t.run(1);
            if let Some(r) = t.b.take_runs().into_iter().next() {
                brun = Some(r);
                break;
            }
        }
        let brun = brun.expect("Bo's runner got the prompt");
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Text {
                delta: "half way".into(),
                phase: None,
            },
            now,
        );
        t.until("the host saw Bo's run start", |t| {
            t.ea.iter().any(|(n, v)| {
                n == "peer://stream" && v["run"].as_str().is_some_and(|r| r.ends_with(&brun.run))
            })
        });
        let now = t.now;
        t.a.member_op(
            "c3",
            MemberOp::Remove {
                member_id: "codex-bo".into(),
            },
            now,
        )
        .unwrap();
        t.until("Bo's roster dropped its agent", |t| {
            t.b.members("c3")
                .is_ok_and(|m| !m.iter().any(|p| p["id"] == "codex-bo"))
        });
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Text {
                delta: "gone".into(),
                phase: None,
            },
            now,
        );
        t.run(2);
        assert_eq!(noted(&t.eb, &brun.run), 1);
        assert!(t.b.peers_status()["last_error"]
            .as_str()
            .is_some_and(|e| e.contains("could not reach the chat")));
    }

    /// Lane-e ticket 318: a run whose stream was refused mid-flight ends saying so — its terminal batch carries a
    /// `stream_broke` flag (absent means clean), so remote cards get the same line the runner's card already had,
    /// not a silent success. A peer that does not know the field folds the batch as before. Here the roster turns
    /// the agent away mid-run and back before the end, so the run still finishes.
    #[test]
    fn a_run_that_broke_its_stream_marks_its_terminal_batch() {
        use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
        let mut t = two();
        hosted_with_bo(&mut t, "c3", Some(Mode::Auto));
        fn terminal<'a>(evs: &'a [(String, Value)], run: &str) -> Option<&'a (String, Value)> {
            evs.iter().find(|(n, v)| {
                n == "peer://stream"
                    && v["run"].as_str().is_some_and(|r| r.ends_with(run))
                    && v["terminal"].as_bool() == Some(true)
            })
        }
        let finish = |m: &mut Machine, run: &str, now: i64| {
            m.set_run_outcome(
                "c3",
                run,
                PeerOutcome {
                    kind: PeerOutcomeKind::Finished,
                    reason: None,
                },
            );
            m.run_event(
                "c3",
                run,
                sequence_core::AgentEvent::Exit {
                    code: Some(0),
                    duration_ms: 1,
                    stderr_tail: String::new(),
                    termination: None,
                },
                now,
            );
        };

        // The host's own agent, removed mid-run then restored: it ends Finished on the wire but flagged.
        let run = bo_asks(&mut t, "c3", "@claude go");
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "half way".into(),
                phase: None,
            },
            now,
        );
        t.until("Bo saw the run start", |t| {
            t.eb.iter().any(|(n, v)| {
                n == "peer://stream" && v["run"].as_str().is_some_and(|r| r.ends_with(&run.run))
            })
        });
        let now = t.now;
        t.a.member_op(
            "c3",
            MemberOp::Remove {
                member_id: "claude".into(),
            },
            now,
        )
        .unwrap();
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "gone".into(),
                phase: None,
            },
            now,
        );
        let now = t.now;
        let claude = ChatMember::agent(
            "claude",
            "Claude Code",
            "claude",
            AgentOrigin::LocalOf {
                owner: "alex".into(),
            },
        );
        t.a.member_op(
            "c3",
            MemberOp::AddAgent {
                member: claude,
                attribution: None,
            },
            now,
        )
        .unwrap();
        let now = t.now;
        finish(&mut t.a, &run.run, now);
        t.until("Bo's terminal batch flags the broke stream", |t| {
            terminal(&t.eb, &run.run)
                .is_some_and(|(_, v)| v["stream_broke"].as_bool() == Some(true))
        });
        let (_, v) = terminal(&t.eb, &run.run).unwrap();
        assert_eq!(
            v["outcome"]["kind"], "finished",
            "the flag is a note on the end, not a new verdict"
        );

        // Absent means clean: a run that streamed whole ends without the flag.
        let clean = bo_asks(&mut t, "c3", "@claude again");
        let now = t.now;
        finish(&mut t.a, &clean.run, now);
        t.until("Bo sees the clean run end", |t| {
            terminal(&t.eb, &clean.run).is_some()
        });
        let (_, v) = terminal(&t.eb, &clean.run).unwrap();
        assert!(v["stream_broke"].as_bool() != Some(true));
        assert_eq!(v["outcome"]["kind"], "finished");

        // The member's own agent on Bo's machine: the flag re-streams through the host to Alex's card.
        let codex = ChatMember::agent(
            "codex-bo",
            "Codex",
            "codex",
            AgentOrigin::LocalOf { owner: "bo".into() },
        );
        let now = t.now;
        t.b.member_op(
            "c3",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
        t.until("the host added Bo's agent", |t| {
            t.a.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "codex-bo"))
        });
        t.b.set_runner(true);
        let now = t.now;
        t.b.set_folder("c3", std::env::temp_dir(), now).unwrap();
        let now = t.now;
        t.a.send(
            "c3",
            "@codex-bo say plenty",
            &["codex-bo".into()],
            None,
            now,
        )
        .unwrap();
        let mut brun = None;
        for _ in 0..500 {
            t.run(1);
            if let Some(r) = t.b.take_runs().into_iter().next() {
                brun = Some(r);
                break;
            }
        }
        let brun = brun.expect("Bo's runner got the prompt");
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Text {
                delta: "half way".into(),
                phase: None,
            },
            now,
        );
        t.until("the host saw Bo's run start", |t| {
            t.ea.iter().any(|(n, v)| {
                n == "peer://stream" && v["run"].as_str().is_some_and(|r| r.ends_with(&brun.run))
            })
        });
        let now = t.now;
        t.a.member_op(
            "c3",
            MemberOp::Remove {
                member_id: "codex-bo".into(),
            },
            now,
        )
        .unwrap();
        t.until("Bo's roster dropped its agent", |t| {
            t.b.members("c3")
                .is_ok_and(|m| !m.iter().any(|p| p["id"] == "codex-bo"))
        });
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Text {
                delta: "gone".into(),
                phase: None,
            },
            now,
        );
        let now = t.now;
        let codex = ChatMember::agent(
            "codex-bo",
            "Codex",
            "codex",
            AgentOrigin::LocalOf { owner: "bo".into() },
        );
        t.b.member_op(
            "c3",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
        t.until("Bo's roster has its agent back", |t| {
            t.b.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "codex-bo"))
        });
        let now = t.now;
        finish(&mut t.b, &brun.run, now);
        t.until("Alex's terminal batch flags the broke stream", |t| {
            terminal(&t.ea, &brun.run)
                .is_some_and(|(_, v)| v["stream_broke"].as_bool() == Some(true))
        });
        let (_, v) = terminal(&t.ea, &brun.run).unwrap();
        assert_eq!(v["outcome"]["kind"], "finished");
    }

    /// Lane-e ticket 304: a run says it is in progress the moment its machine takes it — an empty opening batch on
    /// the run's stream, before the first event — so remote members' cards read Working while it goes and the
    /// terminal fold clears the signal. The opening batch is a plain stream batch: a peer that does not know it
    /// folds an empty update, never a wrong state. The runner's own card opens the same way (`local`).
    #[test]
    fn a_run_announces_in_progress_to_remote_members_and_clears_on_the_terminal_fold() {
        use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
        fn run3(t: &mut Two, c: &mut Machine, ec: &mut Vec<(String, Value)>, rounds: usize) {
            for _ in 0..rounds {
                t.now += 20;
                t.a.pump(t.now).unwrap();
                t.b.pump(t.now).unwrap();
                c.pump(t.now).unwrap();
                t.ea.extend(t.a.take_events());
                t.eb.extend(t.b.take_events());
                ec.extend(c.take_events());
            }
        }
        fn until3(
            t: &mut Two,
            c: &mut Machine,
            ec: &mut Vec<(String, Value)>,
            what: &str,
            done: impl Fn(&Two, &[(String, Value)]) -> bool,
        ) {
            for _ in 0..1500 {
                if done(t, ec) {
                    return;
                }
                run3(t, c, ec, 1);
            }
            panic!("never happened: {what}");
        }
        let announced = |evs: &[(String, Value)], run: &str, local: bool| {
            evs.iter().any(|(n, v)| {
                n == "peer://stream"
                    && v["run"].as_str().is_some_and(|r| r.ends_with(run))
                    && v["events"].as_array().is_some_and(|es| es.is_empty())
                    && v["terminal"].as_bool() != Some(true)
                    && v["local"].as_bool().unwrap_or(false) == local
            })
        };
        let folded = |evs: &[(String, Value)], run: &str| {
            evs.iter().any(|(n, v)| {
                n == "peer://stream"
                    && v["run"].as_str().is_some_and(|r| r.ends_with(run))
                    && v["terminal"].as_bool() == Some(true)
                    && v["outcome"]["kind"] == "finished"
            })
        };

        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        let mut c = machine(&net, "Cy");
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        c.acknowledge(T0).unwrap();
        t.friends();
        hosted_with_bo(&mut t, "c3", Some(Mode::Auto));
        // Cy is no friend: an invitation code into the chat lets it in to watch.
        let made =
            t.a.create_invite(
                "invitation",
                Some(json!({ "into": "chat", "chat_id": "c3" })),
                true,
                None,
                t.now,
            )
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let now = t.now;
        let r = c
            .redeem_blocking(&code, true, now, || {
                t.a.pump(now).unwrap();
                t.b.pump(now).unwrap();
            })
            .unwrap();
        assert_eq!(r["reply"], "accepted", "{r}");
        let mut ec: Vec<(String, Value)> = vec![];
        until3(&mut t, &mut c, &mut ec, "Cy is in the chat", |t, _| {
            t.b.members("c3")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "cy"))
        });

        // The host's own agent: Bo's prompt queues a run on Alex's machine. Before any event, both members' cards
        // open on it; the runner's own card opens too.
        let run = bo_asks(&mut t, "c3", "@claude check it");
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "remote cards open on the host's run before its first event",
            |t, ec| {
                announced(&t.ea, &run.run, true)
                    && announced(&t.eb, &run.run, false)
                    && announced(ec, &run.run, false)
            },
        );
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Text {
                delta: "checking".into(),
                phase: None,
            },
            now,
        );
        t.a.set_run_outcome(
            "c3",
            &run.run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        let now = t.now;
        t.a.run_event(
            "c3",
            &run.run,
            sequence_core::AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "the terminal fold clears the host's run",
            |t, ec| folded(&t.eb, &run.run) && folded(ec, &run.run),
        );

        // The member's own agent, run on Bo's machine: the host hears the opening batch and re-streams it, so a
        // member that is not the runner and not the host sees the run in progress the same way.
        let codex = ChatMember::agent(
            "codex-bo",
            "Codex",
            "codex",
            AgentOrigin::LocalOf { owner: "bo".into() },
        );
        let now = t.now;
        t.b.member_op(
            "c3",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "the host added Bo's agent",
            |t, _| {
                t.a.members("c3")
                    .is_ok_and(|m| m.iter().any(|p| p["id"] == "codex-bo"))
            },
        );
        t.b.set_runner(true);
        let now = t.now;
        t.b.set_folder("c3", std::env::temp_dir(), now).unwrap();
        let now = t.now;
        t.a.send("c3", "@codex-bo check it", &["codex-bo".into()], None, now)
            .unwrap();
        let mut brun = None;
        for _ in 0..500 {
            run3(&mut t, &mut c, &mut ec, 1);
            if let Some(r) = t.b.take_runs().into_iter().next() {
                brun = Some(r);
                break;
            }
        }
        let brun = brun.expect("Bo's runner got the prompt");
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "remote cards open on Bo's run before its first event",
            |t, ec| {
                announced(&t.eb, &brun.run, true)
                    && announced(&t.ea, &brun.run, false)
                    && announced(ec, &brun.run, false)
            },
        );
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Text {
                delta: "checking".into(),
                phase: None,
            },
            now,
        );
        t.b.set_run_outcome(
            "c3",
            &brun.run,
            PeerOutcome {
                kind: PeerOutcomeKind::Finished,
                reason: None,
            },
        );
        let now = t.now;
        t.b.run_event(
            "c3",
            &brun.run,
            sequence_core::AgentEvent::Exit {
                code: Some(0),
                duration_ms: 1,
                stderr_tail: String::new(),
                termination: None,
            },
            now,
        );
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "the terminal fold clears Bo's run",
            |t, ec| folded(&t.ea, &brun.run) && folded(ec, &brun.run),
        );
    }

    /// A person-to-person chat message notifies the recipient machine's notification center: a mention-shaped row
    /// naming the chat and the sender, deduped by the message's host sequence. The sender's own machine makes none,
    /// and a side-thread message — one the recipient is not in, or one it is — makes none: not person-to-person text.
    #[test]
    fn a_chat_message_notifies_the_recipient_and_a_side_thread_for_others_does_not() {
        use sequence_core::sync::Mutex;
        use std::sync::Arc;

        // The app's own sink: a delivered line notifies and is logged in the chat's room.
        fn notify_of(m: &mut Machine, store: Arc<Mutex<sequence_core::store::Store>>) {
            m.set_notify_sink(crate::peers::commands::peer_notice_sink(store));
        }
        fn room_lines(s: &Mutex<sequence_core::store::Store>, chat: &str) -> Vec<(String, String)> {
            let uid = sequence_core::rooms::peer_chat_room_uid(chat);
            let events = s.lock().unwrap().room_events(&uid).unwrap();
            events
                .into_iter()
                .filter(|e| e.kind == "message")
                .map(|e| {
                    let v: Value = serde_json::from_str(&e.payload_json).unwrap();
                    (
                        e.author_id,
                        v["text"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        }
        fn items(
            s: &Mutex<sequence_core::store::Store>,
        ) -> Vec<sequence_core::notify::Notification> {
            s.lock().unwrap().notifications_list(None).unwrap().items
        }
        // The pair's pump, plus a third machine's.
        fn run3(t: &mut Two, c: &mut Machine, ec: &mut Vec<(String, Value)>, rounds: usize) {
            for _ in 0..rounds {
                t.now += 20;
                t.a.pump(t.now).unwrap();
                t.b.pump(t.now).unwrap();
                c.pump(t.now).unwrap();
                let ev = t.a.take_events();
                t.ea.extend(ev);
                let ev = t.b.take_events();
                t.eb.extend(ev);
                let ev = c.take_events();
                ec.extend(ev);
            }
        }
        fn until3(
            t: &mut Two,
            c: &mut Machine,
            ec: &mut Vec<(String, Value)>,
            what: &str,
            done: impl Fn(&Two, &[(String, Value)]) -> bool,
        ) {
            for _ in 0..1500 {
                if done(t, ec) {
                    return;
                }
                run3(t, c, ec, 1);
            }
            panic!("never happened: {what}");
        }

        let net = MemNetwork::new();
        let mut t = Two {
            a: machine(&net, "Alex"),
            b: machine(&net, "Bo"),
            now: T0,
            ea: vec![],
            eb: vec![],
        };
        let mut c = machine(&net, "Cy");
        t.a.acknowledge(T0).unwrap();
        t.b.acknowledge(T0).unwrap();
        c.acknowledge(T0).unwrap();
        t.friends();
        let na = Arc::new(Mutex::new(
            sequence_core::store::Store::memory_db().unwrap(),
        ));
        let nb = Arc::new(Mutex::new(
            sequence_core::store::Store::memory_db().unwrap(),
        ));
        let nc = Arc::new(Mutex::new(
            sequence_core::store::Store::memory_db().unwrap(),
        ));
        notify_of(&mut t.a, na.clone());
        notify_of(&mut t.b, nb.clone());
        notify_of(&mut c, nc.clone());
        t.a.host_chat("c2", "Docs", None, &[], Mode::Ask, None, t.now)
            .unwrap();
        let kb = t.b.key().to_hex();
        t.a.invite_to_chat("c2", &kb, t.now).unwrap();
        t.until("Bo gets the invitation", |t| !t.b.invitations.is_empty());
        let now = t.now;
        t.b.accept_invite("c2", true, None, now).unwrap();
        t.until("Bo is in the chat", |t| {
            t.b.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        // Cy is no friend: an invitation code into the chat lets it in.
        let made =
            t.a.create_invite(
                "invitation",
                Some(json!({ "into": "chat", "chat_id": "c2" })),
                true,
                None,
                t.now,
            )
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let now = t.now;
        let r = c
            .redeem_blocking(&code, true, now, || {
                t.a.pump(now).unwrap();
                t.b.pump(now).unwrap();
            })
            .unwrap();
        assert_eq!(r["reply"], "accepted", "{r}");
        let mut ec: Vec<(String, Value)> = vec![];
        until3(&mut t, &mut c, &mut ec, "Cy is in the chat", |t, _| {
            t.b.members("c2")
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "cy"))
        });

        let now = t.now;
        t.a.send("c2", "the checklist is in the runbook", &[], None, now)
            .unwrap();
        until3(&mut t, &mut c, &mut ec, "both members hear it", |t, ec| {
            t.eb.iter().any(|(n, _)| n == "peer://message")
                && ec.iter().any(|(n, _)| n == "peer://message")
        });
        for s in [&nb, &nc] {
            let n = items(s);
            assert_eq!(n.len(), 1, "{n:?}");
            assert_eq!(n[0].kind, "mention");
            assert_eq!(
                n[0].target.peer.as_deref(),
                Some("c2"),
                "the note opens the chat it came from"
            );
            for w in ["Alex", "Docs", "runbook"] {
                assert!(n[0].title.contains(w), "{} has no {w}", n[0].title);
            }
        }
        for s in [&nb, &nc] {
            assert_eq!(
                room_lines(s, "c2"),
                vec![(
                    "alex".to_string(),
                    "the checklist is in the runbook".to_string()
                )],
                "the delivered line is one message in the chat's room log"
            );
        }
        assert!(
            items(&na).is_empty(),
            "the sender's own machine does not notify itself"
        );

        // A side thread for Alex and Cy is dropped on Bo's machine ("a side thread for others"), and the one
        // including Bo lands as a Thread event: neither is person-to-person text, so neither notifies.
        let now = t.now;
        t.a.send(
            "c2",
            "owners only",
            &[],
            Some(&json!({ "type": "thread", "with": ["cy"] })),
            now,
        )
        .unwrap();
        let now = t.now;
        t.a.send(
            "c2",
            "just for you",
            &[],
            Some(&json!({ "type": "thread", "with": ["bo"] })),
            now,
        )
        .unwrap();
        until3(
            &mut t,
            &mut c,
            &mut ec,
            "the side threads settle",
            |t, _| t.eb.iter().any(|(n, _)| n == "peer://thread"),
        );
        run3(&mut t, &mut c, &mut ec, 5);
        assert_eq!(
            items(&nb).len(),
            1,
            "a side thread for others makes no notification"
        );
        assert_eq!(items(&nc).len(), 1, "nor does one the recipient is in");
    }

    /// 964: a stranger's join request on a chat hosted here carries the time it arrived, for the row's age.
    #[test]
    fn a_chat_join_request_shows_when_it_arrived() {
        use seq_peer::wire::Payload;
        use seq_peer::{Frame, Identity, SignedEnvelope};
        let mut a = machine(&MemNetwork::new(), "Alex");
        a.acknowledge(T0).unwrap();
        a.host_chat("c1", "Editor", None, &[], Mode::Auto, None, T0)
            .unwrap();
        let eve = Identity::from_seed(&[7; 32]);
        let at = T0 + 90_000;
        let payload = Payload {
            chat: "c1".into(),
            seq: 0,
            sent_at: at,
            frame: Frame::Hello {
                name: "Eve".into(),
                resume_after: 0,
                next_seq: 1,
                invite: None,
                person_id: None,
            },
        };
        let bytes = SignedEnvelope::seal(&eve, &payload).unwrap().to_bytes();
        a.with_host("c1", |s, sink| s.handle(eve.key(), &bytes, sink, at))
            .unwrap();
        let asks = a.pending_joins();
        assert_eq!(asks.len(), 1, "{asks:?}");
        assert_eq!(asks[0]["source"], "chat");
        assert_eq!(asks[0]["at"], json!(at), "{}", asks[0]);
    }
}
