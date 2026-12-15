//! The person's sidebar layout (core `sidebar`): read it, keep a new one, pin or unpin a row. `workspace` is a
//! workspace id (`None`: Main), `person` the member it belongs to ("me" on this computer). A write emits
//! `settings://changed` through `watch_chat_changes`, so every window draws the new layout.
//!
//! Also hosts [`SidebarSnapshot`] and [`Api::sidebar_summary_snapshot`]: the sidebar's data, built on the store's
//! read owner ([`crate::store_actor::StoreActor`]) from `rooms JOIN room_summary` (`Store::list_room_summaries`) and
//! kept as one `Arc` until the store changes.
use crate::Api;
use sequence_core::chatapi::ApiError;
use sequence_core::rooms::RoomSummaryRow;
use sequence_core::sidebar::SidebarLayout;
use sequence_core::store::{Message, Thread, ThreadMark, ThreadStatus};
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use std::collections::HashMap;
use std::sync::Arc;

/// The sidebar's data, built on the store's read owner so `native/scenes/src/real.rs::sidebar()` never locks the
/// store on the window's thread.
#[derive(Debug, Clone)]
pub struct SidebarSnapshot {
    /// One indexed `rooms JOIN room_summary` read (Schema v55).
    pub room_summaries: Vec<RoomSummaryRow>,
    /// `room_summary` rows indexed by legacy `thread_id` for O(1) lookup.
    pub summary_by_thread: HashMap<i64, RoomSummaryRow>,
    /// Non-DM threads (`dm::without_dms(s.threads())`).
    pub threads: Vec<Thread>,
    /// Settled timestamps and thread colours (`Store::thread_marks`).
    pub thread_marks: HashMap<i64, ThreadMark>,
    /// Home workspace id per thread (`Store::thread_workspaces`).
    pub thread_workspaces: HashMap<i64, String>,
    /// Teammates / Pilots (`Store::teammates_in_workspace(None)`).
    pub teammates: Vec<Teammate>,
    /// Latest message/answer per non-busy, non-archived thread.
    pub replies: HashMap<i64, String>,
    /// Pilot DM thread id keyed by teammate id.
    pub pilot_dm_ids: HashMap<String, i64>,
    /// Pilot DM `Thread` records keyed by DM thread id.
    pub pilot_dms: HashMap<i64, Thread>,
    /// Pilot DM latest run outcome text keyed by DM thread id.
    pub pilot_outcomes: HashMap<i64, String>,
    /// Stored PR state (`session_pr_state` / `room_summary.pr_state`) for settled threads, keyed by thread id.
    pub settled_pr_states: HashMap<i64, String>,
    /// Waiting count from `Store::waiting(now_ms)`.
    pub store_waiting: usize,
    /// Of those, finished worktree threads left to merge (`Waiting::merges`).
    pub store_merges: usize,
    /// Thread id on which this snapshot was built (proves off-thread execution).
    pub built_on_thread: std::thread::ThreadId,
}

impl Default for SidebarSnapshot {
    fn default() -> Self {
        Self {
            room_summaries: Vec::new(),
            summary_by_thread: HashMap::new(),
            threads: Vec::new(),
            thread_marks: HashMap::new(),
            thread_workspaces: HashMap::new(),
            teammates: Vec::new(),
            replies: HashMap::new(),
            pilot_dm_ids: HashMap::new(),
            pilot_dms: HashMap::new(),
            pilot_outcomes: HashMap::new(),
            settled_pr_states: HashMap::new(),
            store_waiting: 0,
            store_merges: 0,
            built_on_thread: std::thread::current().id(),
        }
    }
}

const OUTCOME_ROWS: i64 = 40;

fn text_delta(body: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) if v["type"] == "text" => v["delta"].as_str().unwrap_or_default().to_string(),
        _ => body.to_string(),
    }
}

fn first_line(s: &str) -> Option<String> {
    s.lines()
        .map(str::trim)
        .find(|l| l.chars().any(char::is_alphanumeric))
        .map(str::to_string)
}

