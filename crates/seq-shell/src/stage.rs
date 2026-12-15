//! One Stage per room: the tabs open beside a conversation, which one is in front, and their row in
//! `room_stage_tabs` (CORE-API "Stage tabs (schema 56)"). Every view that holds tabs (a conversation's Pages, the v2
//! Tools split) keeps one [`StageController`] and draws from it; what a tab shows (`T`) is the view's own.
use sequence_core::rooms::{stage_artifact_id, StageTabRecord, STAGE_TAB_KINDS};
use sequence_core::Store;

/// One open tab: its key in the room, its kind (one of [`STAGE_TAB_KINDS`] to be kept across a restart), the
/// artifact it shows (an `artifact` tab), its title, and what the view draws for it.
#[derive(Clone, Debug, PartialEq)]
pub struct StageTab<T> {
    pub key: String,
    pub kind: String,
    pub artifact_id: Option<String>,
    pub title: String,
    pub item: T,
}

/// A room's open tabs, in order, and the one in front.
#[derive(Clone, Debug, PartialEq)]
pub struct StageController<T> {
    tabs: Vec<StageTab<T>>,
    active: Option<usize>,
}

impl<T> Default for StageController<T> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
        }
    }
}

impl<T> StageController<T> {
    pub fn tabs(&self) -> &[StageTab<T>] {
        &self.tabs
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn active_tab(&self) -> Option<&StageTab<T>> {
        self.tabs.get(self.active?)
    }

    pub fn active_mut(&mut self) -> Option<&mut StageTab<T>> {
        self.tabs.get_mut(self.active?)
    }

    pub fn tab_mut(&mut self, i: usize) -> Option<&mut StageTab<T>> {
        self.tabs.get_mut(i)
    }

    /// The tab showing artifact `id`.
    pub fn position_of_artifact(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| t.artifact_id.as_deref() == Some(id))
    }

    pub fn position_of_key(&self, key: &str) -> Option<usize> {
        self.tabs.iter().position(|t| t.key == key)
    }

    /// Opens `tab` in front. A tab already open for the same artifact (else the same key) is brought forward and takes
    /// the new contents in its place; anything else is added at the end. Returns its index.
    pub fn open(&mut self, tab: StageTab<T>) -> usize {
        let at = tab
            .artifact_id
            .as_deref()
            .and_then(|id| self.position_of_artifact(id))
            .or_else(|| self.position_of_key(&tab.key));
        let i = match at {
            Some(i) => {
                self.tabs[i] = tab;
                i
            }
            None => {
                self.tabs.push(tab);
                self.tabs.len() - 1
            }
        };
        self.active = Some(i);
        i
    }

    /// Brings tab `i` to the front; `false` when there is no such tab.
    pub fn focus(&mut self, i: usize) -> bool {
        if i >= self.tabs.len() {
            return false;
        }
        self.active = Some(i);
        true
    }

    /// Closes tab `i`. The front tab closing hands the front to the tab now at its place (else the last one).
    pub fn close(&mut self, i: usize) -> Option<StageTab<T>> {
        if i >= self.tabs.len() {
            return None;
        }
        let gone = self.tabs.remove(i);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
            a => a,
        };
        Some(gone)
    }

    pub fn clear(&mut self) {
        self.tabs.clear();
        self.active = None;
    }

    /// Moves tab `from` to index `to`; the front tab stays in front wherever it lands.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        let front = self.active.map(|a| self.tabs[a].key.clone());
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = front.and_then(|k| self.position_of_key(&k));
        true
    }

    /// The rows `room_stage_tabs` keeps: a tab of a kind the table does not hold (a pull request) stays in memory.
    pub fn records(&self) -> Vec<StageTabRecord> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| STAGE_TAB_KINDS.contains(&t.kind.as_str()))
            .map(|(i, t)| StageTabRecord {
                tab_key: t.key.clone(),
                tab_kind: t.kind.clone(),
                artifact_id: t.artifact_id.clone(),
                title: t.title.clone(),
                position: i as i64,
                active: self.active == Some(i),
            })
            .collect()
    }

    /// Writes the open tabs over room `room_uid`'s rows.
    pub fn save(&self, store: &Store, room_uid: &str) -> rusqlite::Result<()> {
        store.save_room_stage_tabs(room_uid, &self.records())
    }

    /// The tabs `records` names, in their order, each built by `item` (a row it returns `None` for is left out:
    /// the artifact is gone). The row saved in front is in front, else the last tab.
    pub fn restore(
        records: &[StageTabRecord],
        mut item: impl FnMut(&StageTabRecord) -> Option<T>,
    ) -> Self {
        let mut out = Self::default();
        for r in records {
            let Some(it) = item(r) else { continue };
            out.tabs.push(StageTab {
                key: r.tab_key.clone(),
                kind: r.tab_kind.clone(),
                artifact_id: r.artifact_id.clone(),
                title: r.title.clone(),
                item: it,
            });
            if r.active {
                out.active = Some(out.tabs.len() - 1);
            }
        }
        if out.active.is_none() && !out.tabs.is_empty() {
            out.active = Some(out.tabs.len() - 1);
        }
        out
    }

    /// Room `room_uid`'s saved tabs ([`Self::restore`]).
    pub fn load(
        store: &Store,
        room_uid: &str,
        item: impl FnMut(&StageTabRecord) -> Option<T>,
    ) -> rusqlite::Result<Self> {
        Ok(Self::restore(&store.room_stage_tabs(room_uid)?, item))
    }
}

