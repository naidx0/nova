//! Writing a run's events to the store without losing them silently. When the store cannot write (disk full, a locked
//! file), the run keeps going and its events are held, the chat is told once, and the held events are written as soon
//! as the store takes a write again.
use sequence_core::sync::Mutex;
use sequence_core::{AgentEvent, Store};

/// Most events held while the store is unwritable; past it the oldest are dropped (the chat was already told).
const SPOOL_MAX: usize = 2_000;

#[derive(Default)]
pub struct EventWriter {
    spool: Vec<AgentEvent>,
    told: bool,
}

impl EventWriter {
    /// Store `ev` (after any held events). Returns the one `Error` event to show when this is the first failure.
    #[cfg(test)]
    pub fn record(
        &mut self,
        store: &Mutex<Store>,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Option<AgentEvent> {
        self.record_inner(None, store, thread_id, agent, day, ev)
    }

    pub fn record_for_run(
        &mut self,
        store: &Mutex<Store>,
        run_id: &str,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Option<AgentEvent> {
        self.record_inner(Some(run_id), store, thread_id, agent, day, ev)
    }

    fn record_inner(
        &mut self,
        run_id: Option<&str>,
        store: &Mutex<Store>,
        thread_id: i64,
        agent: &str,
        day: &str,
        ev: &AgentEvent,
    ) -> Option<AgentEvent> {
        let s = store.lock().unwrap_or_else(|p| p.into_inner());
        let mut failure = None;
        self.spool.push(ev.clone());
        let mut written = 0;
        for held in &self.spool {
            let result = match run_id {
                Some(run_id) => s
                    .record_run_event_id(run_id, thread_id, agent, day, held)
                    .map(|_| ()),
                None => s.record_event(thread_id, agent, day, held),
            };
            match result {
                Ok(_) => written += 1,
                Err(e) => {
                    failure = Some(e.to_string());
                    break;
                }
            }
        }
        self.spool.drain(..written);
        if self.spool.len() > SPOOL_MAX {
            let extra = self.spool.len() - SPOOL_MAX;
            self.spool.drain(..extra);
        }
        match failure {
            Some(why) if !self.told => {
                self.told = true;
                Some(AgentEvent::Error {
                    message: format!(
                        "This chat could not be saved ({why}). The run goes on and what it says is kept until saving works again."
                    ),
                })
            }
            Some(_) => None,
            None => {
                self.told = false;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> AgentEvent {
        AgentEvent::Text {
            delta: t.into(),
            phase: None,
        }
    }

    #[test]
    fn a_store_that_cannot_write_is_said_once_and_the_held_events_are_written_when_it_can() {
        let d = std::env::temp_dir().join(format!("seq-savelog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let db = d.join("sequence.db");
        let store = Mutex::new(Store::open(&db).unwrap());
        let th = store
            .lock()
            .unwrap()
            .create_thread("T", "claude", None)
            .unwrap();
        // Another connection makes every message insert fail, as a full disk or a locked file would.
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute_batch(
            "CREATE TRIGGER no_messages BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk is full'); END;",
        )
        .unwrap();
        let mut w = EventWriter::default();
        let first = w.record(&store, th, "claude", "d0", &text("one"));
        assert!(
            matches!(&first, Some(AgentEvent::Error { message }) if message.contains("disk is full"))
        );
        assert!(
            w.record(&store, th, "claude", "d0", &text("two")).is_none(),
            "said once"
        );
        assert_eq!(store.lock().unwrap().messages(th, 0, 100).unwrap().len(), 0);
        raw.execute_batch("DROP TRIGGER no_messages").unwrap();
        assert!(w
            .record(&store, th, "claude", "d0", &text("three"))
            .is_none());
        let all: String = store
            .lock()
            .unwrap()
            .messages(th, 0, 100)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect::<Vec<_>>()
            .join("|");
        let at = |w: &str| {
            all.find(w)
                .unwrap_or_else(|| panic!("{w} was not stored: {all}"))
        };
        assert!(at("one") < at("two") && at("two") < at("three"), "{all}");
    }
}