fn dm_outcome(s: &Store, dm: i64) -> Option<String> {
    let rows = s.messages(dm, 0, OUTCOME_ROWS).unwrap_or_default();
    let said = |m: &Message| {
        matches!(
            (m.role.as_str(), m.kind.as_str()),
            ("agent" | "assistant", "text")
        )
    };
    let marker = |m: &Message| {
        m.role == "user"
            || matches!(
                m.kind.as_str(),
                "exit"
                    | "model"
                    | "who"
                    | "note"
                    | "system"
                    | "done"
                    | "error"
                    | "approval_resolved"
            )
    };
    let mut went_on = false;
    for (i, m) in rows.iter().enumerate().rev() {
        if m.kind == "report" {
            let text = serde_json::from_str::<serde_json::Value>(&m.body)
                .ok()
                .and_then(|v| v["text"].as_str().map(str::to_string));
            return Some(
                text.filter(|t| first_line(t).is_some())
                    .unwrap_or_else(|| "Done".into()),
            );
        }
        if said(m) {
            if went_on {
                return Some("Done".into());
            }
            let start = rows[..i]
                .iter()
                .rposition(|r| !said(r))
                .map_or(0, |p| p + 1);
            let words: String = rows[start..=i]
                .iter()
                .map(|r| text_delta(&r.body))
                .collect();
            return Some(words)
                .filter(|w| first_line(w).is_some())
                .or_else(|| s.last_reply(dm).ok().flatten());
        }
        if !marker(m) {
            went_on = true;
        }
    }
    s.last_reply(dm).ok().flatten()
}

pub(crate) fn build_sidebar_snapshot(s: &Store) -> SidebarSnapshot {
    let room_summaries = s.list_room_summaries().unwrap_or_default();
    let summary_by_thread: HashMap<i64, RoomSummaryRow> = room_summaries
        .iter()
        .filter_map(|r| r.thread_id.map(|id| (id, r.clone())))
        .collect();
    let raw_threads = s.threads().unwrap_or_default();
    let threads = crate::dm::without_dms(s, raw_threads);
    let thread_marks = s.thread_marks().unwrap_or_default();
    let thread_workspaces = s.thread_workspaces().unwrap_or_default();
    let teammates = s.teammates_in_workspace(None).unwrap_or_default();

    let mut replies = HashMap::new();
    for t in &threads {
        if t.archived || ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working) {
            continue;
        }
        let is_channel = t.kind == "project";
        if !is_channel && t.worktree.is_some() {
            continue;
        }
        let said = if is_channel {
            s.last_said(t.id).ok().flatten()
        } else {
            // `preview` is the list's read of the newest agent text. A thread with none (the person's lines, a group
            // chat's members') has no answer to find, and looking for one reads the whole thread.
            t.preview
                .as_ref()
                .and_then(|_| s.last_answer(t.id).ok().flatten())
                .or_else(|| s.last_said(t.id).ok().flatten())
        };
        if let Some(text) = said {
            replies.insert(t.id, text);
        }
    }

    let mut pilot_dm_ids = HashMap::new();
    let mut pilot_dms = HashMap::new();
    let mut pilot_outcomes = HashMap::new();
    for m in &teammates {
        if let Some(dm_id) = crate::dm::dm_thread(s, &m.id) {
            pilot_dm_ids.insert(m.id.clone(), dm_id);
            if let Some(t) = s.thread(dm_id).ok().flatten() {
                pilot_dms.insert(dm_id, t);
            }
            if let Some(out) = dm_outcome(s, dm_id) {
                pilot_outcomes.insert(dm_id, out);
            }
        }
    }

    let mut settled_pr_states = HashMap::new();
    for (&tid, mark) in &thread_marks {
        if mark.settled_at.is_some() {
            let pr_state = summary_by_thread
                .get(&tid)
                .and_then(|r| r.pr_state.clone())
                .or_else(|| s.session_pr_state(tid).ok().flatten());
            if let Some(st) = pr_state {
                settled_pr_states.insert(tid, st);
            }
        }
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let waiting = s.waiting(now).unwrap_or_default();

    SidebarSnapshot {
        room_summaries,
        summary_by_thread,
        threads,
        thread_marks,
        thread_workspaces,
        teammates,
        replies,
        pilot_dm_ids,
        pilot_dms,
        pilot_outcomes,
        settled_pr_states,
        store_waiting: waiting.total,
        store_merges: waiting.merges,
        built_on_thread: std::thread::current().id(),
    }
}

impl Api {
    /// The sidebar as the store stands now, from the store's read owner: the same `Arc` until the store changes.
    pub fn sidebar_summary_snapshot(&self) -> Arc<SidebarSnapshot> {
        self.store_reads().sidebar()
    }

