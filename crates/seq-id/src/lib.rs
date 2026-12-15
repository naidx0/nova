//! The optional Sequence account registry (docs/plans/PLAN-connections-add-and-auth.md): a coordination server,
//! never a data server. An account is a secondary convenience on top of the
//! device-to-device model — chats, sync and links keep working with no account at all. What the registry does is
//! map a person to their machine keys, so signing in (Google or an emailed code) lets a new computer be linked
//! without a code and friends be found by email.
//!
//! - The account never holds a private key. A machine proves itself with an [`Attestation`]: its machine key's
//!   signature over the person id, the key and the time ([`attestation_message`]). The registry checks the
//!   signature against the key itself; a stolen session token admits nothing, because admitting a pending machine
//!   needs a session *bound to an already-active machine*.
//! - A session token is kept only as its hash; an emailed code the same way, with five tries before it locks.
//! - Verifying a Google token and sending mail are traits ([`Claims`], [`Mailer`]): the real implementations live
//!   with the server that hosts this; tests use fakes and no network.
use seq_peer::code::ct_eq;
use seq_peer::id::{self, KeyId};
use serde::{Deserialize, Serialize};

mod store;
pub use store::SqliteStore;

/// Milliseconds since 1970.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// A session lives this long from issue.
pub const SESSION_MS: i64 = 30 * 24 * 3600 * 1000;
/// An emailed sign-in code lives this long.
pub const CODE_MS: i64 = 10 * 60 * 1000;
/// Wrong codes before the code locks. The lock holds until the code's time is up, through any new request.
pub const CODE_TRIES: u32 = 5;
/// How soon after one code another may be sent to the same address.
pub const RESEND_MS: i64 = 60 * 1000;
/// An attestation may be this old or this far ahead and still count.
pub const ATTEST_WINDOW_MS: i64 = 10 * 60 * 1000;
/// v1 attestations (no server-issued nonce) stop counting after this moment: 2026-12-17 00:00 UTC,
/// thirty days after the nonce plan, so clients already built keep a deprecation window.
pub const ATTEST_V1_UNTIL_MS: i64 = 1_797_465_600_000;
/// A first computer that has not admitted itself this long after it last registered gives up its place: the
/// next computer to register is first, so a first computer lost while pending never locks the account.
pub const FIRST_CLAIM_MS: i64 = 10 * 60 * 1000;

/// A person in the registry. `id` is `p-<hex>`; it is what machines attest to, so it never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub email: String,
    pub created_at: i64,
}

/// A machine's state in the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineState {
    /// Signed in, waiting for an already-active machine to admit it.
    Pending,
    Active,
    /// Un-registered (sign out everywhere, a lost laptop): kept so its id cannot be quietly reused.
    Revoked,
}

/// A machine registered to a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub key: KeyId,
    pub person_id: String,
    pub name: String,
    pub state: MachineState,
    /// The time inside the attestation.
    pub attested_at: i64,
    pub added_at: i64,
    /// The signed device circle the admitting computer left for this machine to take (the shell's
    /// `Vec<seq_peer::team::Signed>` serialized). Set at admission; `None` for a machine the circle never
    /// reached or that predates circles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<String>,
    #[serde(default)]
    pub relay_hint: u8,
}

/// What a session token resolves to: the person, and the machine the session proved it sits on (when the
/// sign-in carried an attestation from an already-active machine).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub person_id: String,
    pub machine: Option<KeyId>,
    pub expires_at: i64,
}

/// The consuming call an attestation was minted for. A server-issued nonce feeds exactly one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttestPurpose {
    #[serde(rename = "signin")]
    Signin,
    #[serde(rename = "signin/google")]
    SigninGoogle,
    #[serde(rename = "register")]
    Register,
    #[serde(rename = "bind")]
    Bind,
    #[serde(rename = "admit")]
    Admit,
    #[serde(rename = "relay")]
    Relay,
    #[serde(rename = "revoke")]
    Revoke,
}

impl AttestPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            AttestPurpose::Signin => "signin",
            AttestPurpose::SigninGoogle => "signin/google",
            AttestPurpose::Register => "register",
            AttestPurpose::Bind => "bind",
            AttestPurpose::Admit => "admit",
            AttestPurpose::Relay => "relay",
            AttestPurpose::Revoke => "revoke",
        }
    }
}

