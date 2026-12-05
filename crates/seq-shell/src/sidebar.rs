//! The person's sidebar layout (core `sidebar`): read it, keep a new one, pin or unpin a row. `workspace` is a
//! workspace id (`None`: Main), `person` the member it belongs to ("me" on this computer). A write emits
//! `settings://changed` through `watch_chat_changes`, so every window draws the new layout.
use crate::Api;
use sequence_core::chatapi::ApiError;
use sequence_core::sidebar::SidebarLayout;

impl Api {
    pub fn sidebar_layout_get(
        &self,
        workspace: Option<String>,
        person: String,
    ) -> Result<SidebarLayout, ApiError> {
        self.ui_store()
            .lock()
            .unwrap()
            .sidebar_layout(workspace.as_deref(), &person)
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
}
