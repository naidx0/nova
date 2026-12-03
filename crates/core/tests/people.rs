//! D: contacts vs project members vs AI teammates, access scope, and invites between two machines over the mailbox
//! relay (two stores, two transports, one relay on 127.0.0.1). Fakes only; nothing leaves this machine.
use sequence_core::memberrelay::{new_box, post_address, serve, RelayTransport};
use sequence_core::members::{Loopback, MemberError, NotSent, Role};
use sequence_core::people::Envelope;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use serde_json::json;
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-people-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn store(tag: &str) -> Store {
    Store::open(tmp(tag).join("sequence.db")).unwrap()
}
fn mate(id: &str, name: &str) -> Teammate {
    serde_json::from_value(json!({"id": id, "name": name, "role": "Helper", "agent": "claude"}))
        .unwrap()
}

#[test]
fn a_contact_is_not_a_member_and_membership_is_per_project() {
    let s = store("scope");
    let net = Loopback::default();
    s.add_contact("kim", "Kim", None).unwrap();
    assert_eq!(s.contacts().unwrap().len(), 1);
    s.ensure_owner("alpha", "ana", "Ana").unwrap();
    s.ensure_owner("beta", "ana", "Ana").unwrap();
    // A contact opens nothing.
    assert_eq!(s.access("alpha", "kim").unwrap(), None);
    assert!(matches!(
        s.require_access("alpha", "kim", Role::Viewer),
        Err(MemberError::NotAllowed(_))
    ));

    let inv = s.invite(&net, "alpha", "ana", "kim", Role::Member).unwrap();
    s.accept_invite(&net, &inv.code, "kim", "Kim", &[mate("bo", "Bo")])
        .unwrap();
    assert_eq!(s.access("alpha", "kim").unwrap(), Some(Role::Member));
    assert_eq!(
        s.access("beta", "kim").unwrap(),
        None,
        "alpha's membership does not open beta"
    );
    assert_eq!(
        s.projects_of("kim").unwrap(),
        vec![("alpha".to_string(), Role::Member)]
    );

    // Kim's AI teammate reaches alpha through Kim's membership, and nowhere else.
    assert_eq!(
        s.resolve_mate("alpha", "ana", "mate:bo").unwrap().name,
        "Bo"
    );
    assert!(s.resolve_mate("beta", "ana", "mate:bo").is_err());
    assert!(s.shared_teammate_in("beta", "bo").is_none());
    let a = s.create_thread("in alpha", "claude", None).unwrap();
    s.set_thread_project(a, Some("alpha")).unwrap();
    let b = s.create_thread("in beta", "claude", None).unwrap();
    s.set_thread_project(b, Some("beta")).unwrap();
    let loose = s.create_thread("no project", "claude", None).unwrap();
    assert!(s.add_thread_teammate(a, "bo", "ana").unwrap().is_some());
    assert!(s.add_thread_teammate(b, "bo", "ana").unwrap().is_none());
    assert!(s.add_thread_teammate(loose, "bo", "ana").unwrap().is_none());

    // A viewer cannot use teammates; a stranger cannot either.
    let v = s.invite(&net, "alpha", "ana", "lee", Role::Viewer).unwrap();
    s.accept_invite(&net, &v.code, "lee", "Lee", &[]).unwrap();
    assert!(s.resolve_mate("alpha", "lee", "mate:bo").is_err());
    assert!(s.resolve_mate("alpha", "stranger", "mate:bo").is_err());

    // Kim leaves: Bo goes with Kim. Removing a contact does not touch memberships.
    s.remove_contact("kim").unwrap();
    assert_eq!(s.access("alpha", "kim").unwrap(), Some(Role::Member));
    s.remove_member("alpha", "kim", "kim").unwrap();
    assert!(s.resolve_mate("alpha", "ana", "mate:bo").is_err());
    assert!(s.find_teammate_for(a, "bo").is_none());
}

