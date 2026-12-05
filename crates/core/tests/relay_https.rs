use sequence_core::memberrelay::{EnvelopeSeal, RelayHttp, RelayTransport};
use sequence_core::members::{Invite, MemberTransport, NotSent, Role};
use sequence_core::people::Envelope;
use sequence_core::sync::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// A relay in memory: every call is recorded, POST bodies are kept for the test to read, and GET
/// answers come from `replies` (empty box when nothing is queued).
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(String, String, String)>>,
    posts: Mutex<Vec<String>>,
    replies: Mutex<VecDeque<String>>,
}
impl RelayHttp for Fake {
    fn call(
        &self,
        base: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<(u16, String), String> {
        self.calls
            .lock()
            .unwrap()
            .push((base.into(), method.into(), path.into()));
        if method == "POST" {
            self.posts.lock().unwrap().push(body.into());
            return Ok((204, String::new()));
        }
        Ok((
            200,
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| "[]".into()),
        ))
    }
}

fn net(addr: &str, http: Option<Arc<dyn RelayHttp>>) -> RelayTransport {
    RelayTransport {
        addr: addr.into(),
        my_box: "mybox0123456789abcd".into(),
        boxes: HashMap::from([("kim".to_string(), "kimbox0123456789abcd".to_string())]),
        keys: HashMap::new(),
        http,
        seal: None,
    }
}

fn invite() -> Invite {
    Invite {
        code: "c".into(),
        project: "p".into(),
        invitee: "kim".into(),
        role: Role::Member,
        invited_by: "max".into(),
        state: "pending".into(),
        created_at: 1,
        expires_at: 2,
        accepted_by: None,
    }
}

#[test]
fn an_https_relay_goes_through_the_supplied_client_and_never_plain_tcp() {
    let fake = Arc::new(Fake::default());
    let t = net("https://relay.example/", Some(fake.clone()));
    t.send_invite(&invite()).unwrap();
    assert!(t.poll().unwrap().is_empty());
    let seen = fake.calls.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![
            (
                "https://relay.example".into(),
                "POST".into(),
                "/box/kimbox0123456789abcd".into()
            ),
            (
                "https://relay.example".into(),
                "GET".into(),
                "/box/mybox0123456789abcd".into()
            ),
        ]
    );
}

#[test]
fn an_https_relay_without_a_client_says_so_instead_of_sending_plain_text() {
    let e = net("https://relay.example", None).poll().unwrap_err();
    assert!(e.contains("no TLS client"), "{e}");
    let e = net("https://relay.example", None)
        .send_invite(&invite())
        .unwrap_err();
    assert!(
        matches!(&e, NotSent::Unreachable(m) if m.contains("no TLS client")),
        "{e}"
    );
}

/// A stand-in for seq_peer's SealBoxIdentity (core cannot depend on seq-peer): `seal` writes a
/// marker byte plus the plaintext reversed — no envelope text survives on the wire — and `open`
/// undoes it only while the marker is intact.
struct Flip;
impl EnvelopeSeal for Flip {
    fn seal(&self, to_key_hex: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        match to_key_hex.len() == 64 {
            true => Ok([vec![0x5E], plain.iter().rev().copied().collect()].concat()),
            false => Err("no usable key".into()),
        }
    }
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (m, rest) = sealed.split_first()?;
        (*m == 0x5E).then(|| rest.iter().rev().copied().collect())
    }
}

fn sealing(keys: HashMap<String, String>, http: Arc<Fake>) -> RelayTransport {
    RelayTransport {
        addr: "https://relay.example".into(),
        my_box: "mybox0123456789abcd".into(),
        boxes: HashMap::from([("kim".to_string(), "kimbox0123456789abcd".to_string())]),
        keys,
        http: Some(http),
        seal: Some(Arc::new(Flip)),
    }
}

#[test]
fn a_sealing_transport_never_posts_plaintext_and_drops_plaintext_it_polls() {
    let fake = Arc::new(Fake::default());
    let key = "ab".repeat(32);
    let t = sealing(HashMap::from([("kim".to_string(), key)]), fake.clone());
    let mut inv = invite();
    inv.code = "inv_c0de_leak_me".into();
    t.send_invite(&inv).unwrap();
    // The bytes the relay holds: the sealed wrapper only, the invite code nowhere in them.
    let posts = fake.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 1);
    let body = &posts[0];
    assert!(body.starts_with("{\"v\":1,\"sealed\":\""), "{body}");
    for s in ["inv_c0de_leak_me", "kind", "invite", "from_box", "kim"] {
        assert!(!body.contains(s), "the wire holds no plaintext: {body}");
    }
    // What comes back: a plaintext envelope (a relay serving a downgrade) is dropped, the sealed one opens.
    let plain = serde_json::to_string(&Envelope::Invite {
        invite: inv,
        from_box: "x".into(),
    })
    .unwrap();
    fake.replies
        .lock()
        .unwrap()
        .push_back(format!("[{plain},{body}]"));
    let got = t.poll().unwrap();
    assert_eq!(got.len(), 1, "only the sealed envelope opened");
    let Envelope::Invite { invite, .. } = &got[0] else {
        panic!("{got:?}")
    };
    assert_eq!(invite.code, "inv_c0de_leak_me");
    // A "sealed" value that does not open, and a box whose v is not 1, are dropped too.
    fake.replies
        .lock()
        .unwrap()
        .push_back("[{\"v\":1,\"sealed\":\"00\"}]".into());
    assert!(t.poll().unwrap().is_empty());
    fake.replies
        .lock()
        .unwrap()
        .push_back("[{\"v\":2,\"sealed\":\"5e00\"}]".into());
    assert!(t.poll().unwrap().is_empty());
}

#[test]
fn a_contact_without_a_key_cannot_be_sent_a_sealed_envelope() {
    let fake = Arc::new(Fake::default());
    let t = sealing(HashMap::new(), fake.clone());
    let e = t.send_invite(&invite()).unwrap_err();
    assert_eq!(e, NotSent::NotAContact);
    assert!(
        fake.posts.lock().unwrap().is_empty(),
        "no plaintext fallback reached the relay"
    );
    // A key on a different contact's card does not help either.
    let t = sealing(
        HashMap::from([("someone_else".to_string(), "ab".repeat(32))]),
        fake,
    );
    assert!(t.send_invite(&invite()).is_err());
}