/// What the client sends to prove a machine key is its: the key's signature over [`attestation_message`] (v1)
/// or [`attestation_message_v2`] (with the server-issued nonce). v1's wire shape still parses: both v2 fields are optional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attestation {
    pub key: String,
    pub name: String,
    pub at: i64,
    /// 128 lowercase hex chars (ed25519 signature over the message).
    pub sig: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<AttestPurpose>,
}

/// The bytes a v1 machine key signs: `seq-id/v1/machine`, the person it joins, its key hex, its name and when.
pub fn attestation_message(person_id: &str, key: &KeyId, name: &str, at: i64) -> Vec<u8> {
    let mut m = b"seq-id/v1/machine\n".to_vec();
    m.extend(person_id.as_bytes());
    m.push(0);
    m.extend(key.to_hex().as_bytes());
    m.push(0);
    m.extend(name.as_bytes());
    m.push(0);
    m.extend(at.to_string().as_bytes());
    m
}

/// The bytes a v2 machine key signs: v1's fields plus the consuming call and the server-issued nonce.
pub fn attestation_message_v2(
    person_id: &str,
    key: &KeyId,
    name: &str,
    at: i64,
    nonce: &str,
    purpose: AttestPurpose,
) -> Vec<u8> {
    let mut m = b"seq-id/v2/machine\n".to_vec();
    m.extend(person_id.as_bytes());
    m.push(0);
    m.extend(key.to_hex().as_bytes());
    m.push(0);
    m.extend(name.as_bytes());
    m.push(0);
    m.extend(at.to_string().as_bytes());
    m.push(0);
    m.extend(purpose.as_str().as_bytes());
    m.push(0);
    m.extend(nonce.as_bytes());
    m
}

/// Check an attestation: the key parses and is a real point, the signature verifies over the message for
/// `person_id`, and `at` is inside the window. A v2 attestation then consumes its server-issued nonce exactly once
/// through `take_nonce`; v1 is accepted only until [`ATTEST_V1_UNTIL_MS`]. The machine's name is copied into the
/// [`Machine`] on success.
pub fn check_attestation(
    person_id: &str,
    a: &Attestation,
    at_now: i64,
    take_nonce: impl FnOnce(AttestPurpose, &str) -> Result<bool, String>,
) -> Result<Machine, String> {
    let name = a.name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.contains('\0') {
        return Err("Give the computer a name of 1 to 64 characters.".into());
    }
    let key = KeyId::from_hex(&a.key).ok_or("the machine key is not a key")?;
    if a.at.abs_diff(at_now) > ATTEST_WINDOW_MS as u64 {
        return Err("the machine's attestation is too old; sign in again".into());
    }
    let sig: [u8; 64] = id::unhex(&a.sig)
        .and_then(|v| v.try_into().ok())
        .ok_or("the attestation signature is not a signature")?;
    let v2 = match (&a.nonce, &a.purpose) {
        (Some(nonce), Some(purpose)) => Some((nonce, *purpose)),
        (None, None) => None,
        _ => return Err("the attestation's nonce and purpose belong together".into()),
    };
    let message = match v2 {
        Some((nonce, purpose)) => {
            attestation_message_v2(person_id, &key, name, a.at, nonce, purpose)
        }
        None => {
            if at_now >= ATTEST_V1_UNTIL_MS {
                return Err("the machine's attestation is too old; sign in again".into());
            }
            attestation_message(person_id, &key, name, a.at)
        }
    };
    if !id::verify(&key, &message, &sig) {
        return Err("the machine did not sign this attestation".into());
    }
    if let Some((nonce, purpose)) = v2 {
        if !take_nonce(purpose, nonce)? {
            return Err("the machine's attestation was already used; sign in again".into());
        }
    }
    Ok(Machine {
        key,
        person_id: person_id.into(),
        name: name.into(),
        state: MachineState::Pending,
        attested_at: a.at,
        added_at: at_now,
        circle: None,
        relay_hint: 0,
    })
}

/// For an Admit proof the signed name field commits to the exact request.
pub fn admission_digest(key: &str, circle: Option<&str>) -> String {
    id::sha256_hex(&[
        b"seq-id/admit/v1",
        key.as_bytes(),
        b"\0",
        circle.unwrap_or_default().as_bytes(),
    ])
}

