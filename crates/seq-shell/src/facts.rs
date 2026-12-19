//! Facts after a chat's turn (`sequence_core::memfacts`): the exchange the facts have not read yet goes to the cheap
//! model a dream runs on (`dream::Cheap`, never a costly one), in the session a chat is named in (an empty folder, every
//! tool request denied), and what it answers is kept as facts. Nobody waits on it; with no cheap model connected nothing
//! is asked and the lines are read with a later turn's.
use crate::dream::Cheap;
use sequence_core::memfacts::Learned;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::time::Duration;

/// How long the model may read the exchange before it is left for the next turn.
pub const FACTS_WAIT: Duration = Duration::from_secs(60);

/// Ask `cheap` what the new exchange in `thread_id` leaves, and keep it. `None` when there was nothing new to ask about,
/// or the model failed or said nothing within `wait` (the lines are asked again with the next turn's).
pub async fn learn(
    store: &Mutex<Store>,
    thread_id: i64,
    cheap: Cheap,
    wait: Duration,
) -> Option<Learned> {
    let ask = store
        .lock()
        .unwrap()
        .mem_facts_ask(thread_id)
        .ok()
        .flatten()?;
    if !crate::naming::may_read(
        &store.lock().unwrap_or_else(|e| e.into_inner()),
        thread_id,
        &cheap.account,
    ) {
        return None;
    }
    let raw = {
        let _active = crate::live::ACTIVE.begin(&cheap.agent);
        crate::naming::ask_on(
            cheap.live.as_deref(),
            cheap.program,
            cheap.account,
            cheap.args,
            &ask.prompt,
            wait,
        )
        .await?
    };
    match store.lock().unwrap().mem_facts_apply(&ask, &raw) {
        Ok(l) => Some(l),
        Err(why) => {
            eprintln!("facts: {why}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::group::{AgentOrigin, ChatMember};
    use sequence_core::memlayers::NoteFilter;
    use std::path::PathBuf;

    fn fake_claude() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    }

    fn cheap(program: PathBuf) -> Cheap {
        Cheap {
            live: None,
            agent: "claude".into(),
            label: "Haiku 5.5".into(),
            program,
            account: seq_providers::AccountEnv {
                provider: "claude".into(),
                ..Default::default()
            },
            args: vec![],
        }
    }

    fn facts(s: &Mutex<Store>) -> Vec<(String, String, String, bool)> {
        let mut v: Vec<_> = s
            .lock()
            .unwrap()
            .mem_notes("me", &NoteFilter::default())
            .unwrap()
            .into_iter()
            .map(|n| (n.entry.kind, n.entry.topic, n.entry.text, n.entry.reviewed))
            .collect();
        v.sort();
        v
    }

    /// The fake Claude reads an exchange the way a careful cheap model would: the person's "I prefer ..." is a fact
    /// about them, a link is a reference, and a greeting is nothing. Each exchange is read once, after its turn; a later
    /// one on the same preference changes that fact instead of adding one.
    #[tokio::test]
    async fn a_cheap_model_turns_each_exchange_into_facts_and_updates_them() {
        let store = Mutex::new(Store::memory_db().unwrap());
        let t = {
            let s = store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let chat = sequence_core::groupchat::chat_id_of(t);
            s.create_chat(&chat, "Launch").unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Mira"))
                .unwrap();
            let by = AgentOrigin::AddedBy { by: "me".into() };
            s.add_chat_member(&chat, &ChatMember::agent("rook", "Rook", "claude", by))
                .unwrap();
            s.add_message_by(t, "user", "text", "I prefer short answers.", Some("me"))
                .unwrap();
            s.add_message_by(
                t,
                "assistant",
                "text",
                "Noted. The style guide is at https://example.org/style.",
                Some("rook"),
            )
            .unwrap();
            t
        };
        let first = learn(&store, t, cheap(fake_claude()), FACTS_WAIT)
            .await
            .expect("the model answered");
        assert_eq!(first.added.len(), 2, "{first:?}");
        assert_eq!(
            facts(&store),
            [
                (
                    "reference".into(),
                    "example.org".into(),
                    "https://example.org/style came up in the chat.".into(),
                    false
                ),
                (
                    "user".into(),
                    "Short answers".into(),
                    "The person prefers short answers.".into(),
                    true
                ),
            ]
        );
        // Nothing new since: nothing is asked.
        assert!(learn(&store, t, cheap(fake_claude()), FACTS_WAIT)
            .await
            .is_none());
        // A greeting leaves nothing.
        {
            let s = store.lock().unwrap();
            s.add_message_by(t, "user", "text", "hello again", Some("me"))
                .unwrap();
            s.add_message_by(t, "assistant", "text", "Hi! What next?", Some("rook"))
                .unwrap();
        }
        let none = learn(&store, t, cheap(fake_claude()), FACTS_WAIT)
            .await
            .expect("asked");
        assert_eq!(none, Learned::default());
        assert_eq!(facts(&store).len(), 2);
        // The same preference said again with more: the fact changes, no second one.
        store
            .lock()
            .unwrap()
            .add_message_by(
                t,
                "user",
                "text",
                "I prefer short answers with the code first.",
                Some("me"),
            )
            .unwrap();
        let again = learn(&store, t, cheap(fake_claude()), FACTS_WAIT)
            .await
            .expect("asked");
        assert_eq!(
            (again.added.len(), again.updated.len()),
            (0, 1),
            "{again:?}"
        );
        let now = facts(&store);
        assert_eq!(now.len(), 2, "{now:?}");
        assert!(now.contains(&(
            "user".into(),
            "Short answers".into(),
            "The person prefers short answers with the code first.".into(),
            true
        )));
    }

    /// A model that cannot start or says nothing leaves the exchange unread, so the next turn asks about it again.
    #[tokio::test]
    async fn a_failed_ask_leaves_the_exchange_for_the_next_turn() {
        let store = Mutex::new(Store::memory_db().unwrap());
        let t = {
            let s = store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message_by(t, "user", "text", "I prefer short answers.", None)
                .unwrap();
            t
        };
        assert!(learn(
            &store,
            t,
            cheap(PathBuf::from("no-such-claude")),
            FACTS_WAIT
        )
        .await
        .is_none());
        assert!(facts(&store).is_empty());
        assert!(learn(&store, t, cheap(fake_claude()), FACTS_WAIT)
            .await
            .is_some());
        assert_eq!(facts(&store).len(), 1);
    }
}