#[test]
fn two_machines_invite_and_accept_over_the_relay() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || serve(l));

    let (ana_box, kim_box) = (new_box(), new_box());
    assert_ne!(ana_box, kim_box);
    let ana = store("ana");
    let kim = store("kim");
    ana.add_contact("kim", "Kim", Some(&kim_box)).unwrap();
    kim.add_contact("ana", "Ana", Some(&ana_box)).unwrap();
    let book = |s: &Store| -> HashMap<String, String> {
        s.contacts()
            .unwrap()
            .into_iter()
            .filter_map(|c| Some((c.id, c.relay_box?)))
            .collect()
    };
    let ana_net = RelayTransport {
        addr: addr.clone(),
        my_box: ana_box.clone(),
        boxes: book(&ana),
        keys: HashMap::new(),
        http: None,
        seal: None,
    };
    let kim_net = RelayTransport {
        addr: addr.clone(),
        my_box: kim_box.clone(),
        boxes: book(&kim),
        keys: HashMap::new(),
        http: None,
        seal: None,
    };

    ana.ensure_owner("launch", "ana", "Ana").unwrap();
    let inv = ana
        .invite(&ana_net, "launch", "ana", "kim", Role::Member)
        .unwrap();
    assert!(
        ana_net.poll().unwrap().is_empty(),
        "the invite went to Kim's box, not Ana's"
    );

    let got = kim_net.poll().unwrap();
    assert_eq!(got.len(), 1);
    let Envelope::Invite { invite, from_box } = &got[0] else {
        panic!("{got:?}")
    };
    // Where Kim answers is Ana's post address (this relay is plain host:port, so a bare one), never Ana's box
    // secret: with the secret Kim could take Ana's mail (H5).
    assert_eq!(
        (invite.code.as_str(), from_box.as_str()),
        (inv.code.as_str(), post_address(&ana_box).as_str())
    );
    kim.apply_envelope(&got[0]).unwrap();
    kim.put_teammate(&mate("bo", "Bo")).unwrap();
    let bo = kim.teammate("bo").unwrap().unwrap();
    kim.accept_invite(&kim_net, &inv.code, "kim", "Kim", &[bo])
        .unwrap();
    assert!(kim_net.poll().unwrap().is_empty(), "drained");

    // Ana's machine has not seen it yet; then it polls and applies.
    assert_eq!(ana.access("launch", "kim").unwrap(), None);
    let back = ana_net.poll().unwrap();
    assert_eq!(back.len(), 1);
    ana.apply_envelope(&back[0]).unwrap();
    assert_eq!(ana.access("launch", "kim").unwrap(), Some(Role::Member));
    assert_eq!(
        ana.resolve_mate("launch", "ana", "mate:bo").unwrap().name,
        "Bo"
    );
    assert_eq!(ana.invites("launch").unwrap()[0].state, "accepted");

    // Replaying the accept, or an accept for a code Ana never issued, is refused.
    assert!(matches!(
        ana.apply_envelope(&back[0]),
        Err(MemberError::InviteClosed(_))
    ));
    let mut forged = back[0].clone();
    if let Envelope::Accept { invite, .. } = &mut forged {
        invite.code = "inv_forged".into();
    }
    assert!(matches!(
        ana.apply_envelope(&forged),
        Err(MemberError::NoSuchInvite)
    ));
    // An invite to someone with no box fails and leaves no open code.
    assert!(matches!(
        ana.invite(&ana_net, "launch", "ana", "nobody", Role::Member),
        Err(MemberError::NotSent(NotSent::NotAContact))
    ));
    assert!(ana
        .invites("launch")
        .unwrap()
        .iter()
        .all(|i| i.invitee != "nobody" || i.state == "revoked"));
}

