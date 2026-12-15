//! The registry's own suite: sign-in by email code and by claims, machine attestation, the admit and
//! revoke trust rules, and sign-out-everywhere. `Claims` and `Mailer` are fakes; no network, no real keys.
use seq_id::{
    attestation_message, attestation_message_v2, AttestPurpose, Attestation, Claims, MachineState,
    Mailer, Registry, SqliteStore, Store,
};
use seq_peer::id::Identity;
use std::collections::BTreeMap;
use std::sync::Mutex;

struct FakeClaims(&'static str);
impl Claims for FakeClaims {
    fn email_of(&self, credential: &str) -> Result<String, String> {
        (credential == "good-token")
            .then(|| self.0.to_string())
            .ok_or_else(|| "the token is no good".into())
    }
}

#[derive(Default)]
struct SentMail(Mutex<Vec<(String, String)>>);
impl Mailer for SentMail {
    fn send_code(&self, email: &str, code: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .push((email.to_string(), code.to_string()));
        Ok(())
    }
}

fn registry() -> Registry<SqliteStore> {
    Registry::new(SqliteStore::memory().unwrap())
}

fn att(person_id: &str, who: &Identity, name: &str, at: i64) -> Attestation {
    let key = who.key();
    Attestation {
        key: key.to_hex(),
        name: name.into(),
        at,
        sig: seq_peer::id::hex(&who.sign(&attestation_message(person_id, &key, name, at))),
        nonce: None,
        purpose: None,
    }
}

fn att_v2(
    r: &Registry<SqliteStore>,
    person_id: &str,
    who: &Identity,
    name: &str,
    purpose: AttestPurpose,
) -> Attestation {
    let at = seq_id::now();
    let key = who.key();
    let (nonce, _) = r.issue_nonce(person_id, purpose).unwrap();
    Attestation {
        key: key.to_hex(),
        name: name.into(),
        at,
        sig: seq_peer::id::hex(&who.sign(&attestation_message_v2(
            person_id, &key, name, at, &nonce, purpose,
        ))),
        nonce: Some(nonce),
        purpose: Some(purpose),
    }
}

#[test]
fn an_email_code_signs_in_and_gives_one_person() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "ana@example.com").unwrap();
    let (to, code) = mail.0.lock().unwrap().first().unwrap().clone();
    assert_eq!(to, "ana@example.com");
    let (p, t) = r.email_code_finish("ana@example.com", &code, None).unwrap();
    assert!(p.id.starts_with("p-") && p.email == "ana@example.com");
    let (p2, s) = r.session(&t).unwrap().unwrap();
    assert_eq!(p2.id, p.id);
    assert_eq!(s.machine, None);
    // The code is gone: it cannot be used twice.
    assert!(r.email_code_finish("ana@example.com", &code, None).is_err());
    // A second sign-in is the same person, not a new row.
    let mail2 = SentMail::default();
    r.email_code_start(&mail2, "ana@example.com").unwrap();
    let (_, code2) = mail2.0.lock().unwrap().first().unwrap().clone();
    let (p3, _) = r
        .email_code_finish("ana@example.com", &code2, None)
        .unwrap();
    assert_eq!(p3.id, p.id);
}

#[test]
fn a_wrong_code_counts_and_locks_after_five() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "ana@example.com").unwrap();
    let (_, code) = mail.0.lock().unwrap().first().unwrap().clone();
    for _ in 0..5 {
        assert_eq!(
            r.email_code_finish("ana@example.com", "000000", None)
                .unwrap_err(),
            "That code is not right."
        );
    }
    assert!(r
        .email_code_finish("ana@example.com", &code, None)
        .unwrap_err()
        .contains("ask for a new one"));
}

#[test]
fn claims_sign_in_gives_the_same_person() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let (p2, t2) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    assert_eq!(p.id, p2.id);
    assert_ne!(t, t2);
    assert!(r
        .sign_in(&FakeClaims("ana@example.com"), "bad", None)
        .is_err());
}

