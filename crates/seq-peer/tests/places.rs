//! Ticket 466: `MessageKind::Places` — logged like a reaction, never prompts, fails closed on bad paths.
use crate::common::{key, World, CHAT};
use seq_peer::guard::LoopGuard;
use seq_peer::history::Past;
use seq_peer::id::Identity;
use seq_peer::member::MemberEvent;
use seq_peer::prompt::{route_mentions, Local};
use seq_peer::transport::Route;
use seq_peer::wire::{
    CallAttribution, Frame, MessageKind, Payload, PlacedFile, ReceiptState, Refusal,
    SignedEnvelope, WireError, MAX_PLACES_FILES, MAX_PLACES_PATH_BYTES,
};
use seq_peer::{HostEvent, Policy, Transport};
use sequence_core::group::{AgentOrigin, ChatMember, Envelope, EnvelopeBody};
use std::collections::BTreeMap;

fn file(path: &str, edit: bool, at: i64) -> PlacedFile {
    PlacedFile {
        path: path.into(),
        edit,
        at,
    }
}

fn places_sealed(
    seed: u8,
    seq: u64,
    from: &str,
    repo: &str,
    files: Vec<PlacedFile>,
    text: &str,
    mentions: Vec<String>,
) -> SignedEnvelope {
    let id = Identity::from_seed(&[seed; 32]);
    let p = Payload {
        chat: CHAT.into(),
        seq,
        sent_at: crate::common::T0,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("{from}-{seq}"),
                chat_id: CHAT.into(),
                from: from.into(),
                sent_at: crate::common::T0,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: text.into(),
                    mentions,
                },
            },
            hops: 0,
            msg: MessageKind::Places {
                repo: repo.into(),
                files,
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    SignedEnvelope::seal(&id, &p).unwrap()
}

fn places_bytes(
    seed: u8,
    seq: u64,
    from: &str,
    repo: &str,
    files: Vec<PlacedFile>,
    text: &str,
    mentions: Vec<String>,
) -> Vec<u8> {
    places_sealed(seed, seq, from, repo, files, text, mentions).to_bytes()
}

fn places_of(evs: &[MemberEvent]) -> Vec<(String, String, Vec<PlacedFile>)> {
    evs.iter()
        .filter_map(|e| match e {
            MemberEvent::Message {
                kind: MessageKind::Places { repo, files },
                from,
                text,
                mentions,
                ..
            } => {
                assert!(
                    text.is_empty() && mentions.is_empty(),
                    "places carried message content: {text:?} {mentions:?}"
                );
                Some((from.clone(), repo.clone(), files.clone()))
            }
            _ => None,
        })
        .collect()
}