#[test]
fn a_contact_key_roundtrips_and_only_64_lowercase_hex_is_taken() {
    let s = store("ckey");
    let key = "ab".repeat(32);
    s.add_contact_with_key("kim", "Kim", Some("box_kim"), Some(&key))
        .unwrap();
    let c = s.contact("kim").unwrap().unwrap();
    assert_eq!(c.key.as_deref(), Some(key.as_str()));
    assert_eq!(c.relay_box.as_deref(), Some("box_kim"));
    // Keys that are not 64 lowercase hex are refused.
    for bad in [
        "",
        "ab",
        &"AB".repeat(32),
        &"ab".repeat(33),
        &"g".repeat(64),
    ] {
        assert!(
            s.add_contact_with_key("kim", "Kim", None, Some(bad))
                .is_err(),
            "{bad:?}"
        );
    }
    // An update through the old signature keeps the key already stored.
    s.add_contact("kim", "Kim", None).unwrap();
    let c = s.contact("kim").unwrap().unwrap();
    assert_eq!(c.key.as_deref(), Some(key.as_str()));
    // A new key upserts; an explicit None clears.
    let key2 = "cd".repeat(32);
    s.add_contact_with_key("kim", "Kim", None, Some(&key2))
        .unwrap();
    assert_eq!(
        s.contact("kim").unwrap().unwrap().key.as_deref(),
        Some(key2.as_str())
    );
    s.add_contact_with_key("kim", "Kim", None, None).unwrap();
    assert_eq!(s.contact("kim").unwrap().unwrap().key, None);
}

#[test]
fn a_live_peer_key_counts_as_contact_for_the_person_who_holds_it() {
    let s = store("seen");
    let key = "ab".repeat(32);
    s.add_contact_with_key("kim", "Kim", None, Some(&key))
        .unwrap();
    assert_eq!(s.last_contact("kim").unwrap(), None);
    // What the pump runs while a link is up: the key notes contact for whoever's card carried it.
    assert!(s.note_contact_key(&key).unwrap());
    assert!(s.last_contact("kim").unwrap().is_some());
    // A key nobody holds notes nothing.
    assert!(!s.note_contact_key(&"ff".repeat(32)).unwrap());
}

#[test]
fn an_old_contacts_table_gains_the_key_column() {
    let dir = tmp("keymig");
    let path = dir.join("sequence.db");
    {
        let s = Store::open(&path).unwrap();
        s.add_contact("old", "Old", Some("box_old")).unwrap();
    }
    // A contacts table as a build before this change wrote it: same row, no key column.
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("ALTER TABLE contacts DROP COLUMN \"key\"")
        .unwrap();
    let has_key = c
        .prepare("SELECT 1 FROM pragma_table_info('contacts') WHERE name='key'")
        .unwrap()
        .exists([])
        .unwrap();
    assert!(!has_key, "the old shape");
    drop(c);
    // Open again: the guarded step adds the column, the row reads with no key, and new keys write.
    let s = Store::open(&path).unwrap();
    let old = s.contact("old").unwrap().expect("the row survived");
    assert_eq!(old.name, "Old");
    assert_eq!(old.key, None, "a row from before has no key");
    let key = "ef".repeat(32);
    s.add_contact_with_key("new", "New", None, Some(&key))
        .unwrap();
    assert_eq!(
        s.contact("new").unwrap().unwrap().key.as_deref(),
        Some(key.as_str())
    );
}

/// Robustness: the relay refuses a body that is not JSON (it would spoil the box for its reader), and an endless header;
/// good messages around them still arrive.
#[test]
fn the_relay_refuses_bad_requests_and_keeps_the_box_readable() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || sequence_core::memberrelay::serve(l));
    let raw = |req: &[u8]| -> String {
        let mut s = std::net::TcpStream::connect(&addr).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(15)))
            .unwrap();
        let _ = s.write_all(req);
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    };
    let post = |b: &str| {
        raw(format!(
            "POST /box/box_0123456789abcdef HTTP/1.1\r\nContent-Length: {}\r\n\r\n{b}",
            b.len()
        )
        .as_bytes())
    };
    assert!(post("{\"a\":1}").starts_with("HTTP/1.1 204"));
    assert!(post("not json").starts_with("HTTP/1.1 400"));
    assert!(post("[2]").starts_with("HTTP/1.1 204"));
    let mut long = b"GET /box/box_0123456789abcdef HTTP/1.1\r\nX: ".to_vec();
    long.extend(std::iter::repeat_n(b'a', 20_000));
    assert!(raw(&long).starts_with("HTTP/1.1 431"));
    let got = raw(b"GET /box/box_0123456789abcdef HTTP/1.1\r\n\r\n");
    let body = got.split_once("\r\n\r\n").unwrap().1;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!([{"a": 1}, [2]])
    );
}