/// Sign in, register `who`, admit it, then sign in again *bound* to it (the attestation proves the key).
fn active_machine(
    r: &Registry<SqliteStore>,
    person_id: &str,
    who: &Identity,
    name: &str,
) -> String {
    let (_, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let a = att_v2(r, person_id, who, name, AttestPurpose::Register);
    r.register_machine(&t, &a).unwrap();
    approve(r, person_id, &t, who, who).unwrap();
    let (_, bound) = r
        .sign_in(
            &FakeClaims("ana@example.com"),
            "good-token",
            Some(&att_v2(
                r,
                person_id,
                who,
                name,
                AttestPurpose::SigninGoogle,
            )),
        )
        .unwrap();
    bound
}

#[test]
fn the_first_machine_self_admits_and_the_next_needs_a_trusted_device() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let macbook = Identity::generate().unwrap();
    let laptop = Identity::generate().unwrap();

    // First computer: registered pending, and the account owner may admit it (nothing active yet).
    let a1 = att_v2(&r, &p.id, &macbook, "MacBook Pro", AttestPurpose::Register);
    let m = r.register_machine(&t, &a1).unwrap();
    assert_eq!(m.state, MachineState::Pending);
    approve(&r, &p.id, &t, &macbook, &macbook).unwrap();

    // Second computer: pending too, but now an unbound session admits nothing.
    let a2 = att_v2(&r, &p.id, &laptop, "studio-pc", AttestPurpose::Register);
    r.register_machine(&t, &a2).unwrap();
    assert!(approve(&r, &p.id, &t, &macbook, &laptop).is_err());
    // A session bound to the first machine admits it.
    let bound = r
        .sign_in(
            &FakeClaims("ana@example.com"),
            "good-token",
            Some(&att_v2(
                &r,
                &p.id,
                &macbook,
                "MacBook Pro",
                AttestPurpose::SigninGoogle,
            )),
        )
        .unwrap()
        .1;
    let admitted = approve(&r, &p.id, &bound, &macbook, &laptop).unwrap();
    assert_eq!(admitted.state, MachineState::Active);
    assert_eq!(r.machines(&bound).unwrap().len(), 2);
}

#[test]
fn a_forged_or_stale_attestation_is_refused() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let real = Identity::generate().unwrap();
    let other = Identity::generate().unwrap();

    // Signed by a different key than the one named.
    let mut a = att(&p.id, &real, "MacBook Pro", seq_id::now());
    a.sig = seq_peer::id::hex(&other.sign(&attestation_message(
        &p.id,
        &real.key(),
        "MacBook Pro",
        a.at,
    )));
    assert!(r.register_machine(&t, &a).is_err());

    // A real signature, but ten minutes plus a second old.
    let stale = att(
        &p.id,
        &real,
        "MacBook Pro",
        seq_id::now() - seq_id::ATTEST_WINDOW_MS - 1000,
    );
    assert!(r.register_machine(&t, &stale).is_err());
    assert!(r.machines(&t).unwrap().is_empty());
}

#[test]
fn a_v2_nonce_is_single_use_and_bound_to_its_purpose() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let who = Identity::generate().unwrap();
    let a = att_v2(&r, &p.id, &who, "MacBook Pro", AttestPurpose::Register);
    r.register_machine(&t, &a).unwrap();
    assert!(r.register_machine(&t, &a).is_err());

    let bind = att_v2(&r, &p.id, &who, "MacBook Pro", AttestPurpose::Bind);
    assert!(r.register_machine(&t, &bind).is_err());
}

#[test]
fn v1_is_refused_after_its_cutover() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let who = Identity::generate().unwrap();
    let a = att(&p.id, &who, "MacBook Pro", seq_id::ATTEST_V1_UNTIL_MS);
    assert!(
        seq_id::check_attestation(&p.id, &a, seq_id::ATTEST_V1_UNTIL_MS, |_, _| Ok(true)).is_err()
    );
}

#[test]
fn an_expired_nonce_is_refused() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let (nonce, _) = r.issue_nonce(&p.id, AttestPurpose::Register).unwrap();
    let at = seq_id::now() + seq_id::ATTEST_WINDOW_MS + 1;
    let key = who_key();
    let who = Identity::generate().unwrap();
    assert_ne!(key, who.key());
    let a = Attestation {
        key: who.key().to_hex(),
        name: "MacBook Pro".into(),
        at,
        sig: seq_peer::id::hex(&who.sign(&attestation_message_v2(
            &p.id,
            &who.key(),
            "MacBook Pro",
            at,
            &nonce,
            AttestPurpose::Register,
        ))),
        nonce: Some(nonce),
        purpose: Some(AttestPurpose::Register),
    };
    assert!(seq_id::check_attestation(&p.id, &a, at, |purpose, n| {
        r.store
            .take_nonce(&p.id, purpose, &nonce_hash_for_test(&p.id, purpose, n), at)
    })
    .is_err());
}

