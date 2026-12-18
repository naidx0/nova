//! A thread's folder and worktree: shipping, pull requests, checkpoints and the poll loops.
use super::*;
use sequence_core::worktree;

/// The app's runs in flight.
/// How long the commit and pull request writer may take before Ship goes on without it (a diff reads longer than a
/// chat's first line).
pub(super) const WRITE_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// What the events poll loop did, for its tests: `checks` counts each read of the feed registrations (one per loop
/// iteration), `pulls` each feed pass, `parked` each time it went back to wait.
#[derive(Default)]
pub(crate) struct EventsPollCounts {
    pub(crate) checks: AtomicU64,
    pub(crate) pulls: AtomicU64,
    pub(crate) parked: AtomicU64,
}

/// A writing side thread's worktree as the UI shows it (`thread://spawned`, `thread://report`, `thread://worktree`):
/// its branch, and while it is there its folder and the lines it adds and removes against the merge base.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct WorktreeView {
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
    /// The diff stat, for the lead's `await`.
    #[serde(skip)]
    pub stat: String,
    /// Why a finished writer's worktree was not removed: what is uncommitted, or the commits not merged yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// Writing side threads' git worktrees (polish 3.1, decision D2; `sequence_core::worktree`).
impl Live {
    /// The folder a thread works in: its own worktree when it has one that is still there, else its project folder.
    pub fn lead_folder(&self, thread: i64) -> Option<PathBuf> {
        let s = self.store.guard();
        if let Some((dir, _)) = s.thread_worktree(thread).ok().flatten() {
            let dir = PathBuf::from(dir);
            if dir.is_dir() {
                return Some(dir);
            }
        }
        s.thread(thread)
            .ok()
            .flatten()
            .and_then(|t| t.project)
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
    }

    /// The folder a writing side thread works in: its worktree, made from `from` (its lead's folder) the first time and
    /// from the same place again after a merge removed it, on the base branch the thread picked (else the current one), and recorded on the thread (the folder inside the worktree
    /// that matches `from`, and `from`). `None` when that folder is not in a git repository with a commit: the thread
    /// shares it, as before. Blocking (git).
    pub fn work_folder(&self, tid: i64, from: Option<&Path>) -> Result<Option<PathBuf>, String> {
        let recorded = self
            .store
            .guard()
            .thread_worktree(tid)
            .map_err(|e| e.to_string())?;
        // A worktree recorded and still there is not made again: only a new one runs the project's setup.
        let made_before = recorded
            .as_ref()
            .is_some_and(|(dir, _)| !dir.is_empty() && Path::new(dir).is_dir());
        let from = match (recorded, from) {
            (Some((_, repo)), _) => PathBuf::from(repo),
            (None, Some(f)) => f.to_path_buf(),
            (None, None) => return Ok(None),
        };
        if !worktree::is_repo(&from) {
            return Ok(None);
        }
        let base = self
            .store
            .guard()
            .kv(&worktree_base_key(tid))
            .ok()
            .flatten()
            .filter(|b| !b.is_empty());
        let (from_origin, prefix) = {
            let s = self.store.guard();
            let ws = s.thread_workspace(tid).ok().flatten();
            (
                sequence_core::settings::worktrees_from_origin(&s, ws.as_deref()),
                sequence_core::settings::branch_prefix(&s, ws.as_deref()),
            )
        };
        let wt = worktree::create_from(
            &self.data,
            &from,
            &self.worktree_key(tid),
            base.as_deref(),
            from_origin,
            &prefix,
        )?;
        let dir = wt.path.join(worktree::subdir(&from).unwrap_or_default());
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
        self.store
            .guard()
            .set_thread_worktree(tid, Some((&dir.to_string_lossy(), &from.to_string_lossy())))
            .map_err(|e| e.to_string())?;
        if !made_before {
            if let Some(made) = self.worktree_made.get() {
                // Keyed as the thread's own scope is everywhere else: by the project it belongs to.
                let project = super::thread_project(&self.store.guard(), tid)
                    .unwrap_or_else(|| from.to_string_lossy().into_owned());
                made(tid, &dir, &project);
            }
        }
        Ok(Some(dir))
    }

    /// The folder a turn in `thread` runs in when the thread has a worktree recorded (made again when a merge removed
    /// it), so the person's own message in a writer's thread edits its worktree, never the project. `None`: it has none.
    pub async fn turn_worktree(self: &Arc<Self>, thread: i64) -> Result<Option<PathBuf>, String> {
        let recorded = self
            .store
            .guard()
            .thread_worktree(thread)
            .map_err(|e| e.to_string())?;
        // An empty folder: the thread was started "New worktree" or its last one was merged or discarded away.
        let fresh = matches!(&recorded, Some((dir, _)) if dir.is_empty());
        if recorded.is_none() {
            return Ok(None);
        }
        let live = self.clone();
        let dir = crate::rt::spawn_blocking(move || live.work_folder(thread, None))
            .await
            .map_err(|e| e.to_string())??;
        if fresh && dir.is_some() {
            let live = self.clone();
            let view = crate::rt::spawn_blocking(move || live.worktree_view(thread))
                .await
                .ok()
                .flatten();
            if let Some(view) = view {
                self.emit_worktree(thread, "made", &view, json!({}));
            }
        }
        Ok(dir)
    }

