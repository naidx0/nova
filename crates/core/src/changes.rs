//! What changed in the store for the chat screens, so a shell can tell its window without polling: one hook per store
//! ([`Store::set_change_hook`]), called after a write commits. Each change names the event the shell forwards
//! (docs/CORE-API.md "Chat back ends for the Pilots redesign").
use crate::store::Store;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// A pilot's profile or pause changed: read `pilots_status` again.
    Pilots,
    /// What the person has seen in a thread moved.
    Unread { thread_id: i64 },
    /// A thread's goal, or the plan that stands in for one, changed.
    Goal { thread_id: i64 },
    /// A thread's next-turn queue changed.
    Queue { thread_id: i64 },
    /// Something waiting for the person was answered here: read `waiting_list` again.
    Waiting,
    /// A factory ticket was filed or moved: read `factory_board` again.
    Factory,
    /// The spend cap, guardrails or runtime settings changed.
    Control,
    /// A sandbox was added, changed or removed, or its setup passed: read `sandboxes_list` again.
    Sandboxes,
    /// Main's settings (`workspace: None`, so every workspace's) or one workspace's overrides changed.
    Settings { workspace: Option<String> },
    /// A notification was made: read `notifications_list` (the shell toasts it unless it is `quiet`).
    Notification { id: i64 },
    /// Notifications were marked read.
    NotificationsRead,
    /// Threads, their messages or their state came from another of the person's computers: read the thread list and an
    /// open thread again.
    Threads,
    /// A message was written in a thread here: read the sidebar again. A stream of pieces tells at most once per
    /// [`MESSAGE_TELL_WINDOW`]; a whole message and a turn's end tell at once ([`Store::message_written`]).
    Messages { thread_id: i64 },
}

impl Change {
    /// The event name a shell emits for it.
    pub fn event(&self) -> &'static str {
        match self {
            Change::Pilots => "pilots://status",
            Change::Unread { .. } => "thread://unread",
            Change::Goal { .. } => "goal://changed",
            Change::Queue { .. } => "queue://changed",
            Change::Waiting => "waiting://changed",
            Change::Factory => "factory://changed",
            Change::Control => "control://changed",
            Change::Sandboxes => "sandboxes://changed",
            Change::Settings { .. } => "settings://changed",
            Change::Notification { .. } => "notifications://new",
            Change::NotificationsRead => "notifications://read",
            Change::Threads => "threads://synced",
            Change::Messages { .. } => "thread://messages",
        }
    }
}

pub type ChangeHook = Box<dyn Fn(&Change) + Send>;

impl Store {
    /// Call `hook` after every change this store makes to pilots, unread marks, goals, queues, waiting items, tickets and controls. One hook: a second
    /// call replaces the first.
    pub fn set_change_hook(&mut self, hook: impl Fn(&Change) + Send + 'static) {
        self.hook = Some(Box::new(hook));
    }

    pub(crate) fn changed(&self, change: Change) {
        if let Some(hook) = &self.hook {
            hook(&change);
        }
    }

    /// A message row in `thread_id` committed. A streamed piece (`ends` false) tells [`Change::Messages`] only when
    /// the last tell is a [`MESSAGE_TELL_WINDOW`] old, else keeps it waiting; any other row (`ends` true: a whole
    /// line, a step, a turn's end) tells at once, with a waiting tell of another thread first. A stream therefore
    /// tells about once a frame, and its turn's end always tells.
    pub(crate) fn message_written(&self, thread_id: i64, ends: bool) {
        if self.hook.is_none() {
            return;
        }
        let tell = &self.message_tell;
        let now = std::time::Instant::now();
        if !ends {
            let due = tell
                .last
                .get()
                .is_none_or(|at| now.duration_since(at) >= MESSAGE_TELL_WINDOW);
            if !due {
                if let Some(other) = tell
                    .waiting
                    .replace(Some(thread_id))
                    .filter(|&o| o != thread_id)
                {
                    self.changed(Change::Messages { thread_id: other });
                }
                return;
            }
        }
        if let Some(other) = tell.waiting.take().filter(|&o| o != thread_id) {
            self.changed(Change::Messages { thread_id: other });
        }
        tell.last.set(Some(now));
        self.changed(Change::Messages { thread_id });
    }
}

/// The shortest gap between two [`Change::Messages`] tells for streamed pieces: one frame.
pub const MESSAGE_TELL_WINDOW: std::time::Duration = std::time::Duration::from_millis(16);

/// When a message last told, and the thread of a streamed piece still waiting to ([`Store::message_written`]).
#[derive(Default)]
pub(crate) struct MessageTell {
    last: std::cell::Cell<Option<std::time::Instant>>,
    waiting: std::cell::Cell<Option<i64>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Mutex;
    use std::sync::Arc;

    /// Every message write is told, a streamed piece no more than once a window: a whole line tells at once, a piece
    /// of another thread right after it waits or tells, and the next whole line tells that piece's thread first and
    /// then its own. Nothing is told without a hook.
    #[test]
    fn message_writes_tell_the_sidebar_and_a_waiting_piece_is_never_lost() {
        let mut s = Store::memory_db().unwrap();
        let a = s.create_thread("A", "claude", None).unwrap();
        let b = s.create_thread("B", "claude", None).unwrap();
        s.add_message(a, "user", "text", "unheard").unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let to = seen.clone();
        s.set_change_hook(move |c| {
            if let Change::Messages { thread_id } = c {
                to.lock().unwrap().push(*thread_id)
            }
        });
        s.add_message(a, "user", "text", "go").unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![a], "a whole line tells at once");
        s.add_text_events(b, &["x".into()]).unwrap();
        s.add_message(a, "user", "text", "again").unwrap();
        let got = seen.lock().unwrap().clone();
        assert_eq!(got.last(), Some(&a), "the whole line tells last: {got:?}");
        assert!(got[1..].contains(&b), "the piece in B is told: {got:?}");
        assert_eq!(
            Change::Messages { thread_id: a }.event(),
            "thread://messages"
        );
    }
}
