use super::share_human_message;
use sequence_core::approval::ApprovalHub;
use sequence_core::group::ChatMember;
use sequence_core::groupchat::chat_id_of;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::Arc;

fn api(store: Arc<Mutex<Store>>) -> crate::Api {
    let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
    crate::Api {
        store,
        trace_db_path: None,
        hub,
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    }
}

/// One owner line and one invite each write one room event. The invite also writes one guest.
/// Sending the same message again, and inviting the same person again, adds nothing.
#[test]
fn room_log_records_one_owner_message_and_one_invite() {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = {
        let s = store.lock().unwrap();
        let thread = s.create_thread("Launch", "claude", None).unwrap();
        let chat = chat_id_of(thread);
        s.create_chat(&chat, "Launch").unwrap();
        s.add_chat_member(&chat, &ChatMember::person("me", "Bo Chen"))
            .unwrap();
        s.add_message_by(thread, "user", "text", "hello room", Some("me"))
            .unwrap();
        thread
    };
    let app = api(store.clone());
    assert!(!share_human_message(&app, thread, "hello room").unwrap());
    assert!(!share_human_message(&app, thread, "hello room").unwrap());

    let s = store.lock().unwrap();
    let room = s.room_by_thread_id(thread).unwrap().expect("thread room");
    let events = s.room_events(&room.room_uid).unwrap();
    assert_eq!(events.len(), 1, "the same message id is one row");
    assert_eq!(events[0].kind, "message");
    assert_eq!(events[0].author_kind, "person");
    assert_eq!(events[0].author_id, "me");
    assert_eq!(events[0].seq, 1);
    let payload: serde_json::Value = serde_json::from_str(&events[0].payload_json).unwrap();
    assert_eq!(payload["text"], "hello room");
    assert!(payload["message_id"]
        .as_str()
        .unwrap()
        .chars()
        .all(|c| c.is_ascii_digit()));
    let message_id = payload["message_id"].as_str().unwrap().to_string();

    let chat = chat_id_of(thread);
    let ana = ChatMember::person("ana@acme.dev", "Ana");
    s.invite_chat_person(&chat, &ana, "me").unwrap();
    s.invite_chat_person(&chat, &ana, "me").unwrap();
    let events = s.room_events(&room.room_uid).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events.iter().filter(|e| e.kind == "message").count(), 1);
    let invite = events.iter().find(|e| e.kind == "invite").expect("invite");
    let invite_payload: serde_json::Value = serde_json::from_str(&invite.payload_json).unwrap();
    assert_eq!(invite_payload["message_id"], "invite:ana@acme.dev");
    assert_ne!(invite_payload["message_id"], message_id);
    let members = s.room_member_rows(&room.room_uid).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].member_id, "ana@acme.dev");
    assert_eq!(members[0].member_kind, "person");
    assert_eq!(members[0].role, "guest");
    assert_eq!(members[0].added_by.as_deref(), Some("me"));
    s.answer_chat_invite(&chat, "ana@acme.dev", true).unwrap();
    let members = s.room_member_rows(&room.room_uid).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].role, "member");
    assert_eq!(members[0].added_by.as_deref(), Some("me"));
    assert_eq!(s.room_events(&room.room_uid).unwrap().len(), 2);
}