    /// Side thread `tid`'s worktree as recorded, while it is still there.
    pub(crate) fn worktree_of(&self, tid: i64) -> Result<worktree::Worktree, String> {
        let (dir, from) = self
            .store
            .guard()
            .thread_worktree(tid)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                format!("thread {tid} has no worktree: it worked in its lead's folder")
            })?;
        if dir.is_empty() {
            return Err(format!(
                "thread {tid}'s worktree was merged or discarded; its next turn gets a fresh one"
            ));
        }
        worktree::open(&self.data, Path::new(&from), &self.worktree_key(tid))
    }

    /// What thread `tid`'s worktree and branch are called: `bot-<bot>-<proposal>` for an approved bot chat, else the thread id.
    pub fn worktree_key(&self, tid: i64) -> String {
        self.store
            .guard()
            .bot_worktree_key(tid)
            .unwrap_or_else(|| tid.to_string())
    }

    /// Side thread `tid`'s worktree as the UI and its lead see it now; `None` for a thread without one. Blocking (git).
    pub(super) fn worktree_view(&self, tid: i64) -> Option<WorktreeView> {
        let wt = self.worktree_of(tid).ok()?;
        let folder = self
            .store
            .guard()
            .thread_worktree(tid)
            .ok()
            .flatten()
            .map(|(dir, _)| dir)
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| wt.path.to_string_lossy().into_owned());
        let mut view = WorktreeView {
            branch: wt.branch.clone(),
            path: Some(folder),
            added: None,
            removed: None,
            stat: String::new(),
            left: None,
        };
        match worktree::diff(&wt, 0) {
            Ok(d) => {
                view.added = Some(d.files.iter().filter_map(|f| f.added).sum());
                view.removed = Some(d.files.iter().filter_map(|f| f.removed).sum());
                view.stat = d.stat;
            }
            Err(e) => view.stat = format!("its diff could not be read: {e}"),
        }
        Some(view)
    }

    /// [`Live::worktree_view`] off the async runtime: a writer's branch and diff for its lead's `await` and the UI.
    pub(super) async fn worktree_note(self: &Arc<Self>, tid: i64) -> Option<WorktreeView> {
        let live = self.clone();
        crate::rt::spawn_blocking(move || live.worktree_view(tid))
            .await
            .ok()
            .flatten()
    }

    /// A finished writer's worktree, wrapped up: removed with its branch when it is clean and
    /// its branch is merged (a writer that wrote nothing has nothing to merge), `None` then, with `thread://worktree`
    /// `finish` sent. Otherwise left as it is, never forced, and the view says why in `left`. Blocking (git).
    pub fn wrap_up_worktree(&self, tid: i64) -> Option<WorktreeView> {
        let wt = self.worktree_of(tid).ok()?;
        let done = worktree::finish(&wt);
        if done.removed {
            let _ = self.store.guard().end_thread_worktree(tid);
            let gone = WorktreeView {
                branch: wt.branch,
                path: None,
                added: None,
                removed: None,
                stat: String::new(),
                left: None,
            };
            self.emit_worktree(tid, "finish", &gone, json!({}));
            return None;
        }
        let mut view = self.worktree_view(tid)?;
        view.left = done.left;
        Some(view)
    }

    /// [`Live::wrap_up_worktree`] off the async runtime: what a finished writer's lead and the UI are told.
    pub(super) async fn worktree_wrap_up(self: &Arc<Self>, tid: i64) -> Option<WorktreeView> {
        let live = self.clone();
        crate::rt::spawn_blocking(move || live.wrap_up_worktree(tid))
            .await
            .ok()
            .flatten()
    }

    /// `thread://worktree` `{thread_id, action, branch, path?, added?, removed?, ...}`: the worktree was made, or the
    /// thread committed, merged, finished (removed because it was clean and merged) or discarded. No `path` once it is gone.
    pub(super) fn emit_worktree(&self, tid: i64, action: &str, view: &WorktreeView, extra: Value) {
        let mut v = serde_json::to_value(view).unwrap_or_else(|_| json!({}));
        v["thread_id"] = json!(tid);
        v["action"] = json!(action);
        if let (Value::Object(m), Value::Object(more)) = (&mut v, extra) {
            m.extend(more);
        }
        let _ = self.events.send("thread://worktree", v);
    }

    /// The approval run Ship asks under for thread `tid`: a `t<tid>-<agent>-<n>` id, so the question maps to the thread
    /// (`thread_id_from_run_id`) and its chat draws the card.
    pub(crate) fn ship_run_id(tid: i64) -> String {
        format!("t{tid}-ship-1")
    }

    /// Ship thread `tid` (#1237): ask once through the approval card (a `git push` of its own branch, judged in the
    /// person's saved mode), then commit what is uncommitted with `message` (else the thread's title), push the branch
    /// to `origin` and open a pull request with `gh` when it is on `path` and signed in. A Deny changes nothing.
    pub async fn worktree_ship(
        &self,
        tid: i64,
        message: Option<String>,
        path: std::ffi::OsString,
    ) -> Result<Value, String> {
        let title = {
            let s = self.store.guard();
            let t = s
                .thread(tid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            if matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Running | ThreadStatus::Queued)
            ) {
                return Err(format!(
                    "thread {tid} is still working. await it, then ship its worktree."
                ));
            }
            t.title
        };
        let wt = self.worktree_of(tid)?;
        let run = Self::ship_run_id(tid);
        struct Detach<'a>(&'a ApprovalHub, &'a str);
        impl Drop for Detach<'_> {
            fn drop(&mut self) {
                self.0.detach(self.1);
            }
        }
        let _detach = Detach(&self.hub, &run);
        let mode = self
            .store
            .guard()
            .app_settings_explicit_permission()
            .unwrap_or_else(|| {
                sequence_core::router::load(&self.data.join("agent-settings.json")).permission
            });
        self.hub.set_run_mode(&run, mode);
        apply_guardrails(&self.hub, &self.store.guard(), &run);
        // The card's text is the command: what runs, then what Ship does in words.
        let b = &wt.branch;
        let input = json!({ "command": format!(
            "git push --no-follow-tags -u origin {b} # Ship: commit what is left, push branch {b}, and open a pull request on GitHub if gh is signed in"
        ) });
        if !self.hub.request(&run, "Bash", input).await.allowed() {
            return Err(format!(
                "Not shipped: pushing {} was not allowed.",
                wt.branch
            ));
        }
        // A turn that started while the card waited owns the worktree now.
        let status = self
            .store
            .guard()
            .thread(tid)
            .map_err(|e| e.to_string())?
            .map(|t| t.status);
        if matches!(status.as_deref(), Some("running" | "queued")) {
            return Err(format!("Not shipped: thread {tid} started working while Ship waited. Ship it once it is done."));
        }
        let message = message.filter(|m| !m.trim().is_empty()).unwrap_or(title);
        let off = self.gh_off();
        let written = self.write_ship_text(tid, &wt, &message).await;
        let shipped = crate::rt::spawn_blocking(move || {
            worktree::ship(&wt, &message, &path, &off, written.as_ref())
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(url) = &shipped.pr {
            // The PR the run opened is the session's until it is replaced or cleared: store it, and the fresh state
            // (`open`), so the session row and the PR pane draw before the next read.
            {
                let s = self.store.guard();
                let _ = s.set_session_pr(tid, url);
                let _ = s.set_session_pr_state(tid, Some("open"));
            }
            // Item 11: the routines that wake on a pull request opened run on the next pass.
            crate::routines::event("pr_opened");
            self.pr_wake.notify_one();
            if let Some(view) = self.worktree_view(tid) {
                self.emit_worktree(tid, "ship", &view, json!({ "pr": url }));
            }
        }
        serde_json::to_value(shipped).map_err(|e| e.to_string())
    }

    /// One thread's pull request read back through `gh pr view` (lane 3): the stored URL when the session left one,
    /// else the PR the worktree's branch is for. `{state:"none"}` when there is no thread, no repo, or gh reports no
    /// request; `{state:"unknown", why}` when gh cannot answer — a pane draws what it has, it never dies on gh. A
    /// good read lands in `threads.pr_state` (and back-fills `pr` when gh names a URL we had not stored) so the
    /// session row stays truthful between reads.
    pub async fn thread_pr_status(&self, tid: i64, path: std::ffi::OsString) -> Value {
        self.pr_read(tid, crate::pr_read::Ask::Status, path)
            .await
            .status
    }

    /// One read of thread `tid`'s request and everything it changes; only the thread's reader runs it
    /// (`crate::pr_read`). With `link`, it reads the request a turn's reply named instead of the stored or branch's
    /// one. Writes are checked and set under the store's lock: a link is stored only when no request is (the same
    /// request answers its status, another answers none), and a read of the stored or branch's request writes only
    /// while the stored request is still the one it read, else it reads again, three reads at most, then answers
    /// unknown. A store that cannot say which request is stored writes nothing and answers unknown.
    pub(crate) async fn read_pr(
        &self,
        tid: i64,
        path: std::ffi::OsString,
        mut panel: Option<&mut Value>,
        link: Option<crate::pr_read::Candidate>,
    ) -> Value {
        for _ in 0..3 {
            let read = self.read_pr_once(tid, path.clone(), panel.as_deref_mut(), link.clone());
            if let Some(v) = read.await {
                return v;
            }
        }
        json!({ "state": "unknown", "why": "The pull request changed while Nova read it. Try again." })
    }

    /// One attempt of [`Self::read_pr`]: `None` when the stored request changed under it and it wrote nothing.
    async fn read_pr_once(
        &self,
        tid: i64,
        path: std::ffi::OsString,
        panel: Option<&mut Value>,
        link: Option<crate::pr_read::Candidate>,
    ) -> Option<Value> {
        let (dir, url) = {
            let s = self.store.guard();
            let target = read_target(
                s.thread(tid)
                    .map(|t| t.map(|t| t.project))
                    .map_err(crate::e),
                s.thread_worktree(tid)
                    .map(|w| w.map(|(w, _)| w))
                    .map_err(crate::e),
                s.session_pr(tid).map_err(crate::e),
            );
            match target {
                Ok(Some((dir, url))) => (std::path::PathBuf::from(dir), url),
                Ok(None) => return Some(json!({ "state": "none" })),
                Err(why) => return Some(json!({ "state": "unknown", "why": why })),
            }
        };
        let off = self.gh_off();
        let (at, gh_path) = (dir.clone(), path.clone());
        let (discovering, read_url) = (link.is_some(), url.clone());
        // A panel read feeds the merge book: its ticket is taken before GitHub is asked, so a slower read of the same
        // request (another thread's) lands nothing. A good read lands under the URL GitHub names.
        let merge_read = panel
            .is_some()
            .then(|| (url.clone(), self.pr_merges.guard().ticket()));
        let read = crate::rt::spawn_blocking(move || {
            if let Some((reply, turn)) = link {
                let (target, number) =
                    worktree::linked_pr(&dir, &reply).ok_or("no pull request")?;
                let st = worktree::pr_status(&dir, Some(&target), &path, &off)?;
                let created = st
                    .created_at
                    .parse::<jiff::Timestamp>()
                    .is_ok_and(|at| turn.contains(&at.as_millisecond()));
                if st.number != number
                    || !st.url.eq_ignore_ascii_case(&target)
                    || (!created
                        && (st.cross_repo
                            || worktree::current_branch(&dir).as_deref() != Ok(st.head.as_str())))
                {
                    return Err("no pull request".into());
                }
                return Ok(st);
            }
            worktree::pr_status(&dir, read_url.as_deref(), &path, &off)
        })
        .await;
        Some(match read {
            Ok(Ok(st)) => {
                // A state that changed since the last read is worktree news: emit once, so the pane and the session
                // row draw it. The same read answering the same state emits nothing — no read/emit/read loop.
                let kept = 'store: {
                    let s = self.store.guard();
                    let stored = match may_write(discovering, &url, s.session_pr(tid), &st.url) {
                        Ok(Some(now)) => now.unwrap_or_default(),
                        Ok(None) => break 'store Ok(None),
                        Err(e) => break 'store Err(e),
                    };
                    let was = s.session_pr_state(tid).ok().flatten();
                    let _ = s.set_session_pr_state(tid, Some(&st.state));
                    if !st.url.is_empty() {
                        let _ = s.set_session_pr(tid, &st.url);
                    }
                    let eligible = |pr: &str, state: Option<&str>| {
                        !pr.is_empty() && !matches!(state, Some("merged" | "closed"))
                    };
                    Ok(Some((
                        was.as_deref() != Some(st.state.as_str()),
                        eligible(&stored, was.as_deref()),
                    )))
                };
                // Another request is stored now (`worktree_ship`): a link is not stored over it, and a read of the
                // old one writes nothing and reads again. A store that cannot say writes nothing (fail closed).
                let (changed, was_eligible) = match kept {
                    Ok(Some(kept)) => kept,
                    Ok(None) if discovering => return Some(json!({ "state": "none" })),
                    Ok(None) => return None,
                    Err(e) => return Some(json!({ "state": "unknown", "why": e })),
                };
                // Wake the poll only when this read made the thread newly eligible for it: this read runs
                // inside the poll's own pass, so a notify on every open request would spin the loop.
                let now_eligible =
                    !st.url.is_empty() && !matches!(st.state.as_str(), "merged" | "closed");
                if now_eligible && !was_eligible {
                    self.pr_wake.notify_one();
                }
                if changed {
                    // Every thread's row draws its request's number, a thread with no worktree too.
                    let _ = self.events.send(
                        "thread://pr",
                        json!({ "thread_id": tid, "pr_state": st.state, "pr": st.url }),
                    );
                    if let Some(view) = self.worktree_view(tid) {
                        self.emit_worktree(tid, "ship", &view, json!({ "pr_state": st.state }));
                    }
                }
                let detail = if let Some(panel) = panel.filter(|_| !st.url.is_empty()) {
                    let url = st.url.clone();
                    let read = self
                        .gh_read(&at, &gh_path, move |d, p, o| {
                            worktree::pr_detail(d, &url, p, o)
                        })
                        .await;
                    *panel = match &read {
                        Ok(d) => json!(d),
                        Err(e) => json!({"error": e}),
                    };
                    Some(read)
                } else {
                    None
                };
                if let Some((_, ticket)) = merge_read.as_ref().filter(|_| !st.url.is_empty()) {
                    let seen = detail.as_ref().and_then(|d| d.as_ref().ok()).map(|d| {
                        crate::pr_merge::Seen {
                            head: st.head_sha.clone(),
                            base: st.base.clone(),
                            ready: st.mergeability() == worktree::Mergeability::Ready,
                            merged: st.state == "merged",
                            fork: st.cross_repo,
                            method: d.method,
                            methods: d.methods.clone(),
                            delete_branch: d.delete_branch,
                            queued: d.queued,
                            merge_queue: d.merge_queue,
                        }
                    });
                    self.pr_merge_read(tid, &st.url, *ticket, seen);
                }
                self.pr_watch_step(tid, &st, &at, &gh_path, detail).await;
                // Item 11: checks that went from none failing to some wake the routines on `ci_failed`.
                crate::routines::note_checks(tid, st.checks.1);
                if matches!(st.state.as_str(), "merged" | "closed") {
                    self.pr_settle(tid, &st.state);
                }
                let mut v =
                    serde_json::to_value(&st).unwrap_or_else(|_| json!({ "state": "unknown" }));
                v["mergeability"] = json!(st.mergeability());
                v
            }
            Ok(Err(e)) if e == "no pull request" => {
                // No request for the branch, but one was shipped meanwhile: read that one.
                if !discovering {
                    match self.store.guard().session_pr(tid) {
                        Err(e) => return Some(json!({ "state": "unknown", "why": crate::e(e) })),
                        Ok(now) if now != url => return None,
                        Ok(_) => {}
                    }
                }
                json!({ "state": "none" })
            }
            Ok(Err(e)) => {
                self.pr_watch_unread(tid);
                if let Some((Some(url), ticket)) = &merge_read {
                    self.pr_merge_read(tid, url, *ticket, None);
                }
                json!({ "state": "unknown", "why": e })
            }
            Err(e) => {
                self.pr_watch_unread(tid);
                if let Some((Some(url), ticket)) = &merge_read {
                    self.pr_merge_read(tid, url, *ticket, None);
                }
                json!({ "state": "unknown", "why": e.to_string() })
            }
        })
    }

    /// Land one panel read in the merge book, and tell the panel (`thread://pr_merge`) when what it draws changed.
    fn pr_merge_read(&self, tid: i64, url: &str, ticket: u64, seen: Option<crate::pr_merge::Seen>) {
        let (before, after) = {
            let mut book = self.pr_merges.guard();
            let before = book.view(url, None);
            book.read(url, ticket, seen);
            (before, book.view(url, None))
        };
        // The revision rises on every read; only a change in what the panel draws is news.
        let drawn = |v: &Value| {
            let mut v = v.clone();
            v.as_object_mut().map(|o| o.remove("rev"));
            v
        };
        if drawn(&before) != drawn(&after) {
            self.emit_pr_merge(tid, url, after);
        }
    }

    fn emit_pr_merge(&self, tid: i64, url: &str, merge: Value) {
        let _ = self.events.send(
            "thread://pr_merge",
            json!({ "thread_id": tid, "url": url, "merge": merge }),
        );
    }

    /// Everything thread `tid`'s PR panel draws: `{status, detail, watch, merge}` (docs/CORE-API.md, "The PR panel").
    /// Past a status that names no request nothing more is read, so an unreachable GitHub shows no stale comments.
    pub async fn thread_pr_panel(&self, tid: i64, path: std::ffi::OsString) -> Value {
        let read = self.pr_read(tid, crate::pr_read::Ask::Panel, path).await;
        let status = read.status;
        let merge = match status["state"].as_str() {
            Some("none") => Value::Null,
            Some("unknown") => {
                let stored = self.store.guard().session_pr(tid).ok().flatten();
                stored.map_or(Value::Null, |url| self.pr_merges.guard().view(&url, None))
            }
            _ => self.pr_merges.guard().view(
                status["url"].as_str().unwrap_or_default(),
                status["head_sha"].as_str(),
            ),
        };
        json!({ "status": status, "detail": read.detail, "watch": self.pr_watch_state(tid), "merge": merge })
    }

    /// Merge thread `tid`'s pull request at the head and base the panel showed, deleting its branch on GitHub with
    /// `delete_branch` (docs/CORE-API.md, "The PR panel"). The merge book decides: a head already merging, queued or
    /// unknown answers its state again with nothing sent; a merge the newest good read does not allow is refused.
    /// Otherwise `gh pr merge` runs in the background and this answers `merging` at once; each change after that is a
    /// `thread://pr_merge`. A merge GitHub does not answer within the book's wait reads as `unknown`.
    pub async fn pr_merge(
        self: &Arc<Self>,
        tid: i64,
        url: String,
        ask: crate::pr_merge::Ask,
        path: std::ffi::OsString,
    ) -> crate::R<Value> {
        let (dir, stored) = self.pr_target(tid)?;
        if stored != url {
            return Err("This thread's pull request changed. Refresh it first.".into());
        }
        let (started, view) = {
            let mut book = self.pr_merges.guard();
            let started = book.start(&url, &ask);
            (started, book.view(&url, Some(&ask.head)))
        };
        let started = match started {
            Ok(go) => go,
            Err(crate::pr_merge::NotStarted::Already) => return Ok(view),
            Err(crate::pr_merge::NotStarted::Refused) => {
                self.emit_pr_merge(tid, &url, view.clone());
                return Ok(view);
            }
        };
        self.emit_pr_merge(tid, &url, view.clone());
        let me = self.clone();
        crate::rt::spawn(async move {
            me.pr_merge_run(tid, dir, url, ask.head, started, path)
                .await
        });
        Ok(view)
    }

    /// Run one started merge to its end. Its attempt stays held in the book until gh ends, even past the wait, so no
    /// second merge of the head can start while this one may still land. GitHub's answer is confirmed by a fresh read
    /// through the thread's reader, and only a read of this merge's own request counts: a thread linked to another
    /// request since, or a read that cannot say, leaves the attempt unconfirmed (`unknown`), never merged.
    async fn pr_merge_run(
        &self,
        tid: i64,
        dir: std::path::PathBuf,
        url: String,
        head: String,
        go: crate::pr_merge::Started,
        path: std::ffi::OsString,
    ) {
        let off = self.gh_off();
        let (u, h, p) = (url.clone(), head.clone(), path.clone());
        let mut work = crate::rt::spawn_blocking(move || {
            worktree::pr_merge(&dir, &u, &h, go.method, go.delete_branch, &p, &off)
        });
        let wait = self.pr_merges.guard().wait;
        let done = match tokio::time::timeout(wait, &mut work).await {
            Ok(done) => done,
            Err(_) => {
                let view = {
                    let mut book = self.pr_merges.guard();
                    book.timed_out(&url, &head, go.attempt);
                    book.view(&url, Some(&head))
                };
                self.emit_pr_merge(tid, &url, view);
                work.await
            }
        };
        let answer = match done {
            Ok(Ok(())) => {
                let read = self.thread_pr_panel(tid, path).await;
                let status = &read["status"];
                let ours = status["url"].as_str().is_some_and(|u| same_pr(u, &url));
                Ok(match status["state"].as_str().filter(|_| ours) {
                    Some("merged") => Some(true),
                    Some("open" | "draft") => Some(false),
                    _ => None,
                })
            }
            Ok(Err(why)) => Err(why),
            Err(e) => Err(e.to_string()),
        };
        let view = {
            let mut book = self.pr_merges.guard();
            book.finish(&url, &head, go.attempt, answer);
            book.view(&url, Some(&head))
        };
        self.emit_pr_merge(tid, &url, view);
    }

    /// Only discover the named request, and only for this checkout's GitHub origin.
    pub async fn find_pr_after_turn(
        &self,
        tid: i64,
        reply: &str,
        turn: std::ops::RangeInclusive<i64>,
        path: std::ffi::OsString,
    ) {
        if reply.contains("/pull/") && matches!(self.store.guard().session_pr(tid), Ok(None)) {
            self.pr_read(
                tid,
                crate::pr_read::Ask::Discover((reply.into(), turn)),
                path,
            )
            .await;
        }
    }

    pub(super) fn pr_target(&self, tid: i64) -> crate::R<(std::path::PathBuf, String)> {
        let (dir, url) = {
            let s = self.store.guard();
            let t = s
                .thread(tid)
                .map_err(crate::e)?
                .ok_or_else(|| "no such thread".to_string())?;
            let dir = s
                .thread_worktree(tid)
                .ok()
                .flatten()
                .map(|(w, _)| w)
                .filter(|w| std::path::Path::new(w).is_dir())
                .or(t.project)
                .ok_or_else(|| "this thread has no folder".to_string())?;
            let url = s
                .session_pr(tid)
                .ok()
                .flatten()
                .ok_or_else(|| "this thread has no pull request".to_string())?;
            (std::path::PathBuf::from(dir), url)
        };
        Ok((dir, url))
    }

    /// Mark thread `tid`'s draft pull request ready for review (`gh pr ready`), then read it back: the fresh
    /// `thread_pr_status` answer. An error when the thread has no stored request or gh refuses.
    pub async fn pr_mark_ready(&self, tid: i64, path: std::ffi::OsString) -> crate::R<Value> {
        let (dir, url) = self.pr_target(tid)?;
        let p = path.clone();
        let off = self.gh_off();
        crate::rt::spawn_blocking(move || worktree::pr_ready(&dir, &url, &p, &off))
            .await
            .map_err(crate::e)??;
        Ok(self.thread_pr_status(tid, path).await)
    }

    /// The log of one check of thread `tid`'s pull request, by the check's page: `{log}` (`worktree::pr_check_log`).
    pub async fn pr_check_log(
        &self,
        tid: i64,
        url: String,
        path: std::ffi::OsString,
    ) -> crate::R<Value> {
        let dir = self.thread_folder(tid)?;
        let off = self.gh_off();
        let log =
            crate::rt::spawn_blocking(move || worktree::pr_check_log(&dir, &url, &path, &off))
                .await
                .map_err(crate::e)??;
        Ok(json!({ "log": log }))
    }

    /// The commit message and pull request text a model writes for Ship when Settings, Source control has "Write commit
    /// messages and pull requests with a model" on for this thread's workspace: the same cheap one-shot model that names
    /// chats, asked `writing::prompt` over the change (`worktree::writing_context`). `None` when it is off, no agent is
    /// connected, or the model fails or answers with no subject, and Ship does what it always did.
    pub(super) async fn write_ship_text(
        &self,
        tid: i64,
        wt: &worktree::Worktree,
        title: &str,
    ) -> Option<sequence_core::writing::Written> {
        let instructions = {
            let s = self.store.guard();
            let ws = s.thread_workspace(tid).ok().flatten();
            sequence_core::settings::writing(&s, ws.as_deref())?
        };
        let available: Vec<String> = (self.detect)().into_iter().map(|c| c.kind).collect();
        let (agent, args) = crate::naming::title_run(&available)?;
        let program = self.program_for(agent)?;
        let w = wt.clone();
        let change = crate::rt::spawn_blocking(move || worktree::writing_context(&w))
            .await
            .ok()?
            .ok()?;
        let prompt = sequence_core::writing::prompt(&instructions, title, &change);
        let account = self.account_for(tid, agent);
        let _active = ACTIVE.begin(agent);
        let raw = crate::naming::ask_raw(program, account, args, &prompt, WRITE_WAIT).await?;
        sequence_core::writing::clean(&raw)
    }

    /// The hosts switched off in Settings, Source control (Main's `source_control_hosts` entries set to false): Nova
    /// runs no gh for a repo whose `origin` is on one of them.
    pub(crate) fn gh_off(&self) -> Vec<String> {
        let s = self.store.guard();
        sequence_core::settings::hosts_off(&s)
    }

    /// The tokens at which thread `thread_id`'s CLI compacts by itself in a `window` it reported
    /// ([`crate::compact::at`]): read from the CLI's own settings in its account's home and the thread's folder, the
    /// provider's variables set in Settings, then Nova's own environment, which every session inherits.
    pub fn compact_at(&self, thread_id: i64, provider: &str, window: u64) -> Option<u64> {
        let home = self.account_for(thread_id, provider).config_dir;
        let folder = self.thread_folder(thread_id).ok();
        let vars = crate::provider_env::list(&self.store.guard(), provider);
        crate::compact::at(provider, window, &home, folder.as_deref(), &|key| {
            vars.iter()
                .find(|v| v.name == key)
                .and_then(|v| v.value.clone())
                .or_else(|| std::env::var(key).ok())
        })
    }

    /// The folder thread `tid`'s turns run in: its worktree while that is there, else its project.
    pub(super) fn thread_folder(&self, tid: i64) -> crate::R<std::path::PathBuf> {
        let s = self.store.guard();
        let t = s
            .thread(tid)
            .map_err(crate::e)?
            .ok_or_else(|| "no such thread".to_string())?;
        s.thread_worktree(tid)
            .ok()
            .flatten()
            .map(|(w, _)| w)
            .filter(|w| std::path::Path::new(w).is_dir())
            .or(t.project)
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "this thread has no folder".to_string())
    }

    /// Thread `tid`'s checkpoints, newest first: `[{id, at, label}]` (`sequence_core::checkpoint`). Empty for a
    /// thread with no folder, or one outside git.
    pub async fn thread_checkpoints(&self, tid: i64) -> crate::R<Value> {
        let Ok(dir) = self.thread_folder(tid) else {
            return Ok(json!([]));
        };
        let all = crate::rt::spawn_blocking(move || {
            sequence_core::checkpoint::list(&dir, &tid.to_string())
        })
        .await
        .map_err(crate::e)??;
        Ok(serde_json::to_value(all).unwrap_or_else(|_| json!([])))
    }

    /// Put thread `tid`'s files back as checkpoint `id` held them: `{undo: {id, at, label}, files}`. Refused while
    /// the thread works, since its agent is writing the same files. Ends the thread's session (warm or resumable) and
    /// tells the pane the folder changed.
    pub async fn thread_restore(&self, tid: i64, id: String) -> crate::R<Value> {
        let dir = self.thread_folder(tid)?;
        let status = self
            .store
            .guard()
            .thread(tid)
            .map_err(crate::e)?
            .map(|t| t.status);
        if matches!(status.as_deref(), Some("running" | "queued")) {
            return Err("Stop the turn first: the agent is still writing these files.".into());
        }
        let done = crate::rt::spawn_blocking(move || {
            sequence_core::checkpoint::restore(&dir, &tid.to_string(), &id)
        })
        .await
        .map_err(crate::e)??;
        // The session that wrote what was undone would carry on as if it were still there: it ends (warm or resumable),
        // and the next turn starts fresh from the chat.
        if let Some(w) = self.sessions.remove_thread(tid) {
            self.close_warm(vec![w]).await;
        }
        let _ = self.store.guard().clear_resume(tid);
        let _ = self.events.send(
            "thread://worktree",
            json!({ "thread_id": tid, "action": "restore", "files": done.files }),
        );
        Ok(serde_json::to_value(done).unwrap_or_else(|_| json!({})))
    }

    /// Seed a chat that works on thread `tid`'s pull request (the pane's "Work on this"): a new listed
    /// thread in the request's worktree folder or its project, the request's URL and last read state
    /// carried over (`threads.pr`, `pr_state`), its first message naming the request — number, title,
    /// url and branches as `gh pr view` reads them now, else just the stored URL — so the agent it is
    /// sent to sees the request. `{thread_id, title, pr}`; an error when the thread has no request
    /// `gh` or the store knows of.
    pub async fn work_on_pr(&self, tid: i64, path: std::ffi::OsString) -> crate::R<Value> {
        let st = self.thread_pr_status(tid, path).await;
        let (agent, folder, stored_url, stored_state) = {
            let s = self.store.guard();
            let t = s
                .thread(tid)
                .map_err(crate::e)?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            let folder = s
                .thread_worktree(tid)
                .ok()
                .flatten()
                .map(|(w, _)| w)
                .filter(|w| std::path::Path::new(w).is_dir())
                .or(t.project);
            (
                t.agent,
                folder,
                s.session_pr(tid).ok().flatten(),
                s.session_pr_state(tid).ok().flatten(),
            )
        };
        let read_state = st["state"]
            .as_str()
            .filter(|x| matches!(*x, "open" | "draft" | "merged" | "closed"));
        let url = match st["url"].as_str().filter(|u| !u.is_empty()) {
            Some(u) => u.to_string(),
            None => stored_url.ok_or_else(|| format!("Thread {tid} has no pull request."))?,
        };
        let state = read_state.map(String::from).or(stored_state);
        let (title, seed) = match read_state {
            Some(_) => {
                let n = st["number"].as_u64().unwrap_or(0);
                let pr_title = st["title"].as_str().unwrap_or_default();
                let branches = match (st["head"].as_str(), st["base"].as_str()) {
                    (Some(h), Some(b)) if !h.is_empty() && !b.is_empty() => {
                        format!(" (branch {h} into {b})")
                    }
                    _ => String::new(),
                };
                (
                    format!("Work on PR #{n}"),
                    format!("Work on pull request #{n} \"{pr_title}\": {url}{branches}."),
                )
            }
            None => (
                "Work on a pull request".to_string(),
                format!("Work on pull request: {url}."),
            ),
        };
        let new = {
            let s = self.store.guard();
            let new = s
                .create_thread_as(&title, &agent, None, "chat", folder.as_deref())
                .map_err(crate::e)?;
            let _ = s.set_session_pr(new, &url);
            let _ = s.set_session_pr_state(new, state.as_deref());
            s.add_message(new, "user", "text", &seed)
                .map_err(crate::e)?;
            new
        };
        self.pr_wake.notify_one();
        Ok(json!({ "thread_id": new, "title": title, "pr": url }))
    }

    /// The pull request landed: the session settles — `done`, once, never while a run on it is still
    /// live and never twice on the same read (`thread://done` tells the surfaces, `pr_state` says
    /// which way it landed). It never settles the thread in the sidebar (T3 auto settles on merged PRs; here a merged
    /// PR does not settle its thread yet, and people choose it).
    pub(super) fn pr_settle(&self, tid: i64, state: &str) {
        let settled = {
            let s = self.store.guard();
            let status = s
                .thread(tid)
                .ok()
                .flatten()
                .map(|t| t.status)
                .unwrap_or_default();
            let still = ThreadStatus::parse(&status)
                .is_some_and(|st| st.is_working() || st == ThreadStatus::Done);
            !status.is_empty() && !still && s.set_status(tid, "done").is_ok()
        };
        if settled {
            let _ = self.events.send(
                "thread://done",
                json!({ "thread_id": tid, "pr_state": state }),
            );
        }
    }

    /// One pass of the pull-request poll: every thread whose stored request is still in play is read
    /// again through `gh` — the same read [`Live::thread_pr_status`] makes, so its check rows, the
    /// stored state and the merge settle all ride it. Nova is local-first with no public endpoint a
    /// GitHub webhook could reach, so relayed `gh` polling on the app's clock is the webhook tier;
    /// `gh` handles its own sign-in.
    pub async fn pr_poll_pass(&self, path: std::ffi::OsString) {
        let tids = self.store.guard().pr_threads_open().unwrap_or_default();
        for tid in tids {
            let _ = self.thread_pr_status(tid, path.clone()).await;
        }
    }

    /// The app's pull-request poll, once per process (started by `services::start`): a minute's
    /// cadence is fresh enough for a pane row and cheap enough to leave on — nothing runs while no
    /// stored request is in play.
    pub fn start_pr_poll(self: &Arc<Self>) {
        static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ONCE.get_or_init(|| {
            let live = self.clone();
            let path = std::ffi::OsString::from(seq_clis::app_path());
            let (stop_tx, stop_rx) = watch::channel(false);
            crate::rt::spawn(async move {
                let _keep = stop_tx;
                Self::run_pr_poll_loop(live, path, Arc::new(AtomicU64::new(0)), stop_rx).await;
            });
        });
    }

    /// One pass of the events-plugin feed poll: every `events` corpus source (what a `kind:
    /// "events"` plugin installs) has its declared read tool pulled through
    /// [`ConnectorSource`](sequence_core::corpus::adapters::connector::ConnectorSource) — read-only
    /// and fail closed, exactly the corpus sync's path. Each document the source has not seen is
    /// posted once to the plugin's feed thread, so the Activity feed lists it like any reply; the
    /// corpus row holds the cursor, the dedupe and the last error (`seqd corpus list` shows the
    /// feed's health). A feed is one way and append-only: nothing posts back, and what it once
    /// posted stays. The pass is cheap with no feeds — a missing corpus db means none exist.
    pub async fn events_poll_pass(self: &Arc<Self>) {
        if !sequence_core::corpus::db_path(&self.data).is_file() {
            return;
        }
        let live = self.clone();
        let _ = crate::rt::spawn_blocking(move || live.feed_pass()).await;
    }

    /// The blocking part of [`Live::events_poll_pass`]: the pulls, the dedupe writes, the posts.
    pub(super) fn feed_pass(&self) {
        use sequence_core::corpus::adapters::connector::ConnectorSource;
        use sequence_core::corpus::store::Put;
        use sequence_core::corpus::{self, Adapter, CorpusStore, Document};
        let Ok(mut corpus) = CorpusStore::open(corpus::db_path(&self.data)) else {
            return;
        };
        let feeds: Vec<corpus::store::SourceRow> = corpus
            .sources()
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.kind == "events")
            .collect();
        if feeds.is_empty() {
            return;
        }
        let connectors =
            seq_mcp::plugins::runnable(self.store.guard().connectors().unwrap_or_default());
        let now = seq_accounts::now_ms();
        for src in feeds {
            let pull =
                ConnectorSource::for_config(&src.config, &connectors, &crate::connectors::Vault)
                    .and_then(|a| a.pull(&src.cursor));
            let pull = match pull {
                Ok(p) => p,
                Err(e) => {
                    let _ = corpus.finish_sync(src.id, now, &e);
                    continue;
                }
            };
            let mut error = String::new();
            for doc in &pull.docs {
                let doc = Document {
                    ext_id: doc.ext_id.clone(),
                    title: sequence_core::proof::redact_secrets(&doc.title),
                    author: doc.author.clone(),
                    ts: doc.ts,
                    url: doc.url.clone(),
                    acl: doc.acl.clone(),
                    text: sequence_core::proof::redact_secrets(&doc.text),
                };
                match corpus.put_doc(&src, &doc) {
                    Ok(Put::New) => self.feed_post(&src, &connectors, &doc),
                    Ok(_) => {}
                    Err(e) => {
                        error = e.to_string();
                        break;
                    }
                }
            }
            let _ = corpus.set_cursor(src.id, &pull.cursor);
            let _ = corpus.finish_sync(src.id, now, &error);
        }
    }

    /// One new event into the plugin's feed thread (made on its first event, kept in `app_kv`
    /// `plugin_feed.<plugin id>`): a `text` message under the plugin's name, then `thread://tools`
    /// so an open thread draws the rows without a reload.
    pub(super) fn feed_post(
        &self,
        src: &sequence_core::corpus::store::SourceRow,
        connectors: &[sequence_core::connectors::Connector],
        doc: &sequence_core::corpus::Document,
    ) {
        let key = format!("plugin_feed.{}", src.name);
        let (tid, first, last) = {
            let s = self.store.guard();
            let mut tid = s
                .kv(&key)
                .ok()
                .flatten()
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|id| s.thread(*id).ok().flatten().is_some());
            if tid.is_none() {
                let wanted = crate::json_from_str::<Value>(&src.config).unwrap_or_default()
                    ["connector"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let title = connectors
                    .iter()
                    .find(|c| c.id == wanted)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| src.name.clone());
                if let Ok(new) = s.create_thread_as(&title, &src.name, None, "chat", None) {
                    let _ = s.set_kv(&key, &new.to_string());
                    tid = Some(new);
                }
            }
            let Some(tid) = tid else { return };
            let mut body = String::new();
            if !doc.title.is_empty() && !doc.text.starts_with(&doc.title) {
                body.push_str(&doc.title);
                body.push('\n');
            }
            body.push_str(&doc.text);
            if !doc.url.is_empty() {
                body.push('\n');
                body.push_str(&doc.url);
            }
            let author = format!("plugin:{}", src.name);
            match s.add_message_by(tid, "user", "text", &body, Some(&author)) {
                Ok(id) => (tid, id, id),
                Err(_) => return,
            }
        };
        self.thread_tools_changed(tid, first - 1, last);
    }

    /// Poll open pull-request threads on a bounded timer at the old minute cadence, plus the notify for an
    /// immediate local read: a request stored by another process (a second app instance, seqd) is invisible
    /// to the notify, so the timer never parks.
    pub(crate) async fn run_pr_poll_loop(
        live: Arc<Live>,
        path: std::ffi::OsString,
        passes: Arc<AtomicU64>,
        mut stop: watch::Receiver<bool>,
    ) {
        loop {
            let notified = live.pr_wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            passes.fetch_add(1, Ordering::SeqCst);
            live.pr_poll_pass(path.clone()).await;
            tokio::select! {
                _ = &mut notified => {}
                // wait: production poll cadence; pr_poll_pass itself skips threads with nothing in play
                _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        return;
                    }
                }
            }
        }
    }

    /// The app's events-plugin feed poll, once per process (started by `services::start`): the
    /// same minute's cadence as the pull-request poll — a feed of inbound events, not a webhook.
    pub fn start_events_poll(self: &Arc<Self>) {
        static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ONCE.get_or_init(|| {
            let live = self.clone();
            let (stop_tx, stop_rx) = watch::channel(false);
            crate::rt::spawn(async move {
                let _keep = stop_tx;
                Self::run_events_poll_loop(live, Default::default(), stop_rx).await;
            });
        });
    }

    /// The events feeds' registration signature and whether any exist: `(hash of each events source's
    /// id/name/config, any)`. Cursor, sync stamps and errors are excluded — our own pulls rewrite them,
    /// and they are no reason to pull again. `Err` when the corpus cannot be read. Read on `reader`, one
    /// read-only connection the loop keeps: it never writes the files the loop watches, and a read never
    /// waits (WAL readers take no lock), so it stays on the runtime thread with no busy retry or sleep.
    pub(super) fn feed_registrations(
        &self,
        reader: &mut Option<sequence_core::corpus::CorpusStore>,
    ) -> Result<(u64, bool), ()> {
        use std::hash::{Hash, Hasher};
        let db = sequence_core::corpus::db_path(&self.data);
        if !db.is_file() {
            *reader = None;
            return Ok((0, false));
        }
        if reader.is_none() {
            *reader = Some(sequence_core::corpus::CorpusStore::open_read_only(db).map_err(|_| ())?);
        }
        let sources = match reader.as_ref().map(|c| c.sources()) {
            Some(Ok(sources)) => sources,
            _ => {
                // Opened again on the next check: the file may have been replaced under it.
                *reader = None;
                return Err(());
            }
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut feeds = false;
        for s in sources.iter().filter(|s| s.kind == "events") {
            feeds = true;
            (s.id, &s.name, &s.config).hash(&mut h);
        }
        Ok((h.finish(), feeds))
    }

    /// Poll registered events-plugin feeds on a timer only while at least one exists; park at idle.
    /// corpus.db file events only wake the signature check — the poll's own cursor and document writes
    /// touch the same files, so raw events must not count as a pull.
    pub(crate) async fn run_events_poll_loop(
        live: Arc<Live>,
        counts: Arc<EventsPollCounts>,
        mut stop: watch::Receiver<bool>,
    ) {
        use notify::{RecursiveMode, Watcher as _};
        let wake = live.events_wake.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let relevant = match res {
                Ok(ev) => ev.paths.iter().any(|p| {
                    p.file_name().is_some_and(|n| {
                        n == "corpus.db" || n == "corpus.db-wal" || n == "corpus.db-journal"
                    })
                }),
                Err(_) => true,
            };
            if relevant {
                wake.notify_one();
            }
        })
        .ok()
        .and_then(|mut w| {
            w.watch(&live.data, RecursiveMode::NonRecursive)
                .ok()
                .map(|()| w)
        });
        let watcher_failed = watcher.is_none();
        // The signature at the last pull, and when the next bounded pull is due (`None` parks until a
        // registration change, a notify, or stop). A feed keeps the old minute cadence; a corpus that
        // cannot be read retries with backoff.
        let mut last_sig: Option<u64> = None;
        let mut pull_at: Option<tokio::time::Instant> = None;
        let mut failures = 0u32;
        let mut reader = None;
        loop {
            let notified = live.events_wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let now = tokio::time::Instant::now();
            counts.checks.fetch_add(1, Ordering::SeqCst);
            let reg = live.feed_registrations(&mut reader);
            let sig = reg.as_ref().ok().map(|(s, _)| *s);
            let changed = sig.is_some() && sig != last_sig;
            let due = pull_at.is_some_and(|at| now >= at);
            if changed || due {
                counts.pulls.fetch_add(1, Ordering::SeqCst);
                live.events_poll_pass().await;
                match &reg {
                    Ok((s, feeds)) => {
                        last_sig = Some(*s);
                        failures = 0;
                        pull_at = (*feeds || watcher_failed)
                            .then(|| now + std::time::Duration::from_secs(60));
                    }
                    Err(()) => {
                        failures = failures.saturating_add(1);
                        let shift = failures.min(4);
                        pull_at = Some(
                            now + std::time::Duration::from_secs(5 << shift)
                                .min(std::time::Duration::from_secs(60)),
                        );
                    }
                }
            } else if reg.is_err() && pull_at.is_none() {
                failures = failures.saturating_add(1);
                pull_at = Some(now + std::time::Duration::from_secs(5));
            }
            counts.parked.fetch_add(1, Ordering::SeqCst);
            tokio::select! {
                _ = &mut notified => {}
                _ = async {
                    match pull_at {
                        Some(at) => {
                            // wait: bounded reconciliation — feeds pull once a minute, unreadable corpus backs off
                            tokio::time::sleep(
                                at.saturating_duration_since(tokio::time::Instant::now()),
                            )
                            .await
                        }
                        None => std::future::pending::<()>().await,
                    }
                } => {}
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        return;
                    }
                }
            }
        }
    }

    /// One action on side thread `tid`'s worktree, for the desktop and the lead's `worktree` tool: `diff` (desktop only, the
    /// patch cut at `patch_max`), `commit` (`message`), `merge` (the project's push and merge gates on the result, each
    /// run kept in the gate history; merged, the worktree and its branch are removed) or `discard` (over uncommitted
    /// changes only with `force`, the person's). Refused while the thread is still working, except a diff. Blocking.
    pub fn worktree_action(
        &self,
        tid: i64,
        action: &str,
        message: Option<&str>,
        force: bool,
        patch_max: usize,
    ) -> Result<Value, String> {
        let project = {
            let s = self.store.guard();
            let t = s
                .thread(tid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("There is no thread {tid}"))?;
            if action != "diff"
                && matches!(
                    ThreadStatus::parse(&t.status),
                    Some(ThreadStatus::Running | ThreadStatus::Queued)
                )
            {
                return Err(format!(
                    "thread {tid} is still working. await it, then {action} its worktree."
                ));
            }
            t.project
        };
        let wt = self.worktree_of(tid)?;
        let gone = WorktreeView {
            branch: wt.branch.clone(),
            path: None,
            added: None,
            removed: None,
            stat: String::new(),
            left: None,
        };
        let out = match action {
            "diff" => serde_json::to_value(worktree::diff(&wt, patch_max)?),
            "commit" => {
                let sha = worktree::commit(&wt, message.unwrap_or_default())?;
                if let Some(view) = self.worktree_view(tid) {
                    self.emit_worktree(tid, "commit", &view, json!({ "sha": sha }));
                }
                Ok(json!({ "branch": wt.branch, "sha": sha }))
            }
            "merge" => {
                let key = crate::project_key(project);
                let gates = self.store.guard().gates(&key)?;
                let report = worktree::merge(&wt, None, &gates)?;
                {
                    let s = self.store.guard();
                    for run in &report.runs {
                        let _ = s.gate_record_run(&key, run);
                    }
                }
                let mut v = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                let mut ended = false;
                if report.merged() {
                    let done = worktree::finish(&wt);
                    v["removed"] = json!(done.removed);
                    if let Some(left) = done.left {
                        v["left"] = json!(left);
                    }
                    ended = done.removed;
                }
                if ended {
                    let _ = self.store.guard().end_thread_worktree(tid);
                }
                let shown = if ended {
                    gone.clone()
                } else {
                    self.worktree_view(tid).unwrap_or_else(|| gone.clone())
                };
                self.emit_worktree(tid, "merge", &shown, json!({ "outcome": report.outcome }));
                Ok(v)
            }
            "discard" => {
                worktree::discard(&wt, force)?;
                let _ = self.store.guard().end_thread_worktree(tid);
                self.emit_worktree(tid, "discard", &gone, json!({}));
                Ok(json!({ "branch": wt.branch, "discarded": true }))
            }
            other => {
                return Err(format!(
                    "worktree has no action {other:?}: use diff, commit, merge or discard"
                ))
            }
        }
        .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// Whether a read may write the request GitHub answered, `read`, while the thread stores `now`: a turn's link (`link`)
/// only over no request or the same one, a read of the stored or branch's request only while what it `began` with is
/// still stored. `Some` with the URL it checked when the read may write, so the write never looks the store up again;
/// `None` when the read lost to another request; an error when the store cannot say what is stored: nothing is written
/// (fail closed).
pub(super) fn may_write<E: std::fmt::Display>(
    link: bool,
    began: &Option<String>,
    now: Result<Option<String>, E>,
    read: &str,
) -> Result<Option<Option<String>>, String> {
    let now = now.map_err(crate::e)?;
    let ours = match &now {
        Some(now) if link => same_pr(now, read),
        now => link || now == began,
    };
    Ok(ours.then_some(now))
}

/// Where a read runs and the request stored for it: `Ok(None)` when the thread is gone or has no folder (the answer is
/// none), an error when the store cannot say any of the three, checked before anything else (the answer is unknown:
/// fail closed). A worktree no longer on disk falls back to the project folder.
pub(super) fn read_target(
    project: Result<Option<Option<String>>, String>,
    worktree: Result<Option<String>, String>,
    pr: Result<Option<String>, String>,
) -> Result<Option<(String, Option<String>)>, String> {
    let (project, worktree, pr) = (project?, worktree?, pr?);
    let Some(project) = project else {
        return Ok(None);
    };
    let dir = worktree
        .filter(|w| std::path::Path::new(w).is_dir())
        .or(project);
    Ok(dir.map(|dir| (dir, pr)))
}

/// Whether two request links name the same request: case and a trailing slash aside.
fn same_pr(a: &str, b: &str) -> bool {
    a.trim_end_matches('/')
        .eq_ignore_ascii_case(b.trim_end_matches('/'))
}