fn host_places(evs: &[HostEvent]) -> Vec<(String, String, Vec<PlacedFile>)> {
    evs.iter()
        .filter_map(|e| match e {
            HostEvent::Message {
                kind: MessageKind::Places { repo, files },
                from,
                ..
            } => Some((from.clone(), repo.clone(), files.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_places_frame_reaches_members_and_replays() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[ana].s.take_events();
    w.peers[bo].s.take_events();
    w.host.take_events();
    let files = vec![file("src/main.rs", true, w.now)];
    w.hub.disconnect(key(3));
    w.peers[ana].s.raw_control(places_bytes(
        2,
        1,
        "ana",
        "codeforge",
        files.clone(),
        "",
        vec![],
    ));
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(1), Some(&ReceiptState::Stored));
    assert_eq!(
        host_places(&w.host.take_events()),
        vec![("ana".into(), "codeforge".into(), files.clone())]
    );
    assert_eq!(
        places_of(&w.peers[ana].s.take_events()),
        vec![("ana".into(), "codeforge".into(), files.clone())]
    );
    w.reconnect(bo);
    assert_eq!(
        places_of(&w.peers[bo].s.take_events()),
        vec![("ana".into(), "codeforge".into(), files.clone())]
    );
    // A late joiner replays the places themselves. An empty chat line would drop the paths.
    let cy = w.add(4, "cy", "Cy");
    let cev = w.peers[cy].s.take_events();
    let in_history: Vec<(String, String, Vec<PlacedFile>)> = cev
        .iter()
        .filter_map(|e| match e {
            MemberEvent::History { items } => Some(items),
            _ => None,
        })
        .flatten()
        .filter_map(|i| match i {
            Past::Places {
                from, repo, files, ..
            } => Some((from.clone(), repo.clone(), files.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        in_history,
        vec![("ana".into(), "codeforge".into(), files)],
        "a late joiner replays places, not a blank message: {cev:?}"
    );
    w.host
        .local_places(
            "codeforge",
            vec![file("Cargo.toml", false, w.now)],
            &mut w.hsink,
            w.now,
        )
        .unwrap();
    w.settle();
    let seen = places_of(&w.peers[bo].s.take_events());
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        (seen[0].0.as_str(), seen[0].1.as_str()),
        ("alex", "codeforge")
    );
}

#[test]
fn a_places_frame_with_text_a_bad_path_or_too_many_files_is_refused() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana]
        .s
        .send_op(
            seq_peer::MemberOp::AddAgent {
                member: ChatMember::agent(
                    "helper",
                    "helper",
                    "claude",
                    AgentOrigin::AddedBy { by: "ana".into() },
                ),
                attribution: None,
            },
            w.now,
        )
        .unwrap();
    w.settle();
    let long = "a".repeat(MAX_PLACES_PATH_BYTES + 1);
    let too_many: Vec<_> = (0..=MAX_PLACES_FILES)
        .map(|i| file(&format!("f{i}.rs"), false, w.now))
        .collect();
    let cases = [
        ("ana", vec![file("ok.rs", true, w.now)], "hi", vec![]),
        ("ana", vec![file(&long, true, w.now)], "", vec![]),
        ("ana", vec![file("/abs/path.rs", true, w.now)], "", vec![]),
        ("ana", vec![file("C:/abs.rs", true, w.now)], "", vec![]),
        (
            "ana",
            vec![file("src/../secret.rs", true, w.now)],
            "",
            vec![],
        ),
        ("ana", too_many, "", vec![]),
        (
            "ana",
            vec![file("ok.rs", true, w.now)],
            "",
            vec!["helper".into()],
        ),
        ("helper", vec![file("ok.rs", true, w.now)], "", vec![]),
    ];
    for (i, (from, files, text, mentions)) in cases.into_iter().enumerate() {
        w.peers[ana].s.raw_control(places_bytes(
            2,
            (i + 2) as u64,
            from,
            "codeforge",
            files,
            text,
            mentions,
        ));
    }
    // A places frame is not an agent event and not a billed call. Both doors refuse before the log.
    let id = Identity::from_seed(&[2; 32]);
    let agent_body = Payload {
        chat: CHAT.into(),
        seq: 10,
        sent_at: w.now,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: "ana-10".into(),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: w.now,
                reply_to: None,
                body: EnvelopeBody::Agent {
                    event: sequence_core::event::AgentEvent::Thinking {
                        text: "secret words".into(),
                    },
                },
            },
            hops: 0,
            msg: MessageKind::Places {
                repo: "codeforge".into(),
                files: vec![file("ok.rs", true, w.now)],
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &agent_body).unwrap().to_bytes());
    let billed = Payload {
        chat: CHAT.into(),
        seq: 11,
        sent_at: w.now,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: "ana-11".into(),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: w.now,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: String::new(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Places {
                repo: "codeforge".into(),
                files: vec![file("ok.rs", true, w.now)],
            },
            run: None,
            chain: vec![],
            attribution: vec![CallAttribution {
                caller: "ana".into(),
                agent: "helper".into(),
                owner: "ana".into(),
                account: String::new(),
                chat: CHAT.into(),
                root_run: String::new(),
            }],
            pilot_envelope: None,
        },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &billed).unwrap().to_bytes());
    w.settle();
    for seq in 2..=9 {
        assert_eq!(
            w.peers[ana].s.receipt(seq),
            Some(&ReceiptState::Refused {
                refusal: Refusal::BadPlaces
            }),
            "seq {seq}"
        );
    }
    assert_eq!(
        w.peers[ana].s.receipt(10),
        Some(&ReceiptState::Refused {
            refusal: Refusal::BadPlaces
        })
    );
    assert_eq!(
        w.peers[ana].s.receipt(11),
        Some(&ReceiptState::Refused {
            refusal: Refusal::BadAttribution
        })
    );
    let hev = w.host.take_events();
    assert_eq!(host_places(&hev).len(), 0);
    assert!(!format!("{hev:?}").contains("secret words"), "{hev:?}");
    assert_eq!(
        w.host.local_places(
            "codeforge",
            vec![file("../x", false, w.now)],
            &mut w.hsink,
            w.now
        ),
        Err(Refusal::BadPlaces)
    );
}

#[test]
fn a_places_frame_never_prompts_an_agent() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.raw_control(places_bytes(
        2,
        1,
        "ana",
        "codeforge",
        vec![file("src/lib.rs", true, w.now)],
        "",
        vec![],
    ));
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(1), Some(&ReceiptState::Stored));
    assert!(
        w.hsink.0.is_empty(),
        "places must not prompt: {:?}",
        w.hsink.0
    );
    assert!(w.peers[ana].sink.0.is_empty());
    // The kind gate, not the empty body: a places frame that names an agent still routes nowhere.
    let roster = w.host.roster().clone();
    let policy = Policy::default();
    let settings = BTreeMap::new();
    let teams: Vec<&seq_peer::Team> = vec![];
    let local = Local {
        roster: &roster,
        person: "alex",
        policy: &policy,
        settings: &settings,
        teams: &teams,
        trusted: None,
    };
    let mut loops = LoopGuard::default();
    let env = Envelope {
        v: 1,
        id: "ana-x".into(),
        chat_id: CHAT.into(),
        from: "ana".into(),
        sent_at: w.now,
        reply_to: None,
        body: EnvelopeBody::Text {
            text: "@claude read the repo".into(),
            mentions: vec!["claude".into()],
        },
    };
    let routes = route_mentions(
        &local,
        &key(2),
        &env,
        &MessageKind::Places {
            repo: "codeforge".into(),
            files: vec![file("src/lib.rs", true, w.now)],
        },
        0,
        &[],
        &[],
        None,
        &mut loops,
        w.now,
    );
    assert!(
        routes.is_empty(),
        "route_mentions ignores places: {routes:?}"
    );
}

