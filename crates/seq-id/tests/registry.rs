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
    r.email_code_start(&mail, "max@example.com").unwrap();
    let (to, code) = mail.0.lock().unwrap().first().unwrap().clone();
    assert_eq!(to, "max@example.com");
    let (p, t) = r.email_code_finish("max@example.com", &code, None).unwrap();
    assert!(p.id.starts_with("p-") && p.email == "max@example.com");
    let (p2, s) = r.session(&t).unwrap().unwrap();
    assert_eq!(p2.id, p.id);
    assert_eq!(s.machine, None);
    // The code is gone: it cannot be used twice.
    assert!(r.email_code_finish("max@example.com", &code, None).is_err());
    // A second sign-in is the same person, not a new row.
    let mail2 = SentMail::default();
    r.email_code_start(&mail2, "max@example.com").unwrap();
    let (_, code2) = mail2.0.lock().unwrap().first().unwrap().clone();
    let (p3, _) = r
        .email_code_finish("max@example.com", &code2, None)
        .unwrap();
    assert_eq!(p3.id, p.id);
}

#[test]
fn a_wrong_code_counts_and_locks_after_five() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "max@example.com").unwrap();
    let (_, code) = mail.0.lock().unwrap().first().unwrap().clone();
    for _ in 0..5 {
        assert_eq!(
            r.email_code_finish("max@example.com", "000000", None)
                .unwrap_err(),
            "That code is not right."
        );
    }
    assert!(r
        .email_code_finish("max@example.com", &code, None)
        .unwrap_err()
        .contains("ask for a new one"));
}

#[test]
fn claims_sign_in_gives_the_same_person() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let (p2, t2) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    assert_eq!(p.id, p2.id);
    assert_ne!(t, t2);
    assert!(r
        .sign_in(&FakeClaims("max@example.com"), "bad", None)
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
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let a = att(person_id, who, name, seq_id::now());
    r.register_machine(&t, &a).unwrap();
    r.admit_machine(&t, &who.key().to_hex(), None).unwrap();
    let (_, bound) = r
        .sign_in(
            &FakeClaims("max@example.com"),
            "good-token",
            Some(&att(person_id, who, name, seq_id::now())),
        )
        .unwrap();
    bound
}

#[test]
fn the_first_machine_self_admits_and_the_next_needs_a_trusted_device() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let macbook = Identity::generate().unwrap();
    let laptop = Identity::generate().unwrap();

    // First computer: registered pending, and the account owner may admit it (nothing active yet).
    let a1 = att(&p.id, &macbook, "MacBook Pro", seq_id::now());
    let m = r.register_machine(&t, &a1).unwrap();
    assert_eq!(m.state, MachineState::Pending);
    r.admit_machine(&t, &macbook.key().to_hex(), None).unwrap();

    // Second computer: pending too, but now an unbound session admits nothing.
    let a2 = att(&p.id, &laptop, "studio-pc", seq_id::now());
    r.register_machine(&t, &a2).unwrap();
    assert!(r.admit_machine(&t, &laptop.key().to_hex(), None).is_err());
    // A session bound to the first machine admits it.
    let bound = r
        .sign_in(
            &FakeClaims("max@example.com"),
            "good-token",
            Some(&att(&p.id, &macbook, "MacBook Pro", seq_id::now())),
        )
        .unwrap()
        .1;
    let admitted = r
        .admit_machine(&bound, &laptop.key().to_hex(), None)
        .unwrap();
    assert_eq!(admitted.state, MachineState::Active);
    assert_eq!(r.machines(&bound).unwrap().len(), 2);
}

