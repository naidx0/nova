//! The hosted Worker (deploy/member-relay) speaks the same two routes as `seqd member-relay`. Opt in with
//! `SEQ_TEST_RELAY=127.0.0.1:8799` while `npx wrangler dev --port 8799 --local` runs in deploy/member-relay; otherwise
//! the test does nothing.
use sequence_core::memberrelay::{new_box, post_address, RelayTransport};
use sequence_core::members::{Invite, MemberTransport, Role};
use sequence_core::people::Envelope;
use std::collections::HashMap;

#[test]
fn the_worker_carries_an_invite_like_the_rust_relay() {
    let Ok(addr) = std::env::var("SEQ_TEST_RELAY") else {
        return;
    };
    let (max_box, kim_box) = (new_box(), new_box());
    let max = RelayTransport {
        addr: addr.clone(),
        my_box: max_box.clone(),
        boxes: HashMap::from([("kim".to_string(), post_address(&kim_box))]),
        keys: HashMap::new(),
        http: None,
        seal: None,
    };
    let kim = RelayTransport {
        addr,
        my_box: kim_box.clone(),
        boxes: HashMap::new(),
        keys: HashMap::new(),
        http: None,
        seal: None,
    };
    let invite = Invite {
        project: "launch".into(),
        invited_by: "max".into(),
        invitee: "kim".into(),
        role: Role::Member,
        code: "c0de".into(),
        state: "pending".into(),
        created_at: 1,
        expires_at: 2,
        accepted_by: None,
    };
    max.send_invite(&invite).unwrap();
    assert!(max.poll().unwrap().is_empty());
    let got = kim.poll().unwrap();
    assert_eq!(got.len(), 1);
    let Envelope::Invite {
        invite: i,
        from_box,
    } = &got[0]
    else {
        panic!("{got:?}")
    };
    // H5: the answer goes to Max's post address, never Max's box secret.
    assert_eq!(
        (i.code.as_str(), from_box.as_str()),
        ("c0de", post_address(&max_box).as_str())
    );
    assert!(kim.poll().unwrap().is_empty(), "taken once");
    // Max holds Kim's card (her post address) and cannot take her mail with it.
    max.send_invite(&invite).unwrap();
    let thief = RelayTransport {
        my_box: post_address(&kim_box),
        boxes: HashMap::new(),
        ..max
    };
    assert!(thief.poll().is_err(), "a post address is never read");
    assert_eq!(kim.poll().unwrap().len(), 1, "the mail is still Kim's");
}