/// For a Revoke proof the signed name field commits to the one computer it removes.
pub fn revocation_digest(key: &str) -> String {
    id::sha256_hex(&[b"seq-id/revoke/v1", key.as_bytes()])
}

/// Whoever verifies a sign-in credential (a Google ID token): gives the email it proves, or refuses.
pub trait Claims {
    fn client_id(&self) -> Option<&str> {
        None
    }
    fn email_of(&self, credential: &str) -> Result<String, String>;
}

/// Sends the emailed sign-in code. The registry only ever sees the code it hashed.
pub trait Mailer {
    fn send_code(&self, email: &str, code: &str) -> Result<(), String>;
}

/// The registry's storage. `SqliteStore` is the server's; a fake keeps tests fast.
pub trait Store {
    fn person_by_email(&self, email: &str) -> Result<Option<Person>, String>;
    fn put_person(&self, p: &Person) -> Result<(), String>;
    fn person(&self, id: &str) -> Result<Option<Person>, String>;
    fn put_session(
        &self,
        token_hash: &str,
        person_id: &str,
        machine: Option<KeyId>,
        expires_at: i64,
    ) -> Result<(), String>;
    fn session(&self, token_hash: &str) -> Result<Option<Session>, String>;
    fn set_session_machine(&self, token_hash: &str, key: &KeyId) -> Result<(), String>;
    fn delete_sessions(&self, person_id: &str) -> Result<(), String>;
    /// Revoke an active key and delete every session bound to it, in one transaction: both happen or neither does.
    /// False when the key was not active, and then nothing changes.
    fn revoke_machine(&self, person_id: &str, key: &KeyId) -> Result<bool, String>;
    fn put_machine(&self, m: &Machine) -> Result<(), String>;
    fn machine(&self, person_id: &str, key: &KeyId) -> Result<Option<Machine>, String>;
    fn machines(&self, person_id: &str) -> Result<Vec<Machine>, String>;
    fn set_machine_state(
        &self,
        person_id: &str,
        key: &KeyId,
        state: MachineState,
    ) -> Result<(), String>;
    /// The circle the admitting computer hands the machine (the devices it can join); opaque here, the shell
    /// deserializes it. The registry carries bytes, it does not parse them.
    fn set_machine_circle(&self, person_id: &str, key: &KeyId, circle: &str) -> Result<(), String>;
    fn set_relay(&self, person_id: &str, key: &KeyId, hint: u8) -> Result<(), String>;
    fn put_code(
        &self,
        email: &str,
        code_hash: &str,
        expires_at: i64,
        tries: u32,
    ) -> Result<(), String>;
    fn code(&self, email: &str) -> Result<Option<(String, i64, u32)>, String>;
    fn code_attempts(&self, email: &str) -> Result<(), String>;
    fn delete_code(&self, email: &str) -> Result<(), String>;
    /// Keep one server-issued attestation nonce, already hashed, for `owner` and `purpose` until `expires_at`.
    fn put_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
        nonce_hash: &str,
        expires_at: i64,
    ) -> Result<(), String>;
    /// Atomically consume one unexpired nonce row. True means this call was its one use.
    fn take_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
        nonce_hash: &str,
        at_now: i64,
    ) -> Result<bool, String>;
}

fn token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| format!("no random source: {e}"))?;
    Ok(id::hex(&b))
}

fn hash(what: &str) -> String {
    id::sha256_hex(&[b"seq-id/v1/token\n", what.as_bytes()])
}

fn nonce_hash(owner: &str, purpose: AttestPurpose, nonce: &str) -> String {
    hash(&format!("nonce\n{owner}\0{}\0{nonce}", purpose.as_str()))
}

/// One spelling per address: trimmed and lowercased, so `Ana@x.com` and `ana@x.com` are one account.
fn clean_email(email: &str) -> String {
    email.trim().to_lowercase()
}

fn valid_email(e: &str) -> bool {
    e.len() <= 254
        && e.chars().filter(|c| *c == '@').count() == 1
        && !e.contains(char::is_whitespace)
}

/// The registry over a [`Store`]. Every entry point takes the session token, never the person id, so a call
/// can only act on the account its token opens.
pub struct Registry<S> {
    pub store: S,
}

impl<S: Store> Registry<S> {
    pub fn new(store: S) -> Self {
        Registry { store }
    }