fn who_key() -> seq_peer::id::KeyId {
    Identity::generate().unwrap().key()
}

fn nonce_hash_for_test(owner: &str, purpose: AttestPurpose, nonce: &str) -> String {
    seq_peer::id::sha256_hex(&[
        b"seq-id/v1/token\n",
        format!("nonce\n{owner}\0{}\0{nonce}", purpose.as_str()).as_bytes(),
    ])
}

#[test]
fn revoke_and_sign_out_everywhere_need_a_trusted_device() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let m2 = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &m1, "MacBook Pro");
    r.register_machine(
        &bound,
        &att_v2(&r, &p.id, &m2, "studio-pc", AttestPurpose::Register),
    )
    .unwrap();
    approve(&r, &p.id, &bound, &m1, &m2).unwrap();

    // An unbound session cannot revoke or sign out the machines.
    assert!(remove(&r, &p.id, &t, &m1, &m2).is_err());
    // A trusted one can; a computer cannot remove itself.
    assert!(remove(&r, &p.id, &bound, &m1, &m1).is_err());
    remove(&r, &p.id, &bound, &m1, &m2).unwrap();
    // Both machines are added in the same millisecond, so the list's order is their (random) keys: read each by key.
    let want = BTreeMap::from([
        (m1.key().to_hex(), MachineState::Active),
        (m2.key().to_hex(), MachineState::Revoked),
    ]);
    let states: BTreeMap<String, MachineState> = r
        .machines(&bound)
        .unwrap()
        .iter()
        .map(|m| (m.key.to_hex(), m.state))
        .collect();
    assert_eq!(states, want);

    r.sign_out_everywhere(&bound).unwrap();
    assert!(r.session(&bound).unwrap().is_none());
    // Sessions are gone (the caller's too); the trusted computer stays trusted and the removed one removed.
    let states: BTreeMap<String, MachineState> = r
        .store
        .machines(&p.id)
        .unwrap()
        .iter()
        .map(|m| (m.key.to_hex(), m.state))
        .collect();
    assert_eq!(states, want);
}

#[test]
fn a_locked_code_stays_locked_when_a_new_one_is_asked_for() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "ana@example.com").unwrap();
    for _ in 0..5 {
        assert!(r
            .email_code_finish("ana@example.com", "000000", None)
            .is_err());
    }
    // Asking again does not hand out five fresh guesses: the lock holds until the code's time is up.
    assert!(r.email_code_start(&mail, "ana@example.com").is_err());
    assert_eq!(mail.0.lock().unwrap().len(), 1);
}

#[test]
fn a_second_code_within_a_minute_is_refused() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "ana@example.com").unwrap();
    assert!(r.email_code_start(&mail, "ana@example.com").is_err());
    assert_eq!(mail.0.lock().unwrap().len(), 1, "one mail, not a mail bomb");
}

#[test]
fn an_email_address_is_one_account_whatever_its_case() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "Ana@Example.COM").unwrap();
    let (to, code) = mail.0.lock().unwrap().first().unwrap().clone();
    assert_eq!(to, "ana@example.com");
    let (p, _) = r.email_code_finish("ana@example.com", &code, None).unwrap();
    let (q, _) = r
        .sign_in(&FakeClaims("ANA@example.com"), "good-token", None)
        .unwrap();
    assert_eq!(p.id, q.id);
    assert_eq!(q.email, "ana@example.com");
}

#[test]
fn sign_out_everywhere_ends_sessions_but_keeps_the_trusted_computers() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &m1, "MacBook Pro");
    r.sign_out_everywhere(&bound).unwrap();
    assert!(r.session(&bound).unwrap().is_none());
    // Someone who signs in afterwards (a guessed code, a phished mailbox) is not handed the first-machine
    // admission: the account still has a trusted computer, so a new one waits for it.
    let (_, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let thief = Identity::generate().unwrap();
    r.register_machine(
        &t,
        &att_v2(&r, &p.id, &thief, "thief", AttestPurpose::Register),
    )
    .unwrap();
    assert!(approve(&r, &p.id, &t, &thief, &thief).is_err());
    // The owner's computer signs in again bound to itself and can admit as before.
    let (_, again) = r
        .sign_in(
            &FakeClaims("ana@example.com"),
            "good-token",
            Some(&att_v2(
                &r,
                &p.id,
                &m1,
                "MacBook Pro",
                AttestPurpose::SigninGoogle,
            )),
        )
        .unwrap();
    assert!(r.session(&again).unwrap().unwrap().1.machine.is_some());
}