/// The room thread `thread` belongs to (made when it has none yet); `None` for a thread the store does not hold.
pub fn room_of(store: &Store, thread: i64) -> Option<String> {
    store
        .room_by_thread_id(thread)
        .ok()
        .flatten()
        .map(|r| r.room_uid)
}

/// The portable id of artifact `key` of thread `thread`: the id `room://open_artifact` carries and an `artifact` tab
/// keeps (`rooms::stage_artifact_id` over the thread's room).
pub fn artifact_id(store: &Store, thread: i64, key: &str) -> Option<String> {
    room_of(store, thread).map(|room| stage_artifact_id(&room, key).0)
}

impl crate::Api {
    /// Save a personal page from Artifacts. Takes the writer, so call off the UI thread.
    pub fn save_library_page(
        &self,
        edit: Option<(i64, String, i64)>,
        title: &str,
        text: &str,
    ) -> Result<(i64, String), String> {
        self.store
            .lock()
            .map_err(|e| e.to_string())?
            .save_library_page(edit, title, text)
    }

    /// Writes `rows`, a view's tabs, as thread `thread`'s room's Stage. The saved rows `keep` names (kinds the view
    /// does not draw) stay, behind them and none in front. Call it off the window's thread: it takes the writer.
    pub fn save_thread_stage(
        &self,
        thread: i64,
        rows: Vec<StageTabRecord>,
        keep: impl Fn(&StageTabRecord) -> bool,
    ) -> Result<(), String> {
        let s = self.store.lock().map_err(|e| e.to_string())?;
        let room = room_of(&s, thread).ok_or_else(|| format!("thread {thread} has no room"))?;
        let mut all = rows;
        for mut r in s
            .room_stage_tabs(&room)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|r| keep(r))
        {
            (r.position, r.active) = (all.len() as i64, false);
            all.push(r);
        }
        s.save_room_stage_tabs(&room, &all)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(key: &str, kind: &str, art: Option<&str>) -> StageTab<u32> {
        StageTab {
            key: key.into(),
            kind: kind.into(),
            artifact_id: art.map(str::to_string),
            title: key.to_uppercase(),
            item: 0,
        }
    }

    fn keys(s: &StageController<u32>) -> Vec<&str> {
        s.tabs().iter().map(|t| t.key.as_str()).collect()
    }