#[test]
fn a_forged_or_stale_attestation_is_refused() {
    let r = registry();
    let (p, t) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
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
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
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
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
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
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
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
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let m2 = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &m1, "MacBook Pro");
    r.register_machine(&bound, &att(&p.id, &m2, "studio-pc", seq_id::now()))
        .unwrap();
    r.admit_machine(&bound, &m2.key().to_hex(), None).unwrap();

    // An unbound session cannot revoke or sign out the machines.
    assert!(r.revoke_machine(&t, &m2.key().to_hex()).is_err());
    // A trusted one can; a computer cannot remove itself.
    assert!(r.revoke_machine(&bound, &m1.key().to_hex()).is_err());
    r.revoke_machine(&bound, &m2.key().to_hex()).unwrap();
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
    r.email_code_start(&mail, "max@example.com").unwrap();
    for _ in 0..5 {
        assert!(r
            .email_code_finish("max@example.com", "000000", None)
            .is_err());
    }
    // Asking again does not hand out five fresh guesses: the lock holds until the code's time is up.
    assert!(r.email_code_start(&mail, "max@example.com").is_err());
    assert_eq!(mail.0.lock().unwrap().len(), 1);
}

#[test]
fn a_second_code_within_a_minute_is_refused() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "max@example.com").unwrap();
    assert!(r.email_code_start(&mail, "max@example.com").is_err());
    assert_eq!(mail.0.lock().unwrap().len(), 1, "one mail, not a mail bomb");
}

#[test]
fn an_email_address_is_one_account_whatever_its_case() {
    let r = registry();
    let mail = SentMail::default();
    r.email_code_start(&mail, "Max@Example.COM").unwrap();
    let (to, code) = mail.0.lock().unwrap().first().unwrap().clone();
    assert_eq!(to, "max@example.com");
    let (p, _) = r.email_code_finish("max@example.com", &code, None).unwrap();
    let (q, _) = r
        .sign_in(&FakeClaims("MAX@example.com"), "good-token", None)
        .unwrap();
    assert_eq!(p.id, q.id);
    assert_eq!(q.email, "max@example.com");
}

#[test]
fn sign_out_everywhere_ends_sessions_but_keeps_the_trusted_computers() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let bound = active_machine(&r, &p.id, &m1, "MacBook Pro");
    r.sign_out_everywhere(&bound).unwrap();
    assert!(r.session(&bound).unwrap().is_none());
    // Someone who signs in afterwards (a guessed code, a phished mailbox) is not handed the first-machine
    // admission: the account still has a trusted computer, so a new one waits for it.
    let (_, t) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let thief = Identity::generate().unwrap();
    r.register_machine(&t, &att(&p.id, &thief, "thief", seq_id::now()))
        .unwrap();
    assert!(r.admit_machine(&t, &thief.key().to_hex(), None).is_err());
    // The owner's computer signs in again bound to itself and can admit as before.
    let (_, again) = r
        .sign_in(
            &FakeClaims("max@example.com"),
            "good-token",
            Some(&att(&p.id, &m1, "MacBook Pro", seq_id::now())),
        )
        .unwrap();
    assert!(r.session(&again).unwrap().unwrap().1.machine.is_some());
}

#[test]
fn a_removed_computer_loses_its_sessions() {
    let r = registry();
    let (p, _) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    let m1 = Identity::generate().unwrap();
    let m2 = Identity::generate().unwrap();
    let one = active_machine(&r, &p.id, &m1, "MacBook Pro");
    let (_, t) = r
        .sign_in(&FakeClaims("max@example.com"), "good-token", None)
        .unwrap();
    r.register_machine(&t, &att(&p.id, &m2, "lost laptop", seq_id::now()))
        .unwrap();
    r.admit_machine(&one, &m2.key().to_hex(), None).unwrap();
    let two = r
        .bind_session(&t, &att(&p.id, &m2, "lost laptop", seq_id::now()))
        .map(|_| t)
        .unwrap();
    r.revoke_machine(&one, &m2.key().to_hex()).unwrap();
    assert!(
        r.session(&two).unwrap().is_none(),
        "the lost laptop's session ends with it"
    );
    assert!(r.session(&one).unwrap().is_some());
}
