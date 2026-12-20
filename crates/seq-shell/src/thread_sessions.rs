//! J1 (docs/plans/PLAN-sessions-and-journeys.md): the sessions of a thread as rows, and a prompt to one by id.
//! A session is a side thread of the lead's — a delegated task, a `thread_message` turn, a linked-computer task —
//! so `thread_sessions` is the glance row over `sequence_core::sessions`, and `session_prompt` queues behind a
//! working session and resumes an idle one as its next turn through the same `start_turn` a typed reply takes,
//! driven as the person's own seat.
use crate::{Api, R};
use sequence_core::approval::Mode;
use sequence_core::chatapi::ApiError;
use sequence_core::sessions::{PromptResult, SessionRow};
use serde_json::{json, Value};
use std::sync::Arc;

impl Api {
    /// J7 (PLAN-sessions-and-journeys.md 4 "Where it runs"): a new session of `lead`'s — a side thread
    /// whose first turn runs `agent` on `prompt`, judged in the person's `mode`. `device` picks the
    /// computer: absent, empty or "this computer" runs here (today's behaviour); the key of one of this
    /// person's linked computers runs there through the link's chat (`ask_device`), its frames and result
    /// streaming back like any linked-computer task's. Any other target is refused before a thread is
    /// made, in two parts: the live link check and the computer's own Pilot row — an unknown key, an
    /// unlinked computer and a teammate's computer all fail the first.
    /// Returns `{thread_id, task_id, runs_on}`.
    pub fn session_start(
        &self,
        lead: i64,
        agent: &str,
        prompt: &str,
        device: Option<&str>,
        mode: Mode,
    ) -> R<Value> {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            return Err("Say what it should do.".into());
        }
        if self
            .store
            .lock()
            .unwrap()
            .thread(lead)
            .ok()
            .flatten()
            .is_none()
        {
            return Err("That chat is gone.".into());
        }
        let lv = self
            .live
            .get()
            .cloned()
            .ok_or("Sessions need an agent CLI on this computer.")?;
        match device
            .map(str::trim)
            .filter(|d| !d.is_empty() && *d != sequence_core::sessions::RUNS_LOCAL)
        {
            None => {
                let reg = Self::run_models_for(Some(&lv));
                let run = {
                    let s = self.store.lock().map_err(|e| e.to_string())?;
                    sequence_core::groupchat::spawn_run_in(&reg, &s, lead, agent, None)?
                };
                let (tid, task_id) = lv.spawn_side(crate::live::SideSpawn {
                    parent: lead,
                    agent: agent.to_string(),
                    run,
                    prompt: prompt.clone(),
                    title: None,
                    depth: 1,
                    judge: crate::live::Judge::Mode(mode),
                    teammate: None,
                    capped: false,
                })?;
                self.note_session(lead, agent, tid, &task_id, &prompt);
                Ok(json!({
                    "thread_id": tid,
                    "task_id": task_id,
                    "runs_on": sequence_core::sessions::RUNS_LOCAL,
                }))
            }
            Some(key) => {
                // A computer of this person's own circle, checked on the live link, never by a stored
                // row alone: a teammate's computer carries a device row here but is not mine.
                let peers = lv
                    .peers
                    .get()
                    .cloned()
                    .ok_or("Peer chats are not running on this computer.")?;
                if !peers.with(|m| Ok(m.is_linked(key))).unwrap_or(false) {
                    return Err("That computer is not one of your linked devices.".into());
                }
                let mut t = {
                    let s = self.store.lock().unwrap();
                    crate::peers::devices::device_pilot(&s, key)
                        .ok_or("That computer has no Pilot here yet; pair it again.")?
                };
                // The session runs the agent it was asked for on that computer; the Pilot row lends the link.
                t.agent = agent.to_string();
                let mode = crate::live::setup_mode(mode, t.approval);
                let (tid, task_id) =
                    crate::peers::commands::ask_device(&lv, lead, &t, &prompt, mode)?;
                let name = t
                    .device
                    .as_ref()
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| t.name.clone());
                self.note_session(lead, agent, tid, &task_id, &prompt);
                Ok(json!({
                    "thread_id": tid,
                    "task_id": task_id,
                    "runs_on": name,
                }))
            }
        }
    }

    /// The session's line in its lead (`kind = "spawned"`, the row `agent_spawn` writes for a Pilot's session),
    /// written by the person: a session they start shows in the thread it belongs to. `thread://tools` tells an
    /// open thread to draw it. Its task is the person's words, as a Pilot's row carries its task: the side thread's
    /// title is renamed once the thread is made, at no fixed moment, so a line read from it said either name.
    fn note_session(&self, lead: i64, agent: &str, tid: i64, task_id: &str, task: &str) {
        let id = {
            let s = self.store.lock().unwrap();
            let row = json!({"type": "spawned", "pilot": "", "name": agent, "agent": agent, "task": task, "thread": tid, "handle": task_id});
            s.add_message_by(lead, "assistant", "spawned", &row.to_string(), Some("me"))
        };
        if let Ok(id) = id {
            let _ = self.events.send(
                "thread://tools",
                json!({ "thread_id": lead, "after": id - 1, "upto": id }),
            );
        }
    }

    /// The lead thread's sessions as rows: each side thread's title, agent, model, status, worktree
    /// diffstat, pull request, latest line and the computer it runs on (`sequence_core::sessions`).
    pub fn thread_sessions(&self, thread_id: i64) -> R<Vec<SessionRow>> {
        let data = self.live.get().map(|l| l.data.clone());
        let s = self.store.lock().unwrap();
        sequence_core::sessions::rows(&s, data.as_deref(), thread_id).map_err(crate::e)
    }

    /// A prompt to a session by id (`sequence_core::sessions::prompt` does the checks): behind a working
    /// session it queues (`queued`), on an idle one it is the next turn — the turn a typed reply in the
    /// side thread takes, with `who` stamped on the stored prompt. A viewer cannot prompt; a session id
    /// that is not a side thread is `not_found`.
    pub async fn session_prompt(
        &self,
        session_id: i64,
        text: &str,
        who: &str,
    ) -> Result<PromptResult, ApiError> {
        let res = {
            let s = self.store.lock().unwrap();
            sequence_core::sessions::prompt(&s, session_id, text, who)?
        };
        if res.queued {
            return Ok(res);
        }
        let (agent, project, parent) = {
            let s = self.store.lock().unwrap();
            let t = s
                .thread(session_id)
                .map_err(|e| ApiError {
                    code: "store",
                    message: e.to_string(),
                })?
                .ok_or_else(|| ApiError::not_found(format!("There is no session {session_id}.")))?;
            (t.agent, t.project, t.parent_id)
        };
        let events = self.events.clone();
        let emit: crate::Emit = Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                json!({ "thread_id": session_id, "event": event }),
            );
            true
        });
        // The person's own turn in the session's chat: Ask, like a reply typed in its side thread.
        let turn = crate::Turn {
            thread_id: session_id,
            prompt: text.trim().to_string(),
            agent,
            mode: Mode::Ask,
            model: None,
            effort: None,
            project,
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        crate::turn::start_turn_by(self, turn, who, emit, None)
            .await
            .map_err(|message| ApiError {
                code: "failed",
                message,
            })?;
        let _ = self.events.send(
            "thread://resumed",
            json!({ "parent": parent, "thread_id": session_id, "prompt": text.trim(), "queued": false }),
        );
        Ok(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::members::{Loopback, Role};
    use sequence_core::store::{RemoteTaskOutcome, Store};
    use sequence_core::sync::Mutex;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn api() -> Api {
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// A lead thread and one session of it.
    fn lead_and_session(s: &Store) -> (i64, i64) {
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let side = s
            .create_thread_as("Check it", "claude", Some(lead), "chat", None)
            .unwrap();
        (lead, side)
    }

    fn row(api: &Api, lead: i64, side: i64) -> SessionRow {
        api.thread_sessions(lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == side)
            .expect("the session is a row of its lead")
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut c = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut c);
        let o = c
            .arg("-C")
            .arg(dir)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .expect("git must be installed to run these tests");
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// An Api whose live engine has `data` for its worktree reads. No CLI: nothing is spawned.
    fn api_with_data(data: &Path) -> Api {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let dir = data.parent().unwrap().to_path_buf();
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            data.to_path_buf(),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let api = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        assert!(api.live.set(live).is_ok());
        api
    }

    #[test]
    fn rows_come_from_child_runs_and_carry_diffstat() {
        let dir = std::env::temp_dir().join(format!("seq-sessions-rows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Test Person"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(&repo, &["config", k, v]);
        }
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let data = dir.join("data");
        let api = api_with_data(&data);
        let (lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        let wt = sequence_core::worktree::create(&data, &repo, &side.to_string(), None)
            .expect("the session's worktree");
        {
            let s = api.store.lock().unwrap();
            let wt_path = wt.path.to_string_lossy().into_owned();
            let repo = repo.to_string_lossy().into_owned();
            s.set_thread_worktree(side, Some((&wt_path, &repo)))
                .unwrap();
        }
        std::fs::write(wt.path.join("b.txt"), "one\ntwo\nthree\n").unwrap();
        // One line replaced (a real removal), three added in a new file: the row reads 2 files, +4 -1.
        std::fs::write(wt.path.join("a.txt"), "plus\n").unwrap();
        // Not the lead's rows: a top-level thread, another lead's child, a member turn of the same lead.
        {
            let s = api.store.lock().unwrap();
            let other = s.create_thread("Elsewhere", "codex", None).unwrap();
            s.create_thread_as("Not this lead's", "claude", Some(other), "chat", None)
                .unwrap();
            s.create_thread_as("A member turn", "claude", Some(lead), "member", None)
                .unwrap();
        }
        let rows = api.thread_sessions(lead).unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        let r = &rows[0];
        assert_eq!(
            (r.id, r.agent.as_str(), r.title.as_str()),
            (side, "claude", "Check it")
        );
        assert_eq!((r.files, r.plus, r.minus), (2, 4, 1));
        assert_eq!(r.runs_on, "this computer");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn status_follows_the_run_queued_running_waiting_done_failed_stopped() {
        let api = api();
        let (lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        for (stored, word) in [
            ("queued", "queued"),
            ("running", "running"),
            ("waiting", "waiting"),
            ("done", "done"),
            ("failed", "failed"),
        ] {
            api.store.lock().unwrap().set_status(side, stored).unwrap();
            assert_eq!(row(&api, lead, side).status, word, "{stored}");
        }
        // A turn that ended stopped: the thread says done, its persisted exit says stopped.
        let s = api.store.lock().unwrap();
        s.add_message(side, "user", "text", "do it").unwrap();
        s.add_message(
            side,
            "agent",
            "exit",
            &crate::json_to_string(&sequence_core::AgentEvent::Exit {
                code: Some(0),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: Some(sequence_core::ExitTermination::Stopped),
            })
            .unwrap(),
        )
        .unwrap();
        drop(s);
        assert_eq!(row(&api, lead, side).status, "stopped");
    }

    #[test]
    fn a_remote_session_names_the_computer_and_stopped_when_stopped() {
        let api = api();
        let s = api.store.lock().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let key = "b".repeat(64);
        s.put_teammate(
            &serde_json::from_value(json!({
                "id": "studio", "name": "Studio", "agent": "claude",
                "device": {"key": key, "name": "Studio Mac"}
            }))
            .unwrap(),
        )
        .unwrap();
        let (side, task) = s
            .create_remote_task(
                "Check it",
                "claude",
                lead,
                None,
                "the prompt",
                &json!({"id": "studio"}).to_string(),
            )
            .unwrap();
        s.bind_remote_task(&task, &key, "chat-1", "run-1", "msg-1")
            .unwrap();
        drop(s);
        assert_eq!(row(&api, lead, side).runs_on, "Studio Mac");
        api.store
            .lock()
            .unwrap()
            .finish_remote_task(&task, RemoteTaskOutcome::Stopped, "halted")
            .unwrap();
        assert_eq!(row(&api, lead, side).status, "stopped");
    }

    #[test]
    fn done_with_a_pr_carries_the_pr() {
        let api = api();
        let (lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        api.store.lock().unwrap().set_status(side, "done").unwrap();
        api.store
            .lock()
            .unwrap()
            .set_session_pr(side, "https://github.com/naidx0/codeforge/pull/42")
            .unwrap();
        let r = row(&api, lead, side);
        assert_eq!(r.status, "done");
        assert_eq!(
            r.pr.as_deref(),
            Some("https://github.com/naidx0/codeforge/pull/42")
        );
    }

    #[test]
    fn prompt_to_a_working_session_queues_and_records_who() {
        let api = api();
        let (_lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        api.store
            .lock()
            .unwrap()
            .set_status(side, "running")
            .unwrap();
        let res =
            crate::rt::block_on(api.session_prompt(side, " also fix the typo ", "me")).unwrap();
        assert!(res.queued);
        let s = api.store.lock().unwrap();
        let q = s.queue_list(side).unwrap();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].text, "also fix the typo");
        assert_eq!(s.prompt_who(q[0].id).unwrap().as_deref(), Some("me"));
        // The turn's own write carries no author: the send that takes the item stamps `who` then.
        assert!(s
            .messages(side, 0, 10)
            .unwrap()
            .iter()
            .all(|m| !(m.role == "user" && m.kind == "text")));
    }

    #[test]
    fn an_empty_prompt_is_refused() {
        let api = api();
        let (_lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        for text in ["", "   ", " \n "] {
            let e = crate::rt::block_on(api.session_prompt(side, text, "me")).unwrap_err();
            assert_eq!(e.code, "invalid");
        }
    }

    #[test]
    fn a_viewer_cannot_prompt() {
        let api = api();
        let s = api.store.lock().unwrap();
        let project = "/tmp/seq-sessions-viewer";
        s.ensure_owner(project, "me", "Me").unwrap();
        let lb = Loopback::default();
        let inv = s.invite(&lb, project, "me", "sam", Role::Viewer).unwrap();
        s.accept_invite(&lb, &inv.code, "sam", "Sam", &[]).unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let side = s
            .create_thread_as("Check it", "claude", Some(lead), "chat", Some(project))
            .unwrap();
        s.set_status(side, "running").unwrap();
        drop(s);
        let e = crate::rt::block_on(api.session_prompt(side, "do it", "sam")).unwrap_err();
        assert_eq!(e.code, "conflict");
        let s = api.store.lock().unwrap();
        assert!(
            s.queue_list(side).unwrap().is_empty(),
            "a refusal queues nothing"
        );
    }

    #[test]
    fn unknown_session_is_an_error() {
        let api = api();
        let (_lead, side) = {
            let s = api.store.lock().unwrap();
            lead_and_session(&s)
        };
        let e = crate::rt::block_on(api.session_prompt(4242, "x", "me")).unwrap_err();
        assert_eq!(e.code, "not_found");
        // A top-level thread is not a session either.
        let top = {
            let s = api.store.lock().unwrap();
            s.thread(side).unwrap().unwrap().parent_id.unwrap()
        };
        let e = crate::rt::block_on(api.session_prompt(top, "x", "me")).unwrap_err();
        assert_eq!(e.code, "not_found");
    }

    /// The topics and payloads a test's events got.
    #[cfg(any(windows, target_os = "linux"))]
    type Heard = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

    #[cfg(any(windows, target_os = "linux"))]
    struct Events(Heard);

    #[cfg(any(windows, target_os = "linux"))]
    impl crate::Events for Events {
        fn emit(&self, topic: &str, payload: serde_json::Value) {
            self.0.lock().unwrap().push((topic.to_string(), payload));
        }
    }

    /// The app a person's session prompt resumes in: the fake Claude as the only CLI.
    #[cfg(any(windows, target_os = "linux"))]
    fn live_api(dir: &Path) -> (Api, Arc<crate::live::Live>, Heard) {
        let heard: Heard = Arc::default();
        let events: Arc<dyn crate::Events> = Arc::new(Events(heard.clone()));
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let (hub, _asks) = ApprovalHub::new(Mode::Auto);
        let claude = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let found = vec![sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: claude,
        }];
        let live = crate::live::Live::new_in(
            store.clone(),
            hub.clone(),
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            events.clone(),
            dir.join("data"),
            dir.join("home"),
            Box::new(move || found.clone()),
        );
        let api = Api {
            store,
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events,
            live: Default::default(),
        };
        assert!(api.live.set(live.clone()).is_ok());
        (api, live, heard)
    }

    /// An idle session's prompt is its next turn: `thread_message` claims it (the line stored, the run tied to it),
    /// the person's seat runs it on the model it started on, and `who` is stamped on the stored prompt.
    #[cfg(any(windows, target_os = "linux"))]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn prompt_to_an_idle_session_is_its_next_turn() {
        let dir = std::env::temp_dir().join(format!("seq-sessions-idle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (api, _live, heard) = live_api(&dir);
        let (lead, side) = {
            let s = api.store.lock().unwrap();
            let (lead, side) = lead_and_session(&s);
            // A turn needs a project folder (turn::NO_PROJECT): the session works in the test's own.
            s.set_thread_project(side, Some(&dir.to_string_lossy()))
                .unwrap();
            (lead, side)
        };
        let res = api
            .session_prompt(side, "run the tests", "me")
            .await
            .unwrap();
        assert!(!res.queued);
        {
            let s = api.store.lock().unwrap();
            let msgs = s.messages(side, 0, 20).unwrap();
            let prompt = msgs
                .iter()
                .rev()
                .find(|m| m.role == "user" && m.kind == "text")
                .expect("the prompt is stored");
            assert_eq!(prompt.body, "run the tests");
            let authors = s.message_authors(side).unwrap();
            assert_eq!(
                authors
                    .iter()
                    .find(|(id, _)| *id == prompt.id)
                    .map(|(_, a)| a.as_str()),
                Some("me"),
                "who asked is on the stored message"
            );
            let t = s.thread(side).unwrap().unwrap();
            assert_ne!(
                t.status, "idle",
                "the prompt is the session's next turn, not a note"
            );
        }
        assert!(heard.lock().unwrap().iter().any(|(topic, v)| {
            topic == "thread://resumed" && v["thread_id"] == side && v["parent"] == lead
        }));
        let _ = std::fs::remove_dir_all(dir);
    }
}