    /// Issue one single-use attestation nonce for `owner` and `purpose`. The answer carries the nonce;
    /// the store keeps only its hash.
    pub fn issue_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
    ) -> Result<(String, i64), String> {
        let nonce = token()?;
        let expires_at = now() + ATTEST_WINDOW_MS;
        self.store.put_nonce(
            owner,
            purpose,
            &nonce_hash(owner, purpose, &nonce),
            expires_at,
        )?;
        Ok((nonce, expires_at))
    }

    fn consume_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
        nonce: &str,
        at: i64,
    ) -> Result<bool, String> {
        self.store
            .take_nonce(owner, purpose, &nonce_hash(owner, purpose, nonce), at)
    }

    fn checked_attestation(
        &self,
        person_id: &str,
        att: &Attestation,
        purpose: AttestPurpose,
        at: i64,
    ) -> Result<Machine, String> {
        check_attestation(person_id, att, at, |p, nonce| {
            if p != purpose {
                return Ok(false);
            }
            self.consume_nonce(person_id, p, nonce, at)
        })
    }

    /// Send `email` a sign-in code: six digits, kept hashed, ten minutes, five tries. While a code is live, a new
    /// one keeps its wrong tries (a new request is not five fresh guesses), comes at most once a minute, and is
    /// refused once those tries are used up.
    pub fn email_code_start(&self, mailer: &dyn Mailer, email: &str) -> Result<(), String> {
        let email = &clean_email(email);
        if !valid_email(email) {
            return Err("Enter an email address.".into());
        }
        let at = now();
        let tries = match self.store.code(email)? {
            Some((_, expires, tries)) if at <= expires => {
                if tries >= CODE_TRIES {
                    return Err("Too many wrong codes; ask for a new one in ten minutes.".into());
                }
                if expires - CODE_MS > at - RESEND_MS {
                    return Err("A code was just sent; wait a minute before asking again.".into());
                }
                tries
            }
            _ => 0,
        };
        let mut n = [0u8; 4];
        getrandom::fill(&mut n).map_err(|e| format!("no random source: {e}"))?;
        let code = format!("{:06}", u32::from_be_bytes(n) % 1_000_000);
        self.store.put_code(
            email,
            &hash(&format!("{email}:{code}")),
            at + CODE_MS,
            tries,
        )?;
        mailer.send_code(email, &code)
    }

    /// Finish an emailed-code sign-in: the code must be right, fresh and not locked. Returns the person and a
    /// session token. `att` binds the session to an already-active machine when given (and is checked like any
    /// attestation).
    pub fn email_code_finish(
        &self,
        email: &str,
        code: &str,
        att: Option<&Attestation>,
    ) -> Result<(Person, String), String> {
        let email = &clean_email(email);
        let Some((want, expires, tries)) = self.store.code(email)? else {
            return Err("Ask for a sign-in code first.".into());
        };
        if now() > expires {
            let _ = self.store.delete_code(email);
            return Err("That code is done; ask for a new one.".into());
        }
        // Kept, not deleted: a fresh request must not reset the count while this code is live.
        if tries >= CODE_TRIES {
            return Err("Too many wrong codes; ask for a new one in ten minutes.".into());
        }
        if !ct_eq(hash(&format!("{email}:{code}")).as_bytes(), want.as_bytes()) {
            self.store.code_attempts(email)?;
            return Err("That code is not right.".into());
        }
        self.store.delete_code(email)?;
        self.signed_in(email, att, AttestPurpose::Signin)
    }

    /// Sign in with a provider credential the verifier trusts (the server gives a Google one).
    pub fn sign_in(
        &self,
        verifier: &dyn Claims,
        credential: &str,
        att: Option<&Attestation>,
    ) -> Result<(Person, String), String> {
        let email = clean_email(&verifier.email_of(credential)?);
        if !valid_email(&email) {
            return Err("the sign-in did not prove an email".into());
        }
        self.signed_in(&email, att, AttestPurpose::SigninGoogle)
    }

    fn signed_in(
        &self,
        email: &str,
        att: Option<&Attestation>,
        purpose: AttestPurpose,
    ) -> Result<(Person, String), String> {
        let person = match self.store.person_by_email(email)? {
            Some(p) => p,
            None => {
                let p = Person {
                    id: format!("p-{}", &token()?[..16]),
                    email: email.into(),
                    created_at: now(),
                };
                self.store.put_person(&p)?;
                p
            }
        };
        // A session bound to a machine keeps admitting machines; an unbound one cannot.
        let machine = match att {
            Some(a) => {
                let at = now();
                let m = self.checked_attestation(&person.id, a, purpose, at)?;
                match self.store.machine(&person.id, &m.key)? {
                    Some(stored) if stored.state == MachineState::Active => Some(stored.key),
                    _ => None,
                }
            }
            None => None,
        };
        let t = token()?;
        self.store
            .put_session(&hash(&t), &person.id, machine, now() + SESSION_MS)?;
        Ok((person, t))
    }

    /// The session a token opens: its person and bound machine, or nothing (expired sessions read as none).
    pub fn session(&self, token: &str) -> Result<Option<(Person, Session)>, String> {
        let Some(s) = self.store.session(&hash(token))? else {
            return Ok(None);
        };
        if now() > s.expires_at {
            return Ok(None);
        }
        // A session bound to a key that is no longer active is dead, whatever row a failed write left behind.
        if let Some(key) = &s.machine {
            match self.store.machine(&s.person_id, key)? {
                Some(m) if m.state == MachineState::Active => {}
                _ => return Ok(None),
            }
        }
        let Some(p) = self.store.person(&s.person_id)? else {
            return Ok(None);
        };
        Ok(Some((p, s)))
    }

    /// Register a machine: its attestation goes in as Pending until an active machine admits it. Re-registering
    /// a pending machine refreshes its attestation. An active or revoked key cannot register again.
    pub fn register_machine(&self, token: &str, att: &Attestation) -> Result<Machine, String> {
        let (person, _) = self
            .session(token)?
            .ok_or("sign in before registering a computer")?;
        let at = now();
        if att.nonce.is_none() {
            return Err("registration requires a fresh nonce".into());
        }
        let mut m = self.checked_attestation(&person.id, att, AttestPurpose::Register, at)?;
        if let Some(stored) = self.store.machine(&person.id, &m.key)? {
            if stored.state != MachineState::Pending {
                return Err("that computer is already registered".into());
            }
            m.state = stored.state;
            m.added_at = stored.added_at;
        }
        self.store.put_machine(&m)?;
        Ok(m)
    }

    /// Admit a pending machine. The caller's session must be bound to an already-active machine of the same
    /// person, so a token alone (or a session from the new, still-pending device) admits nothing. The one
    /// exception is the person's first machine: with nothing active yet there is no fleet to protect, so the
    /// account owner may admit it (that is how the first computer ever joins). First is the earliest registration
    /// renewed within [`FIRST_CLAIM_MS`]: a first computer lost before it admitted itself stops holding the place.
    /// `circle` is the signed device circle the admitting computer leaves for the new machine: the account
    /// carries it but does not read it (the device circle stays the trust authority for sync and asks).
    pub fn admit_machine(
        &self,
        token: &str,
        key_hex: &str,
        circle: Option<&str>,
        proof: Option<&Attestation>,
    ) -> Result<Machine, String> {
        let (person, s) = self
            .session(token)?
            .ok_or("sign in before admitting a computer")?;
        let key = KeyId::from_hex(key_hex).ok_or("the machine key is not a key")?;
        let proof = proof.ok_or("admission requires a signed challenge")?;
        if proof.nonce.is_none() || proof.name != admission_digest(key_hex, circle) {
            return Err("the admission proof does not match this computer".into());
        }
        let signer = self
            .checked_attestation(&person.id, proof, AttestPurpose::Admit, now())?
            .key;
        // Only the first computer may sign for itself. A lost bearer, even bound, cannot approve a new key.
        let at = now();
        let trusted = if s.machine == Some(signer) {
            self.store
                .machine(&person.id, &signer)?
                .is_some_and(|m| m.state == MachineState::Active)
        } else {
            let machines = self.store.machines(&person.id)?;
            let first = machines
                .iter()
                .find(|m| at - m.attested_at <= FIRST_CLAIM_MS);
            s.machine.is_none()
                && signer == key
                && circle.is_none()
                && first.is_some_and(|first| first.key == key)
                && machines.iter().all(|m| m.state == MachineState::Pending)
        };
        if !trusted {
            return Err("admit it from a computer this account already trusts".into());
        }
        let Some(mut m) = self.store.machine(&person.id, &key)? else {
            return Err("that computer has not registered".into());
        };
        if m.state != MachineState::Pending {
            return Err("that computer is not waiting".into());
        }
        m.state = MachineState::Active;

        if let Some(circle) = circle {
            self.store.set_machine_circle(&person.id, &key, circle)?;
            m.circle = Some(circle.into());
        }
        self.store
            .set_machine_state(&person.id, &key, MachineState::Active)?;
        Ok(m)
    }

    /// Bind this session to the machine its attestation names, when that machine is already Active: how an
    /// approved computer gets a session that can admit the next one, without signing in again.
    pub fn bind_session(&self, token: &str, att: &Attestation) -> Result<Session, String> {
        let (person, s) = self
            .session(token)?
            .ok_or("sign in before binding a computer")?;
        let at = now();
        let m = self.checked_attestation(&person.id, att, AttestPurpose::Bind, at)?;
        match self.store.machine(&person.id, &m.key)? {
            Some(stored) if stored.state == MachineState::Active => {
                self.store.set_session_machine(&hash(token), &m.key)?;
                Ok(Session {
                    machine: Some(m.key),
                    ..s
                })
            }
            _ => Err("that computer is not active on this account".into()),
        }
    }

    /// The index names a relay both computers already trust. Never take a URL or IP from the registry.
    pub fn publish_relay(&self, t: &str, a: &Attestation) -> Result<(), String> {
        let (p, s) = self.session(t)?.ok_or("Sign in first")?;
        let hint = a
            .name
            .parse::<u8>()
            .ok()
            .filter(|h| *h <= 7)
            .ok_or("Invalid relay hint")?;
        if a.nonce.is_none() {
            return Err("Missing relay nonce".into());
        }
        let signer = self
            .checked_attestation(&p.id, a, AttestPurpose::Relay, now())?
            .key;
        if s.machine != Some(signer)
            || !self
                .store
                .machine(&p.id, &signer)?
                .is_some_and(|m| m.state == MachineState::Active)
        {
            return Err("Computer is not active".into());
        }
        self.store.set_relay(&p.id, &signer, hint)
    }

    /// The person's machines, in the order they registered.
    pub fn machines(&self, token: &str) -> Result<Vec<Machine>, String> {
        let (person, _) = self
            .session(token)?
            .ok_or("sign in before listing computers")?;
        self.store.machines(&person.id)
    }

    /// Un-register one machine (a lost laptop). Needs a session bound to a different active machine and that
    /// machine's fresh signature over the removal, as admission does: a session token alone removes nothing.
    pub fn revoke_machine(
        &self,
        token: &str,
        key_hex: &str,
        proof: Option<&Attestation>,
    ) -> Result<(), String> {
        let (person, s) = self
            .session(token)?
            .ok_or("sign in before removing a computer")?;
        let bound = s
            .machine
            .ok_or("remove it from a computer this account already trusts")?;
        let proof = proof.ok_or("removal requires a signed challenge")?;
        if proof.nonce.is_none() || proof.name != revocation_digest(key_hex) {
            return Err("the removal proof does not match this computer".into());
        }
        let signer = self
            .checked_attestation(&person.id, proof, AttestPurpose::Revoke, now())?
            .key;
        if signer != bound {
            return Err("remove it from a computer this account already trusts".into());
        }
        match self.store.machine(&person.id, &bound)? {
            Some(m) if m.state == MachineState::Active => {}
            _ => return Err("remove it from a computer this account already trusts".into()),
        }
        let key = KeyId::from_hex(key_hex).ok_or("the machine key is not a key")?;
        if key == bound {
            return Err("a computer cannot remove itself".into());
        }
        // A lost laptop's session must not outlive it: listing, registering and signing out stay closed.
        if self.store.revoke_machine(&person.id, &key)? {
            Ok(())
        } else {
            Err("that computer is not active".into())
        }
    }

    /// Sign out everywhere: every session of the person dies. The trusted computers stay trusted, so whoever signs
    /// in next (the owner, or someone with their mailbox) is not handed the first-machine admission; a lost
    /// computer is removed with [`Registry::revoke_machine`]. Device-to-device links are untouched.
    pub fn sign_out_everywhere(&self, token: &str) -> Result<(), String> {
        let (person, _) = self.session(token)?.ok_or("sign in before signing out")?;
        self.store.delete_sessions(&person.id)
    }
}