#[test]
fn a_disguised_path_or_a_bad_repo_is_refused() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let specs: Vec<(String, Vec<PlacedFile>)> = vec![
        ("codeforge".into(), vec![file(" /etc/passwd", true, w.now)]),
        ("codeforge".into(), vec![file("\n/etc/passwd", true, w.now)]),
        ("codeforge".into(), vec![file("\0/etc/passwd", true, w.now)]),
        (
            "codeforge".into(),
            vec![file("%2e%2e/secret.rs", true, w.now)],
        ),
        (
            "codeforge".into(),
            vec![file("%2E%2e\\secret.rs", true, w.now)],
        ),
        ("codeforge".into(), vec![file("", true, w.now)]),
        (
            "codeforge".into(),
            vec![file("\u{2025}/secret.rs", true, w.now)],
        ),
        (
            "codeforge".into(),
            vec![file("a\u{ff0e}\u{ff0e}b", true, w.now)],
        ),
        ("../outside".into(), vec![file("ok.rs", true, w.now)]),
        (
            "r".repeat(MAX_PLACES_PATH_BYTES + 1),
            vec![file("ok.rs", true, w.now)],
        ),
        ("C:/dev/../etc".into(), vec![file("ok.rs", true, w.now)]),
        // An absolute repo root names the sender's home folder and user, and means nothing on another machine.
        (
            "C:/Users/devuser/app".into(),
            vec![file("ok.rs", true, w.now)],
        ),
        ("/home/devuser/app".into(), vec![file("ok.rs", true, w.now)]),
        (
            "codeforge".into(),
            vec![file("\\\\server\\share\\a.rs", true, w.now)],
        ),
        (
            "codeforge".into(),
            vec![file("\\\\?\\C:\\Windows\\a.rs", true, w.now)],
        ),
    ];
    for (i, (repo, files)) in specs.iter().enumerate() {
        w.peers[ana].s.raw_control(places_bytes(
            2,
            (i + 1) as u64,
            "ana",
            repo,
            files.clone(),
            "",
            vec![],
        ));
    }
    w.settle();
    for seq in 1..=specs.len() as u64 {
        assert_eq!(
            w.peers[ana].s.receipt(seq),
            Some(&ReceiptState::Refused {
                refusal: Refusal::BadPlaces
            }),
            "seq {seq}"
        );
    }
    assert_eq!(host_places(&w.host.take_events()).len(), 0);
    assert_eq!(
        w.host.local_places(
            "../out",
            vec![file("ok.rs", false, w.now)],
            &mut w.hsink,
            w.now
        ),
        Err(Refusal::BadPlaces)
    );
}