    pub fn sidebar_layout_get(
        &self,
        workspace: Option<String>,
        person: String,
    ) -> Result<SidebarLayout, ApiError> {
        self.reads(move |s| s.sidebar_layout(workspace.as_deref(), &person))
    }

    pub fn sidebar_layout_set(
        &self,
        workspace: Option<String>,
        person: String,
        layout: SidebarLayout,
    ) -> Result<SidebarLayout, ApiError> {
        self.store
            .lock()
            .unwrap()
            .sidebar_layout_set(workspace.as_deref(), &person, layout)
    }

    pub fn sidebar_pin(
        &self,
        workspace: Option<String>,
        person: String,
        key: String,
        pinned: bool,
    ) -> Result<SidebarLayout, ApiError> {
        self.store
            .lock()
            .unwrap()
            .sidebar_pin(workspace.as_deref(), &person, &key, pinned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::sync::Mutex;
    use sequence_core::Store;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[derive(Default)]
    struct Heard(Mutex<Vec<String>>);
    impl crate::Events for Heard {
        fn emit(&self, topic: &str, _: serde_json::Value) {
            self.0.lock().unwrap().push(topic.to_string());
        }
    }

    /// No agent CLI and no fake binary: the layout is the store's, and its writes reach the shell's events.
    #[test]
    fn the_layout_round_trips_per_workspace_and_a_pin_is_heard() {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        let heard = Arc::new(Heard::default());
        let api = Arc::new(Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: heard.clone(),
            live: Default::default(),
        });
        api.watch_chat_changes();
        let ws = api
            .workspaces_create("Harbor".into(), "me".into())
            .unwrap()
            .id;
        let fresh = api
            .sidebar_layout_get(Some(ws.clone()), "me".into())
            .unwrap();
        assert_eq!(
            fresh,
            SidebarLayout::default(),
            "a new workspace starts at the default"
        );
        let mine = SidebarLayout {
            sections: vec!["@direct".into(), "Website launch".into()],
            ..Default::default()
        };
        api.sidebar_layout_set(Some(ws.clone()), "me".into(), mine.clone())
            .unwrap();
        let pinned = api
            .sidebar_pin(Some(ws.clone()), "me".into(), "channel:t7".into(), true)
            .unwrap();
        assert_eq!(pinned.sections, mine.sections, "a pin keeps the order");
        assert_eq!(pinned.pinned, ["channel:t7"]);
        assert_eq!(
            api.sidebar_layout_get(None, "me".into()).unwrap(),
            SidebarLayout::default(),
            "Main is its own"
        );
        let topics = heard.0.lock().unwrap().clone();
        assert_eq!(topics, ["settings://changed", "settings://changed"]);
        let err = api
            .sidebar_layout_get(Some("nope".into()), "me".into())
            .unwrap_err();
        assert_eq!(err.code, "not_found");
    }

    /// The sidebar's Delete: the thread (and its messages) leave the store, and a second delete finds nothing.
    #[test]
    fn thread_delete_removes_the_thread_from_the_store() {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(Heard::default()),
            live: Default::default(),
        };
        let (a, b) = {
            let s = api.store.lock().unwrap();
            (
                s.create_thread("Keep", "claude", None).unwrap(),
                s.create_thread("Drop", "claude", None).unwrap(),
            )
        };
        assert!(api.thread_delete(b).unwrap());
        let ids: Vec<i64> = api.list_threads().unwrap().iter().map(|t| t.id).collect();
        assert_eq!(ids, [a], "only the kept thread is listed");
        assert!(!api.thread_delete(b).unwrap(), "already gone");
    }

