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
}