#[test]
fn a_removed_computer_loses_its_sessions() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let m2 = Identity::generate().unwrap();
    let one = active_machine(&r, &p.id, &m1, "MacBook Pro");
    let (_, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    r.register_machine(
        &t,
        &att_v2(&r, &p.id, &m2, "lost laptop", AttestPurpose::Register),
    )
    .unwrap();
    approve(&r, &p.id, &one, &m1, &m2).unwrap();
    let two = r
        .bind_session(
            &t,
            &att_v2(&r, &p.id, &m2, "lost laptop", AttestPurpose::Bind),
        )
        .map(|_| t)
        .unwrap();
    remove(&r, &p.id, &one, &m1, &m2).unwrap();
    assert!(
        r.session(&two).unwrap().is_none(),
        "the lost laptop's session ends with it"
    );
    assert!(r.session(&one).unwrap().is_some());
}

#[test]
fn stolen_bound_bearer_alone_cannot_admit() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let sponsor = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &sponsor, "Air");
    let thief = Identity::generate().unwrap();
    r.register_machine(
        &bound,
        &att_v2(&r, &p.id, &thief, "other", AttestPurpose::Register),
    )
    .unwrap();
    assert!(r
        .admit_machine(&bound, &thief.key().to_hex(), None, None)
        .is_err());
}

fn approve(
    r: &Registry<SqliteStore>,
    pid: &str,
    t: &str,
    actor: &Identity,
    target: &Identity,
) -> Result<seq_id::Machine, String> {
    let key = target.key().to_hex();
    let a = att_v2(
        r,
        pid,
        actor,
        &seq_id::admission_digest(&key, None),
        AttestPurpose::Admit,
    );
    r.admit_machine(t, &key, None, Some(&a))
}

#[test]
fn proof_binds_the_target_and_circle_and_requires_the_active_signer() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let a = Identity::generate().unwrap();
    let b = Identity::generate().unwrap();
    let c = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &a, "Air");
    for who in [&b, &c] {
        r.register_machine(
            &t,
            &att_v2(&r, &p.id, who, "pending", AttestPurpose::Register),
        )
        .unwrap();
    }
    assert!(approve(&r, &p.id, &t, &b, &c).is_err());
    assert!(approve(&r, &p.id, &bound, &b, &c).is_err());
    let key = c.key().to_hex();
    let proof = att_v2(
        &r,
        &p.id,
        &a,
        &seq_id::admission_digest(&key, None),
        AttestPurpose::Admit,
    );
    assert!(r
        .admit_machine(&bound, &b.key().to_hex(), None, Some(&proof))
        .is_err());
    assert!(r
        .admit_machine(&bound, &key, Some("tampered"), Some(&proof))
        .is_err());
    assert_eq!(
        approve(&r, &p.id, &bound, &a, &c).unwrap().state,
        MachineState::Active
    );
    remove(&r, &p.id, &bound, &a, &c).unwrap();
    assert!(approve(&r, &p.id, &bound, &c, &b).is_err());
    assert!(r
        .register_machine(&t, &att_v2(&r, &p.id, &c, "retry", AttestPurpose::Register))
        .is_err());
}

#[test]
fn only_a_bound_active_machine_may_publish_its_own_relay_hint() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let me = Identity::generate().unwrap();
    let other = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &me, "Air");
    let proof = |who, name| att_v2(&r, &p.id, who, name, AttestPurpose::Relay);
    assert!(r.publish_relay(&t, &proof(&me, "2")).is_err());
    assert!(r.publish_relay(&bound, &proof(&other, "2")).is_err());
    assert!(r.publish_relay(&bound, &proof(&me, "8")).is_err());
    let valid = proof(&me, "2");
    r.publish_relay(&bound, &valid).unwrap();
    assert!(r.publish_relay(&bound, &valid).is_err());
    assert_eq!(r.machines(&bound).unwrap()[0].relay_hint, 2);
}

#[test]
fn only_the_first_registration_can_bootstrap_when_two_are_pending() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let first = Identity::generate().unwrap();
    let second = Identity::generate().unwrap();
    for id in [&first, &second] {
        let a = att_v2(&r, &p.id, id, "Air", AttestPurpose::Register);
        r.register_machine(&t, &a).unwrap();
    }
    assert!(approve(&r, &p.id, &t, &second, &second).is_err());
    approve(&r, &p.id, &t, &first, &first).unwrap();
}