    /// Off-thread `sidebar_summary_snapshot` projects rooms, replies, workspaces, Pilot DMs, and settled PR state
    /// on the store's read owner, never the caller's thread.
    #[test]
    fn sidebar_summary_snapshot_projects_rooms_replies_dms_and_settled_off_thread() {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(Heard::default()),
            live: Default::default(),
        };
        let ws = api
            .workspaces_create("Harbor".into(), "me".into())
            .unwrap()
            .id;
        let (chan, chat, settled, waiting_tid) = {
            let s = api.store.lock().unwrap();
            let chan = s
                .create_thread_as("Launch", "claude", None, "project", None)
                .unwrap();
            let chat = s
                .create_thread_as("Notes", "claude", None, "chat", None)
                .unwrap();
            let settled = s
                .create_thread_as("Old fix", "claude", None, "chat", None)
                .unwrap();
            let waiting_tid = s
                .create_thread_as("Needs approval", "claude", None, "chat", None)
                .unwrap();
            s.add_message(chan, "user", "text", "Hello channel")
                .unwrap();
            s.add_message(chat, "assistant", "text", "Done with notes")
                .unwrap();
            s.set_thread_workspace(chat, &ws).unwrap();
            s.set_thread_settled(settled, true, 12345).unwrap();
            s.set_session_pr_state(settled, Some("merged")).unwrap();
            let m: sequence_core::teammates::Teammate = serde_json::from_value(
                serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&m).unwrap();
            (chan, chat, settled, waiting_tid)
        };
        let dm_id = api.teammate_dm("ada".into(), None).unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm_id, "assistant", "text", "Ready to help")
                .unwrap();
            s.set_status(waiting_tid, "waiting").unwrap();
        }
        let caller = std::thread::current().id();
        let snap = api.sidebar_summary_snapshot();
        assert_ne!(
            snap.built_on_thread, caller,
            "sidebar_summary_snapshot must read the store off the caller thread"
        );
        assert!(
            snap.summary_by_thread.contains_key(&chan)
                && snap.summary_by_thread.contains_key(&chat),
            "rooms JOIN room_summary covers active threads"
        );
        assert_eq!(
            snap.thread_workspaces.get(&chat).map(String::as_str),
            Some(ws.as_str())
        );
        assert_eq!(
            snap.replies.get(&chan).map(String::as_str),
            Some("Hello channel")
        );
        assert_eq!(
            snap.replies.get(&chat).map(String::as_str),
            Some("Done with notes")
        );
        assert_eq!(snap.pilot_dm_ids.get("ada").copied(), Some(dm_id));
        assert!(snap.pilot_dms.contains_key(&dm_id));
        assert_eq!(
            snap.pilot_outcomes.get(&dm_id).map(String::as_str),
            Some("Ready to help")
        );
        assert_eq!(
            snap.settled_pr_states.get(&settled).map(String::as_str),
            Some("merged")
        );
        assert_eq!(snap.store_waiting, 1);
    }

    /// A chat's reply line is its answer (`last_answer`), else its last line (`last_said`), a channel's its last line,
    /// whether an agent ever wrote in the thread or not: the answer over the person's later thanks, a group chat's
    /// member, the person alone, nothing said.
    #[test]
    fn a_threads_reply_line_is_its_answer_else_its_last_line() {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(Heard::default()),
            live: Default::default(),
        };
        let ids = {
            let s = api.store.lock().unwrap();
            let chat = |title| {
                s.create_thread_as(title, "claude", None, "chat", None)
                    .unwrap()
            };
            let answered = chat("Answered");
            s.add_message(answered, "user", "text", "research it")
                .unwrap();
            s.add_text_events(answered, &["The brief ".into(), "is ready.".into()])
                .unwrap();
            s.add_message(answered, "agent", "exit", "{}").unwrap();
            s.add_message(answered, "user", "text", "thanks").unwrap();
            let group = chat("Group");
            s.add_message(group, "user", "text", "who is on it?")
                .unwrap();
            s.add_message_by(group, "assistant", "text", "On it.", Some("mate:ada"))
                .unwrap();
            let alone = chat("Alone");
            s.add_message(alone, "user", "text", "note to self")
                .unwrap();
            let quiet = chat("Quiet");
            let channel = s
                .create_thread_as("Launch", "claude", None, "project", None)
                .unwrap();
            s.add_text_events(channel, &["Shipped.".into()]).unwrap();
            s.add_message(channel, "user", "text", "Nice").unwrap();
            [answered, group, alone, quiet, channel]
        };
        let snap = api.sidebar_summary_snapshot();
        let s = api.store.lock().unwrap();
        for t in ids {
            let said = s.last_said(t).unwrap();
            let want = if t == ids[4] {
                said
            } else {
                s.last_answer(t).unwrap().or(said)
            };
            assert_eq!(snap.replies.get(&t), want.as_ref(), "thread {t}");
        }
        let line = |i: usize| snap.replies.get(&ids[i]).map(String::as_str);
        assert_eq!(
            line(0),
            Some("The brief is ready."),
            "the answer, not the thanks"
        );
        assert_eq!(line(1), Some("On it."));
        assert_eq!(line(2), Some("note to self"));
        assert_eq!(line(3), None);
        assert_eq!(line(4), Some("Nice"));
    }
}