    #[test]
    fn open_adds_once_and_focuses_by_artifact_id_before_key() {
        let mut s = StageController::default();
        assert_eq!(s.open(tab("plan", "artifact", Some("a1"))), 0);
        assert_eq!(s.open(tab("files", "files", None)), 1);
        assert_eq!(s.active(), Some(1));
        // Same artifact under another key and title: the open tab comes forward with the new contents.
        let mut again = tab("renamed", "artifact", Some("a1"));
        again.item = 7;
        assert_eq!(s.open(again), 0);
        assert_eq!(s.len(), 2);
        assert_eq!(s.active(), Some(0));
        assert_eq!(s.active_tab().map(|t| t.item), Some(7));
        // A tab with no artifact matches by key.
        assert_eq!(s.open(tab("files", "files", None)), 1);
        assert_eq!(s.len(), 2);
        // Another artifact is another tab.
        assert_eq!(s.open(tab("mock", "artifact", Some("a2"))), 2);
        assert_eq!(s.position_of_artifact("a2"), Some(2));
        // The key is the room's key for a tab (`room_stage_tabs` keeps one row per key): one open under a key already
        // open replaces that tab.
        assert_eq!(s.open(tab("mock", "artifact", Some("a3"))), 2);
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn close_hands_the_front_to_a_neighbour_and_keeps_it_on_the_same_tab() {
        let mut s = StageController::default();
        for k in ["a", "b", "c", "d"] {
            s.open(tab(k, "artifact", Some(k)));
        }
        assert!(s.focus(2));
        assert!(!s.focus(9));
        // A tab before the front closes: the same tab stays in front.
        assert_eq!(s.close(0).map(|t| t.key), Some("a".into()));
        assert_eq!(s.active_tab().map(|t| t.key.as_str()), Some("c"));
        // The front tab closes: the one now at its place comes forward.
        s.close(1);
        assert_eq!(s.active_tab().map(|t| t.key.as_str()), Some("d"));
        // The last tab in front closes: the one before it comes forward.
        s.close(1);
        assert_eq!(s.active_tab().map(|t| t.key.as_str()), Some("b"));
        assert!(s.close(5).is_none());
        s.close(0);
        assert!(s.is_empty());
        assert_eq!(s.active(), None);
    }

    #[test]
    fn reorder_moves_a_tab_and_the_front_stays_in_front() {
        let mut s = StageController::default();
        for k in ["a", "b", "c"] {
            s.open(tab(k, "artifact", Some(k)));
        }
        s.focus(0);
        assert!(s.reorder(0, 2));
        assert_eq!(keys(&s), ["b", "c", "a"]);
        assert_eq!(s.active(), Some(2));
        assert!(s.reorder(2, 0));
        assert_eq!(keys(&s), ["a", "b", "c"]);
        assert!(!s.reorder(0, 3));
    }

    #[test]
    fn save_and_load_round_trip_through_room_stage_tabs() {
        let store = Store::memory_db().unwrap();
        let thread = store.create_thread("lead", "claude", None).unwrap();
        let room = room_of(&store, thread).expect("a thread has a room");
        let plan = artifact_id(&store, thread, "plan").unwrap();
        assert_eq!(plan, stage_artifact_id(&room, "plan").0);
        let mut s = StageController::default();
        s.open(tab("plan", "artifact", Some(&plan)));
        s.open(tab("traces", "traces", None));
        // A pull request tab has no kind in the table: it stays in memory and is not written.
        s.open(tab("pr/352", "pr", None));
        s.open(tab("mock", "artifact", None));
        s.reorder(3, 0);
        s.focus(1);
        s.save(&store, &room).unwrap();
        let rows = store.room_stage_tabs(&room).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.tab_key.as_str()).collect::<Vec<_>>(),
            ["mock", "plan", "traces"]
        );
        // The store derives an artifact tab's id when it has none.
        assert_eq!(
            rows[0].artifact_id.as_deref(),
            Some(stage_artifact_id(&room, "mock").as_str())
        );
        let back: StageController<u32> =
            StageController::load(&store, &room, |r| (r.tab_key != "plan").then_some(1)).unwrap();
        assert_eq!(
            keys(&back),
            ["mock", "traces"],
            "a gone artifact is left out"
        );
        assert_eq!(
            back.active_tab().map(|t| t.key.as_str()),
            Some("traces"),
            "the front tab gone: the last one"
        );
        let all: StageController<u32> = StageController::load(&store, &room, |_| Some(1)).unwrap();
        assert_eq!(all.active_tab().map(|t| t.key.as_str()), Some("plan"));
        assert_eq!(all.tabs()[1].artifact_id.as_deref(), Some(plan.as_str()));
        // Nothing saved in front: the last tab is.
        StageController::<u32>::default()
            .save(&store, &room)
            .unwrap();
        assert!(StageController::<u32>::load(&store, &room, |_| Some(1))
            .unwrap()
            .is_empty());
        let none = StageController::restore(
            &[StageTabRecord {
                tab_key: "x".into(),
                tab_kind: "files".into(),
                artifact_id: None,
                title: "X".into(),
                position: 0,
                active: false,
            }],
            |_| Some(1u32),
        );
        assert_eq!(none.active(), Some(0));
    }

    fn api() -> crate::Api {
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// A view writes its own tabs as a thread's Stage: the saved rows of kinds it does not draw stay, behind its own
    /// and none of them in front; a thread with no room is not written.
    #[test]
    fn a_thread_stage_write_keeps_the_rows_its_view_does_not_draw() {
        let api = api();
        let (thread, room) = {
            let s = api.store.lock().unwrap();
            let thread = s.create_thread("lead", "claude", None).unwrap();
            (thread, room_of(&s, thread).expect("a thread has a room"))
        };
        let mut before = StageController::default();
        before.open(tab("plan", "plan", None));
        before.open(tab("files", "files", None));
        before.save(&api.store.lock().unwrap(), &room).unwrap();
        let mut mine = StageController::default();
        mine.open(tab("terminal", "terminal", None));
        mine.open(tab("traces", "traces", None));
        mine.focus(0);
        api.save_thread_stage(thread, mine.records(), |r| r.tab_kind == "plan")
            .unwrap();
        let rows = api.store.lock().unwrap().room_stage_tabs(&room).unwrap();
        let kept: Vec<(&str, i64, bool)> = rows
            .iter()
            .map(|r| (r.tab_key.as_str(), r.position, r.active))
            .collect();
        assert_eq!(
            kept,
            [
                ("terminal", 0, true),
                ("traces", 1, false),
                ("plan", 2, false)
            ]
        );
        assert!(api
            .save_thread_stage(thread + 1, Vec::new(), |_| true)
            .is_err());
    }
}