/// Remove `target` with a fresh proof signed by `actor`, as a trusted computer's "Remove" does.
fn remove(
    r: &Registry<SqliteStore>,
    pid: &str,
    t: &str,
    actor: &Identity,
    target: &Identity,
) -> Result<(), String> {
    let key = target.key().to_hex();
    let a = att_v2(
        r,
        pid,
        actor,
        &seq_id::revocation_digest(&key),
        AttestPurpose::Revoke,
    );
    r.revoke_machine(t, &key, Some(&a))
}

#[test]
fn revoke_needs_a_fresh_proof_signed_by_the_bound_computer_for_that_target() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let (m1, m2, m3) = (
        Identity::generate().unwrap(),
        Identity::generate().unwrap(),
        Identity::generate().unwrap(),
    );
    let bound = active_machine(&r, &p.id, &m1, "MacBook Pro");
    for who in [&m2, &m3] {
        r.register_machine(
            &bound,
            &att_v2(&r, &p.id, who, "laptop", AttestPurpose::Register),
        )
        .unwrap();
        approve(&r, &p.id, &bound, &m1, who).unwrap();
    }
    let key = m2.key().to_hex();
    let state = |who: &Identity| r.store.machine(&p.id, &who.key()).unwrap().unwrap().state;
    // A session token alone (stolen from the credential store) removes nothing.
    assert!(r.revoke_machine(&bound, &key, None).is_err());
    // Nor does a proof signed by any key but the computer the session is bound to.
    assert!(remove(&r, &p.id, &bound, &m3, &m2).is_err());
    // A proof names its one target, and its purpose: an admission proof is not a removal proof.
    let for_m3 = att_v2(
        &r,
        &p.id,
        &m1,
        &seq_id::revocation_digest(&m3.key().to_hex()),
        AttestPurpose::Revoke,
    );
    assert!(r.revoke_machine(&bound, &key, Some(&for_m3)).is_err());
    let admit_proof = att_v2(
        &r,
        &p.id,
        &m1,
        &seq_id::revocation_digest(&key),
        AttestPurpose::Admit,
    );
    assert!(r.revoke_machine(&bound, &key, Some(&admit_proof)).is_err());
    assert_eq!(state(&m2), MachineState::Active);
    // The bound computer's fresh proof removes it, once: the spent proof cannot remove it again or anything else.
    let proof = att_v2(
        &r,
        &p.id,
        &m1,
        &seq_id::revocation_digest(&key),
        AttestPurpose::Revoke,
    );
    r.revoke_machine(&bound, &key, Some(&proof)).unwrap();
    assert_eq!(state(&m2), MachineState::Revoked);
    assert!(r.revoke_machine(&bound, &key, Some(&proof)).is_err());
    assert_eq!(state(&m3), MachineState::Active);
}

/// A first computer wiped before it admitted itself does not lock the account: once its registration lapses, the
/// next computer to register is first. While it is fresh it keeps its place, and once another computer is active it
/// can never make itself a second root.
#[test]
fn a_first_computer_lost_while_pending_does_not_lock_the_account() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let lost = Identity::generate().unwrap();
    let next = Identity::generate().unwrap();
    for id in [&lost, &next] {
        r.register_machine(&t, &att_v2(&r, &p.id, id, "Air", AttestPurpose::Register))
            .unwrap();
    }
    assert!(approve(&r, &p.id, &t, &next, &next).is_err());
    // The first one never comes back, so its registration is never renewed.
    let mut row = r.store.machine(&p.id, &lost.key()).unwrap().unwrap();
    row.attested_at -= seq_id::FIRST_CLAIM_MS + 1;
    r.store.put_machine(&row).unwrap();
    assert_eq!(
        approve(&r, &p.id, &t, &next, &next).unwrap().state,
        MachineState::Active
    );
    // Back after all, it registers fresh but waits for the computer that is now trusted.
    r.register_machine(
        &t,
        &att_v2(&r, &p.id, &lost, "Air", AttestPurpose::Register),
    )
    .unwrap();
    assert!(approve(&r, &p.id, &t, &lost, &lost).is_err());
    let states: BTreeMap<String, MachineState> = r
        .store
        .machines(&p.id)
        .unwrap()
        .iter()
        .map(|m| (m.key.to_hex(), m.state))
        .collect();
    assert_eq!(
        states,
        BTreeMap::from([
            (lost.key().to_hex(), MachineState::Pending),
            (next.key().to_hex(), MachineState::Active),
        ])
    );
}