#[test]
fn a_boundary_places_frame_is_stored_and_an_outsider_is_dropped() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let head = w.host.head();
    w.host.take_events();
    let wide = "a".repeat(MAX_PLACES_PATH_BYTES);
    let many: Vec<_> = (0..MAX_PLACES_FILES)
        .map(|i| file(&format!("f{i}.rs"), i % 2 == 0, w.now))
        .collect();
    w.peers[ana].s.raw_control(places_bytes(
        2,
        1,
        "ana",
        "apps/web",
        vec![file(&wide, true, w.now)],
        "",
        vec![],
    ));
    w.peers[ana]
        .s
        .raw_control(places_bytes(2, 2, "ana", "", many, "", vec![]));
    // A key that never joined, a signature that is not the carrier, and bytes that are not a frame.
    let stranger = Identity::from_seed(&[9; 32]);
    let mut t = w.hub.connect(stranger.key());
    t.send(
        &Route::Peer(w.host.key()),
        places_bytes(
            9,
            1,
            "nope",
            "codeforge",
            vec![file("a.rs", true, w.now)],
            "secret",
            vec![],
        ),
    )
    .unwrap();
    w.peers[ana].s.raw_control(places_bytes(
        8,
        3,
        "ana",
        "codeforge",
        vec![file("a.rs", true, w.now)],
        "",
        vec![],
    ));
    w.peers[ana].s.raw_control(b"{".to_vec());
    w.settle();
    assert_eq!(w.peers[ana].s.receipt(1), Some(&ReceiptState::Stored));
    assert_eq!(w.peers[ana].s.receipt(2), Some(&ReceiptState::Stored));
    assert!(
        w.peers[ana].s.receipt(3).is_none(),
        "a mismatched signer is not a frame"
    );
    let evs = w.host.take_events();
    assert!(
        evs.iter()
            .any(|e| matches!(e, HostEvent::Dropped { why, .. } if why.contains("not a member"))),
        "{evs:?}"
    );
    assert!(
        evs.iter()
            .any(|e| matches!(e, HostEvent::Dropped { why, .. } if why.contains("carrier"))),
        "{evs:?}"
    );
    assert!(
        evs.iter()
            .any(|e| matches!(e, HostEvent::Dropped { why, .. } if why.contains("malformed"))),
        "{evs:?}"
    );
    assert_eq!(
        w.host.head(),
        head + 2,
        "only the two good frames are logged"
    );
    assert!(w.hsink.0.is_empty(), "{:?}", w.hsink.0);
}