/// A lapsed registration cannot admit itself either: a computer that is first again must register again.
#[test]
fn a_lapsed_first_registration_must_register_again_before_it_admits_itself() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let only = Identity::generate().unwrap();
    r.register_machine(
        &t,
        &att_v2(&r, &p.id, &only, "Air", AttestPurpose::Register),
    )
    .unwrap();
    let mut row = r.store.machine(&p.id, &only.key()).unwrap().unwrap();
    row.attested_at -= seq_id::FIRST_CLAIM_MS + 1;
    r.store.put_machine(&row).unwrap();
    assert!(approve(&r, &p.id, &t, &only, &only).is_err());
    r.register_machine(
        &t,
        &att_v2(&r, &p.id, &only, "Air", AttestPurpose::Register),
    )
    .unwrap();
    approve(&r, &p.id, &t, &only, &only).unwrap();
}

/// A file store, opened fresh per test so it can be reopened and touched by a second connection.
fn file_store() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("seq-id-{}-{at}-{n}.db", std::process::id()))
}

/// Ana's two computers, both active and each with a bound session: (person id, first, second, their sessions).
fn two_computers(r: &Registry<SqliteStore>) -> (String, Identity, Identity, String, String) {
    let (p, _) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let m2 = Identity::generate().unwrap();
    let one = active_machine(r, &p.id, &m1, "MacBook Pro");
    let (_, t) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    r.register_machine(
        &t,
        &att_v2(r, &p.id, &m2, "lost laptop", AttestPurpose::Register),
    )
    .unwrap();
    approve(r, &p.id, &one, &m1, &m2).unwrap();
    r.bind_session(
        &t,
        &att_v2(r, &p.id, &m2, "lost laptop", AttestPurpose::Bind),
    )
    .unwrap();
    (p.id, m1, m2, one, t)
}

#[test]
fn a_removal_that_fails_halfway_changes_nothing_and_can_be_retried() {
    let path = file_store();
    let r = Registry::new(SqliteStore::open(&path).unwrap());
    let (pid, m1, m2, one, two) = two_computers(&r);
    // The second write of a removal fails: the key must not be revoked while its session lives on.
    let side = rusqlite::Connection::open(&path).unwrap();
    side.execute_batch(
        "CREATE TRIGGER injected BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'injected'); END;",
    )
    .unwrap();
    assert!(remove(&r, &pid, &one, &m1, &m2).is_err());
    drop(r);
    let r = Registry::new(SqliteStore::open(&path).unwrap());
    let state = |who: &Identity| r.store.machine(&pid, &who.key()).unwrap().unwrap().state;
    assert_eq!(
        state(&m2),
        MachineState::Active,
        "a failed removal revokes nothing"
    );
    assert!(r.session(&two).unwrap().is_some());
    // The retry is not refused as already removed: it removes the computer and ends its session together.
    side.execute_batch("DROP TRIGGER injected").unwrap();
    remove(&r, &pid, &one, &m1, &m2).unwrap();
    assert_eq!(state(&m2), MachineState::Revoked);
    assert!(r.session(&two).unwrap().is_none());
    assert!(r.session(&one).unwrap().is_some());
    drop((r, side));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_session_bound_to_a_key_that_is_not_active_opens_nothing() {
    let path = file_store();
    let r = Registry::new(SqliteStore::open(&path).unwrap());
    let (pid, _m1, m2, one, two) = two_computers(&r);
    let (_, unbound) = r
        .sign_in(&FakeClaims("ana@example.com"), "good-token", None)
        .unwrap();
    // A key revoked by any path (an older build, a hand edit) leaves its session row behind.
    let side = rusqlite::Connection::open(&path).unwrap();
    side.execute(
        "UPDATE machines SET state='revoked' WHERE person_id=?1 AND key=?2",
        [pid.as_str(), m2.key().to_hex().as_str()],
    )
    .unwrap();
    assert!(
        r.session(&two).unwrap().is_none(),
        "a revoked key's session is dead on read"
    );
    assert!(r.machines(&two).is_err());
    assert!(
        r.session(&one).unwrap().is_some(),
        "an active key's session lives"
    );
    assert!(
        r.session(&unbound).unwrap().is_some(),
        "enrollment without a key still works"
    );
    drop((r, side));
    let _ = std::fs::remove_file(&path);
}