#[test]
fn a_bad_places_log_is_not_shown_and_does_not_prompt() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let ana = w.add(2, "ana", "Ana");
    w.peers[ana].s.take_events();
    w.peers[ana].sink.0.clear();
    let host_seq = w.peers[ana].s.upto() + 1;
    let inner = places_sealed(
        2,
        1,
        "ana",
        "codeforge",
        vec![file("/etc/passwd", true, w.now)],
        "secret words",
        vec!["claude".into()],
    );
    let host_id = Identity::from_seed(&[1; 32]);
    let outer = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Log {
            host_seq,
            entry: Box::new(inner),
        },
    };
    let bytes = SignedEnvelope::seal(&host_id, &outer).unwrap().to_bytes();
    w.ht.send(&Route::Peer(key(2)), bytes).unwrap();
    w.settle();
    let evs = w.peers[ana].s.take_events();
    assert!(
        !evs.iter().any(|e| match e {
            MemberEvent::Message { text, .. } => text.contains("secret"),
            MemberEvent::History { items } => items.iter().any(|p| match p {
                Past::Message { text, .. } | Past::Thread { text, .. } => text.contains("secret"),
                _ => false,
            }),
            _ => false,
        }),
        "places must not surface message text: {evs:?}"
    );
    assert!(
        evs.iter().any(|e| matches!(e, MemberEvent::Dropped { .. })),
        "a bad places log is dropped: {evs:?}"
    );
    assert!(w.peers[ana].sink.0.is_empty(), "{:?}", w.peers[ana].sink.0);
}

#[test]
fn a_kind_an_old_peer_does_not_know_fails_closed() {
    let id = Identity::from_seed(&[2; 32]);
    let body = r#"{"chat":"c1","seq":1,"sent_at":5,"frame":{"kind":"chat","env":{"v":1,"id":"a-1","chat_id":"c1","from":"ana","sent_at":5,"body":{"kind":"text","text":"","mentions":[]}},"hops":0,"msg":{"type":"pigeon"},"chain":[]}}"#;
    let e = SignedEnvelope::sign_body(&id, body.to_string()).unwrap();
    assert!(matches!(
        SignedEnvelope::open(&e.to_bytes()),
        Err(WireError::Malformed(_))
    ));
    let p = Payload {
        chat: CHAT.into(),
        seq: 1,
        sent_at: 5,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: "a-1".into(),
                chat_id: CHAT.into(),
                from: "ana".into(),
                sent_at: 5,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: "".into(),
                    mentions: vec![],
                },
            },
            hops: 0,
            msg: MessageKind::Places {
                repo: "codeforge".into(),
                files: vec![file("a.rs", true, 5)],
            },
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    let e = SignedEnvelope::seal(&id, &p).unwrap();
    assert_eq!(SignedEnvelope::open(&e.to_bytes()).unwrap().payload, p);
    assert_eq!(
        serde_json::to_value(&p.frame).unwrap()["msg"],
        serde_json::json!({
            "type": "places",
            "repo": "codeforge",
            "files": [{"path": "a.rs", "edit": true, "at": 5}]
        })
    );
}

#[test]
fn a_member_drops_places_relayed_for_an_agent() {
    let mut w = World::new(Policy::default());
    w.host_agent("claude");
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo].s.take_events();
    // The host's key speaks for its agent, but places are a person's own: a relayed one for "claude" is dropped.
    let inner = places_sealed(
        1,
        90,
        "claude",
        "codeforge",
        vec![file("a.rs", true, w.now)],
        "",
        vec![],
    );
    let outer = Payload {
        chat: CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::Log {
            host_seq: w.peers[bo].s.upto() + 1,
            entry: Box::new(inner),
        },
    };
    let host_id = Identity::from_seed(&[1; 32]);
    let bytes = SignedEnvelope::seal(&host_id, &outer).unwrap().to_bytes();
    w.ht.send(&Route::Peer(key(3)), bytes).unwrap();
    w.settle();
    let evs = w.peers[bo].s.take_events();
    assert!(places_of(&evs).is_empty(), "{evs:?}");
    assert!(
        evs.iter()
            .any(|e| matches!(e, MemberEvent::Dropped { why } if why.contains("places"))),
        "{evs:?}"
    );
}
