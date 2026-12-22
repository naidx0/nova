//! The harness MCP server's answers: what the app does when a run calls one of its tools.
use super::*;

/// The app's harness for `seqd mcp`: approvals, side threads (delegate/await, and the lead's threads, thread_read and
/// thread_message over its earlier ones), shared memory and its writers' worktrees.
pub struct AppHarness(pub Arc<Live>);

impl Live {
    pub(crate) fn card_answered(&self, id: &str) {
        if let Some(waiters) = self.card_waiters.guard().remove(id) {
            for waiter in waiters {
                let _ = waiter.send(());
            }
        }
    }
}

struct CardWait<'a> {
    live: &'a Live,
    id: String,
    rx: oneshot::Receiver<()>,
}

impl Drop for CardWait<'_> {
    fn drop(&mut self) {
        self.rx.close();
        let mut cards = self.live.card_waiters.guard();
        if let Some(waiters) = cards.get_mut(&self.id) {
            waiters.retain(|tx| !tx.is_closed());
            if waiters.is_empty() {
                cards.remove(&self.id);
            }
        }
    }
}

pub(super) fn mapped_run_thread(
    runs: &Mutex<HashMap<String, i64>>,
    run_id: &str,
) -> Result<i64, HarnessError> {
    runs.guard()
        .get(run_id)
        .copied()
        .ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))
}

impl Live {
    /// A run's thread and the lead of its chat: the page it opens belongs beside them.
    pub(super) fn chat_of(&self, run: &str) -> Option<(i64, i64)> {
        let thread = mapped_run_thread(&self.runs, run).ok()?;
        let store = self.store.lock().unwrap_or_else(|p| p.into_inner());
        let lead = sequence_core::inbox::root_of(&store, thread);
        Some((thread, lead.unwrap_or(thread)))
    }
}

/// The longest result of an outside action that is kept for a later turn (`sequence_core::steps`); a longer one is
/// kept as begun, so a repeat asks the person.
pub(super) const STEP_RESULT_MAX: usize = 256 * 1024;

impl AppHarness {
    /// The step a connector call is (`sequence_core::steps`): its thread and key. `None` for a read, which may be
    /// done again freely, and for a run this app does not know.
    pub(super) fn step(
        &self,
        caller: &Caller,
        c: &sequence_core::connectors::Connector,
        tool: &str,
        arguments: &Value,
    ) -> Option<(i64, String)> {
        use sequence_core::connectors as cx;
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id).ok()?;
        let outside = cx::scope_of(c, tool, cx::hint(c, tool)) != cx::Scope::Read;
        let key = [c.id.as_str(), tool, &arguments.to_string()];
        outside.then(|| (thread, sequence_core::steps::key(&key)))
    }

    /// The thread of the lead that is calling: its side threads are the ones in the store with it as their parent, so
    /// they are reachable after a restart too (the lead's run id is new, its thread is not).
    pub(super) fn lead_of(&self, caller: &Caller) -> Result<i64, HarnessError> {
        mapped_run_thread(&self.0.runs, &caller.run_id)
    }

    /// A run that may start or resume another holds a seat: the hub has its permission policy.
    fn require_seated_caller(&self, caller: &Caller) -> Result<(), HarnessError> {
        if self.0.hub.has_policy(&caller.run_id) {
            Ok(())
        } else {
            Err(HarnessError::Failed(NO_POLICY_REFUSED.into()))
        }
    }

    /// DM launches route code elsewhere. A separate plan or Pilot read restriction
    /// still bars proposals, even if a caller goes straight to the socket.
    fn routine_pilot(
        &self,
        s: &Store,
        caller: &Caller,
        thread: i64,
        id: &str,
    ) -> Option<sequence_core::teammates::Teammate> {
        let hub = &self.0.hub;
        let run = &caller.run_id;
        if caller.depth != 0
            || !own_seat(hub, run, false)
            || hub.run_read_only(run)
            || hub.run_pilot_id(run).as_deref() != Some(id)
            || crate::dm::dm_thread(s, id) != Some(thread)
        {
            return None;
        }
        s.teammate(id).ok().flatten().filter(|t| {
            t.device.is_none()
                && t.pilot.permission != Some(sequence_core::pilots::Permission::ReadOnly)
        })
    }

    /// The caller's lead thread, for a run still under the delegation depth cap.
    fn lead_within_depth(&self, caller: &Caller) -> Result<i64, HarnessError> {
        if caller.depth >= seq_mcp::DEFAULT_MAX_DEPTH {
            return Err(HarnessError::DepthCap(seq_mcp::DEFAULT_MAX_DEPTH));
        }
        self.lead_of(caller)
    }

    /// `await` for a task this process did not start: the app closed and started again since (Dec 2: a Pilot told
    /// "unknown task" started the same work over). The thread its id names answers from the store, when it is one of
    /// the caller's side threads: the report its lead got when it ended, or why it ended without one.
    pub(super) fn stored_task(
        &self,
        caller: &Caller,
        task_id: &str,
    ) -> Result<TaskResult, HarnessError> {
        let unknown = || HarnessError::UnknownTask(task_id.into());
        let child = sequence_core::team::task_thread(task_id).ok_or_else(unknown)?;
        let lead = self.lead_of(&self.at(caller))?;
        let s = self.0.store.guard();
        let t = sequence_core::team::owned(&s, lead, child).map_err(|_| unknown())?;
        // As a turn of this process reports it: a stop stopped, a failure failed, anything else still working.
        let status = match sequence_core::sessions::state(&s, child).as_deref() {
            Some("done") => TaskStatus::Done,
            Some("stopped") => TaskStatus::Stopped,
            Some("failed") => TaskStatus::Failed,
            _ => TaskStatus::Running,
        };
        let mut result = TaskResult {
            thread_id: Some(child),
            agent: Some(t.agent),
            model: sequence_core::team::model_of(&s, child),
            machine: sequence_core::sessions::runs_on(&s, child),
            ..TaskResult::new(task_id, status, "")
        };
        if status == TaskStatus::Running {
            return Ok(result);
        }
        match sequence_core::runs::stored_report(&s, lead, child) {
            Some(r) => {
                result.result = r.text;
                result.agent = Some(r.agent);
                result.model = r.model.or(result.model);
                result.artifacts = r
                    .artifacts
                    .into_iter()
                    .map(|a| a.title)
                    .chain(
                        r.pages
                            .iter()
                            .filter_map(|p| p["title"].as_str().map(String::from)),
                    )
                    .collect();
                result.level = r.receipt.as_ref().map(|r| r.level_words());
                result.meta = r.receipt.as_ref().and_then(|r| r.meta());
            }
            // Its turn ended with no report: the app closed under it, or a linked computer's result never came.
            None => {
                let why = sequence_core::runs::last_error(&s, child);
                let said = s
                    .last_answer(child)
                    .ok()
                    .flatten()
                    .map(|w| format!("It last said: {w}"));
                // A thread of this computer goes on where it stopped; a linked computer's cannot be messaged.
                let local = s
                    .remote_task(&format!("remote-{child}"))
                    .ok()
                    .flatten()
                    .is_none();
                let next = (status == TaskStatus::Failed && local).then(|| {
                    format!("Send it thread_message (thread {child}) to go on rather than starting the work again.")
                });
                result.result = [why, said, next]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        Ok(result)
    }

    /// A run someone else's prompt started (a friend's or guest's in a shared channel, a paired computer's: the seat
    /// its turn was given, [`ApprovalHub::is_peer`]) waits for the owner's yes before it writes to the channel's coding
    /// threads; `ask` names the action and the thread (`approval::THREAD_TOOL`). The owner's own run goes on at once.
    pub(super) async fn owner_allows(
        &self,
        caller: &Caller,
        ask: impl FnOnce() -> Result<Value, HarnessError>,
    ) -> Result<(), HarnessError> {
        if !self.0.hub.is_peer(&caller.run_id) {
            return Ok(());
        }
        let tool = sequence_core::approval::THREAD_TOOL;
        match self.0.hub.request_why(&caller.run_id, tool, ask()?).await {
            (d, _) if d.allowed() => Ok(()),
            (_, why) => Err(HarnessError::Failed(
                why.unwrap_or_else(|| "the owner did not allow it".into()),
            )),
        }
    }

    /// The card's words for `action` on `lead`'s side thread `thread_id`, or why it is not the lead's.
    pub(super) fn side_ask(
        &self,
        lead: i64,
        thread_id: i64,
        action: &str,
    ) -> Result<Value, HarnessError> {
        let t = sequence_core::team::owned(&self.0.store.guard(), lead, thread_id)
            .map_err(HarnessError::NoTeam)?;
        Ok(json!({ "action": action, "thread_id": thread_id, "title": t.title }))
    }

    /// The card's words for `action` on a thread the lead may rename, settle or archive (`team::editable`): its own, a
    /// side thread, or one the person @-mentioned in this chat; or why it may not.
    pub(super) fn edit_ask(
        &self,
        lead: i64,
        thread_id: Option<i64>,
        action: &str,
    ) -> Result<Value, HarnessError> {
        let t = sequence_core::team::editable(&self.0.store.guard(), lead, thread_id)
            .map_err(HarnessError::NoTeam)?;
        Ok(json!({ "action": action, "thread_id": t.id, "title": t.title }))
    }

    /// Where work sent to thread `to` lands, for its card: its worktree, else its project. A friend's run sends work only
    /// to a thread whose project is its own folder or inside it (a worktree is the app's own copy of its project).
    pub(super) fn friend_reaches(
        &self,
        caller: &Caller,
        to: i64,
    ) -> Result<Option<String>, HarnessError> {
        let (tree, project) = {
            let s = self.0.store.guard();
            let project = (s.thread(to).ok().flatten())
                .and_then(|t| t.project)
                .filter(|p| !p.trim().is_empty());
            let tree = s.thread_worktree(to).ok().flatten().map(|(dir, _)| dir);
            (tree.filter(|d| !d.is_empty()), project)
        };
        if self.0.hub.is_friend(&caller.run_id)
            && !friend_may_work_in(
                self.0.hub.run_root(&caller.run_id).as_deref(),
                project.as_deref().map(Path::new),
            )
        {
            return Err(HarnessError::Failed(FRIEND_FOLDER_REFUSED.into()));
        }
        Ok(tree.or(project))
    }

    /// The caller's run works in `thread_id`: its own thread, or the channel its member thread sits in (Nova MCP: a
    /// group member's run acts in its channel).
    pub(super) fn works_in(&self, caller: &Caller, thread_id: i64) -> Result<(), HarnessError> {
        let own = self.lead_of(caller)?;
        let parent = self
            .0
            .store
            .guard()
            .thread(own)
            .ok()
            .flatten()
            .and_then(|t| t.parent_id);
        if own == thread_id || parent == Some(thread_id) {
            Ok(())
        } else {
            Err(HarnessError::Failed(format!(
                "this run does not work in thread {thread_id}"
            )))
        }
    }

    /// The caller as the turn it is serving: a warm chat session's `seqd mcp` reports the identity it was started with
    /// ([`Live::current_run`]); every tool acts for the turn running on that session now.
    /// The store thread of the calling run, when it is an agent's turn in a shared chat (`Machine::chat_agent_of`).
    /// Only a peer seat is one, so no other run waits for the peer machine here.
    pub(super) fn team_thread(
        &self,
        caller: &Caller,
    ) -> Result<(&crate::peers::commands::Peers, i64), HarnessError> {
        let no = || HarnessError::Failed(seq_mcp::TEAM_REFUSED.into());
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let peers = self
            .0
            .peers
            .get()
            .filter(|_| self.0.hub.is_peer(&caller.run_id))
            .ok_or_else(no)?;
        let known = peers.with_quiet(|m| Ok(m.chat_agent_of(thread)?.is_some()));
        known
            .is_ok_and(|k| k)
            .then_some((peers, thread))
            .ok_or_else(no)
    }

    pub(super) fn at(&self, caller: &Caller) -> Caller {
        Caller {
            run_id: self.0.current_run(&caller.run_id),
            depth: caller.depth,
        }
    }

    /// `memory_read` restricted to one scope when `scope` is set: the filter is in the store's query, so the answer
    /// is bm25-ranked within the scope and the limit applies after filtering (fetching the unscoped top-N and
    /// filtering lost a scope's matches ranked past that cutoff).
    pub(super) async fn memory_read_in(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        let caller = &self.at(caller);
        memory_gate(&self.0.hub, &self.0.store, &self.0.runs, &caller.run_id)?;
        let thread = self.0.runs.guard().get(&caller.run_id).copied();
        // The reader sees what its seat's turns are given (`mem_recall`): its person layer, its own
        // project's and chat's layers, its grants — never another project's or chat's.
        let layers = sequence_core::memlayers::scope_layers(scope);
        if layers.is_empty() {
            return Ok(vec![]);
        }
        let repeat = crate::mem_repeats::key(&caller.run_id, scope, query, limit);
        let kept = lock_reads().get(&repeat, std::time::Instant::now());
        let v = if let Some(kept) = kept {
            Ok(kept)
        } else {
            let s = self.0.store.guard();
            let (who, place) = s.mem_brain_seat(thread.unwrap_or(-1));
            let pilot = s.mem_pilot_of_thread(thread.unwrap_or(-1));
            s.mem_search_as(
                &sequence_core::memlayers::Asker::of(&who, pilot.as_deref()),
                thread,
                &who,
                &place,
                query,
                |e| layers.contains(&e.layer),
                limit as usize,
            )
            .map(|r| {
                r.into_iter()
                    .map(|(e, unverified)| {
                        let scope = match e.layer {
                            sequence_core::memlayers::Layer::Person => "personal",
                            sequence_core::memlayers::Layer::Workspace => "workspace",
                            sequence_core::memlayers::Layer::Bot => "bot",
                            _ => "agent",
                        }
                        .to_string();
                        let project = (e.layer == sequence_core::memlayers::Layer::Project)
                            .then(|| e.key.clone())
                            .and_then(|k| {
                                sequence_core::matememory::scope_folder(&k).map(str::to_string)
                            });
                        MemoryEntry {
                            scope,
                            key: if e.topic.is_empty() { e.key } else { e.topic },
                            body: marked_body(e.text, unverified),
                            project,
                            aliases: None,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .map_err(HarnessError::Failed)
        };
        if let Ok(found) = &v {
            lock_reads().put(repeat, std::time::Instant::now(), found.clone());
        }
        let hub = &self.0.hub;
        let detail = match scope {
            Some(sc) => format!("search {query:?} (scope {sc}: this chat, its project, global)"),
            None => format!("search {query:?} (this chat, its project, global)"),
        };
        audit_read(
            hub,
            &caller.run_id,
            "Read memory",
            detail,
            v.is_ok(),
            !hub.has_policy(&caller.run_id)
                || hub.is_unattended(&caller.run_id)
                || hub.is_peer(&caller.run_id),
        )
        .await;
        v
    }
}

/// Memory searches answered in this process, for a run's repeat of one (`mem_repeats`).
pub(super) static READS: std::sync::LazyLock<Mutex<crate::mem_repeats::Repeats<Vec<MemoryEntry>>>> =
    std::sync::LazyLock::new(Default::default);

pub(super) fn lock_reads(
) -> std::sync::MutexGuard<'static, crate::mem_repeats::Repeats<Vec<MemoryEntry>>> {
    READS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Which of `browser` and `computer` a run lists, and whether it may ask for the rest (`request_tools`): a tool is listed
/// once Settings switched it on (`switches`) or the person allowed it for this run (`run`), and only where this computer
/// has it (`has_browser`, `has_screen`). A run may ask while something it has is still off. Returns
/// `(browser, computer, may ask)`.
pub(super) fn tool_caps(
    switches: seq_mcp::ToolSwitches,
    run: (bool, bool),
    has_browser: bool,
    has_screen: bool,
) -> (bool, bool, bool) {
    let browser = (switches.browser || run.0) && has_browser;
    let computer = (switches.computer || run.1) && has_screen;
    (
        browser,
        computer,
        (has_browser && !browser) || (has_screen && !computer),
    )
}

/// What a Pilot's top-level run reaches on this computer, decided as [`AppHarness::caps`] lists its tools: a read only
/// run (its Pilot's, a plan turn's) or one outside a coding thread reads, and a thread it delegates writes unless the
/// run itself is read only (`delegate`); any other run works with the browser and screen [`tool_caps`] gives it and
/// may turn on, through `request_tools`, one this computer has that is off.
pub(crate) fn host_reach(
    read_only: bool,
    codes_elsewhere: bool,
    switches: seq_mcp::ToolSwitches,
    run: (bool, bool),
    has: (bool, bool),
    setup_tools: Option<&[String]>,
) -> sequence_core::pilot_prompt::HostReach {
    use sequence_core::pilot_prompt::{DelegateReach, HostReach};
    if read_only || codes_elsewhere {
        return HostReach::Reads {
            delegate: Some(match read_only {
                true => DelegateReach::Reads,
                false => DelegateReach::Writes,
            }),
        };
    }
    let shell = setup_tools.is_none_or(|tools| {
        tools.iter().any(|t| {
            matches!(
                t.to_ascii_lowercase().as_str(),
                "bash" | "powershell" | "shell" | "exec"
            )
        })
    });
    let (browser, screen, _) = tool_caps(switches, run, has.0, has.1);
    HostReach::Works {
        shell,
        browser,
        screen,
        ask_browser: has.0 && !browser,
        ask_screen: has.1 && !screen,
    }
}

/// [`host_reach`] of run `run_id` in thread `thread_id`, with this computer's name and system: its Pilot's prompt
/// (section 4) says what it can use here. Takes the store's lock: call it without holding it.
pub(crate) fn host_of(
    live: &super::Live,
    run_id: &str,
    thread_id: i64,
) -> sequence_core::pilot_prompt::PromptHost {
    let switches = {
        let s = live.store.guard();
        let ws = s.thread_workspace(thread_id).ok().flatten();
        listed_switches(&s, &live.data, ws.as_deref())
    };
    let hub = &live.hub;
    sequence_core::pilot_prompt::PromptHost {
        machine: crate::peers::devices::default_device_name(),
        os: std::env::consts::OS.to_string(),
        reach: host_reach(
            hub.run_read_only(run_id),
            hub.run_codes_elsewhere(run_id),
            switches,
            (
                hub.run_tool_on(run_id, "browser"),
                hub.run_tool_on(run_id, "computer"),
            ),
            (live.browser.available(), live.computer.get().is_some()),
            hub.run_setup_tools(run_id).as_deref(),
        ),
    }
}

/// The `app_kv` key of thread `tid`'s New worktree base branch (`Api::thread_set_worktree_base`).
pub(crate) fn worktree_base_key(tid: i64) -> String {
    format!("worktree_base.{tid}")
}

/// What a run in workspace `ws` is listed, before what this computer has: the browser by its one switch
/// ([`crate::browser::enabled`], on by default), computer use by `tools.json`, and a `tools_enabled` setting for either
/// over both.
pub(crate) fn listed_switches(
    store: &sequence_core::Store,
    data: &Path,
    ws: Option<&str>,
) -> seq_mcp::ToolSwitches {
    let mut s = seq_mcp::ToolSwitches::load(&data.join(seq_mcp::TOOL_SWITCHES_FILE));
    s.browser = crate::browser::enabled(store, data, ws);
    if let Some(c) = store
        .app_settings_tools_enabled(ws)
        .get("computer")
        .and_then(Value::as_bool)
    {
        s.computer = c;
    }
    s
}

/// `request_tools` for `run_id`: refused at once when this computer lacks the tool (`here`). Otherwise the person is asked
/// ([`ApprovalHub::request_tools`]) and a yes turns it on for that run only; nothing is remembered. The browser is listed
/// on every run, so only one the person switched off is ever asked for.
pub(super) async fn request_tool_in(
    hub: &ApprovalHub,
    run_id: &str,
    tool: &str,
    here: bool,
) -> Result<(), HarnessError> {
    if !here {
        return Err(HarnessError::Failed(format!(
            "{tool} is not available on this computer"
        )));
    }
    let d = hub.request_tools(run_id, tool).await;
    if !d.allowed() {
        return Err(HarnessError::Failed(format!(
            "The person did not allow {tool}"
        )));
    }
    Ok(())
}

#[async_trait]
impl Harness for AppHarness {
    /// The person's linked computers a `delegate {machine}` of this run may name, with whether each is online and on
    /// (Settings, Devices), for its instructions. A run that may not send work to another computer, or one at the depth
    /// cap, hears of none.
    async fn machines(&self, caller: &Caller) -> Vec<seq_mcp::LinkedMachine> {
        let caller = &self.at(caller);
        if self.require_seated_caller(caller).is_err()
            || self.lead_within_depth(caller).is_err()
            || machine_refused(&self.0, &caller.run_id).is_some()
        {
            return vec![];
        }
        let rows = machine_rows(&self.0);
        let s = self.0.store.guard();
        rows.into_iter()
            .filter(|r| !r.this)
            .map(|r| seq_mcp::LinkedMachine {
                on: !sequence_core::settings::device_off(&s, &r.key),
                online: r.online,
                name: r.name,
                key: r.key,
            })
            .collect()
    }

    /// What a run here can use, so its `seqd mcp` lists only those tools (polish 1.3). The browser by its one switch
    /// (on by default) and the person's screen once switched on ([`listed_switches`], read here at every listing so a
    /// change needs no restart), and then only where the app has them (a browser installed; computer use set up here).
    /// A teammate's own memory on a teammate's run (a direct turn is bound by its run id, a teammate's side thread by its
    /// marker), and `worktree` for a lead in a git project (polish 3.1).
    async fn caps(&self, caller: &Caller) -> seq_mcp::Caps {
        let caller = &self.at(caller);
        // The browser's one switch and computer use's, the run's workspace over Main, so a change through Settings, the
        // chat's setting card or `settings_change` reaches the next tools/list at once.
        let switches = match self.0.store.lock() {
            Ok(s) => {
                let ws = mapped_run_thread(&self.0.runs, &caller.run_id)
                    .ok()
                    .and_then(|t| s.thread_workspace(t).ok().flatten());
                listed_switches(&s, &self.0.data, ws.as_deref())
            }
            Err(_) => seq_mcp::ToolSwitches::default(),
        };
        let teammate = mapped_run_thread(&self.0.runs, &caller.run_id)
            .ok()
            .is_some_and(|t| {
                let s = self.0.store.guard();
                crate::teammates::mate_of_run(&s, &caller.run_id, t).is_some()
            })
            && !self.0.hub.is_peer(&caller.run_id);
        // A lead (it can delegate) whose working folder is a git repository merges its writers' worktrees.
        let worktree = caller.depth < seq_mcp::DEFAULT_MAX_DEPTH && {
            let live = self.0.clone();
            let lead = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
            crate::rt::spawn_blocking(move || {
                lead.and_then(|t| live.lead_folder(t))
                    .is_some_and(|dir| sequence_core::worktree::is_repo(&dir))
            })
            .await
            .unwrap_or(false)
        };
        // A read only run (a read only Pilot's, a plan turn's or a run outside a coding thread's) is told so, and
        // keeps no browser, screen or tool asks: a click or keystroke asks nothing and is a real mutation.
        let read_only = self.0.hub.run_read_only(&caller.run_id)
            || self.0.hub.run_codes_elsewhere(&caller.run_id);
        // A tool the person has not switched on can still be asked for, and a yes turns it on
        // for this run (`request_tools`), so the list stays lean until an agent needs one.
        let (browser, computer, ask_tools) = if read_only {
            (false, false, false)
        } else {
            tool_caps(
                switches,
                (
                    self.0.hub.run_tool_on(&caller.run_id, "browser"),
                    self.0.hub.run_tool_on(&caller.run_id, "computer"),
                ),
                self.0.browser.available(),
                self.0.computer.get().is_some(),
            )
        };
        let (dm, routine) = mapped_run_thread(&self.0.runs, &caller.run_id)
            .ok()
            .and_then(|thread| {
                let s = self.0.store.guard();
                let id = crate::dm::teammate_of(&s, thread)?;
                let pilot = self.routine_pilot(&s, caller, thread, &id);
                Some((true, pilot.is_some_and(|t| t.routine.is_none())))
            })
            .unwrap_or_default();
        // The person's own chats, read-only, for the person's own seat and a bot's run (scoped); never a routine's, a brief's,
        // a peer's or a teammate's direct message's (`chat_access`).
        let chats = mapped_run_thread(&self.0.runs, &caller.run_id).is_ok()
            && reads_chats(&self.0.hub, &caller.run_id, dm);
        // Ticket 85: the person's imported history, for the person's own seat only, once it has been imported here.
        // The team corpus is gated the same way: the seat reads it as the person would (every tag).
        let own = own_seat(&self.0.hub, &caller.run_id, dm);
        let brain = chats && own && sequence_core::brain::db_path(&self.0.data).is_file();
        let corpus = chats && own && sequence_core::corpus::db_path(&self.0.data).is_file();
        // An agent's turn in a chat it shares with other people.
        let team = self.team_thread(caller).is_ok();
        seq_mcp::Caps {
            ask_tools,
            browser,
            computer,
            teammate,
            worktree,
            dm,
            routine,
            chats,
            team,
            brain,
            corpus,
            research: own && chats && !read_only && caller.depth == 0,
            // The person's own build preview, where the desktop app shows one: never a friend's run, a teammate's
            // direct message or a read only run. Whether the person shares it is judged at each look.
            preview: !read_only
                && !dm
                && !self.0.hub.is_peer(&caller.run_id)
                && self.0.preview.get().is_some(),
            // The project's actions run on this computer where the person sees them, under the same rule.
            actions: !read_only
                && !dm
                && !self.0.hub.is_peer(&caller.run_id)
                && self.0.actions.get().is_some(),
            read_only,
        }
    }

    async fn wait_card(
        &self,
        caller: &Caller,
        thread_id: i64,
        ask: i64,
    ) -> Result<bool, HarnessError> {
        self.works_in(&self.at(caller), thread_id)?;
        let id = format!("card:{thread_id}:{ask}");
        let (tx, rx) = oneshot::channel();
        // Register before looking for a pick committed while the IPC request was in flight.
        self.0
            .card_waiters
            .guard()
            .entry(id.clone())
            .or_default()
            .push(tx);
        let mut wait = CardWait {
            live: &self.0,
            id,
            rx,
        };
        if self
            .0
            .store
            .guard()
            .card_answer_of(thread_id, ask)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .is_some()
        {
            return Ok(true);
        }
        tokio::time::timeout(
            std::time::Duration::from_secs(seq_mcp::thread::WAIT_MAX_S),
            &mut wait.rx,
        )
        .await
        .map_err(|_| HarnessError::Failed("Card wait expired".into()))?
        .map_err(|_| HarnessError::Failed("Card wait closed".into()))?;
        Ok(true)
    }

    /// `seqd mcp thread` wrote rows into a thread the caller works in: the open thread draws them now.
    async fn thread_changed(
        &self,
        caller: &Caller,
        thread_id: i64,
        after: i64,
        upto: i64,
    ) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        self.works_in(caller, thread_id)?;
        self.0.thread_tools_changed(thread_id, after, upto);
        Ok(())
    }

    /// An agent's `settings_change` wrote the person's settings from its own process: the Settings pages reread, and
    /// computer use's switch in `tools_enabled` syncs into `tools.json` (the browser's switch is that setting itself).
    async fn settings_changed(
        &self,
        caller: &Caller,
        workspace: Option<&str>,
    ) -> Result<(), HarnessError> {
        self.lead_of(&self.at(caller))?;
        if workspace.is_none() {
            let computer = self.0.store.lock().ok().and_then(|s| {
                s.app_settings_tools_enabled(None)
                    .get("computer")
                    .and_then(Value::as_bool)
            });
            if computer.is_some() {
                let _ = self.0.set_tool_switches(None, computer);
            }
        }
        self.0.settings_changed_elsewhere(workspace);
        Ok(())
    }

    async fn agent_spawn(
        &self,
        caller: &Caller,
        thread_id: i64,
        task: &str,
        pilot: Option<&str>,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        self.works_in(caller, thread_id)?;
        self.require_seated_caller(caller)?;
        self.0
            .spawn_member(
                thread_id,
                task,
                pilot,
                Judge::Inherit(caller.run_id.clone()),
                caller.depth + 1,
            )
            .map_err(HarnessError::Failed)
    }

    async fn request_tool(&self, caller: &Caller, tool: &str) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        let here = match tool {
            "browser" => self.0.browser.available(),
            "computer" => self.0.computer.get().is_some(),
            _ => false,
        };
        request_tool_in(&self.0.hub, &caller.run_id, tool, here).await
    }

    fn run_secret(&self, run_id: &str) -> Option<String> {
        let active = self.0.fences.guard().get(run_id).cloned()?;
        if !active.state.guard().0 {
            return None;
        }
        self.0.secrets.guard().get(run_id).cloned()
    }

    fn begin_run_call(&self, run_id: &str, token: &str) -> Result<RunCall, HarnessError> {
        self.0.run_call(run_id, token)
    }
    async fn approve(&self, caller: &Caller, tool: &str, input: &Value) -> Decision {
        self.approve_why(caller, tool, input).await.0
    }
    /// [`approve`](Self::approve), also saying what the agent is told a denied call was (W3).
    async fn approve_why(
        &self,
        caller: &Caller,
        tool: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        let caller = &self.at(caller);
        // The harness's own computer tool asks inside the call, about the window it found (`computer`): asking here too
        // would put the question twice, about the app the agent claimed. Any other server's `computer` asks here.
        if asks_inside(tool) {
            return (Decision::Allow, None);
        }
        // #1051 slices 5 and 5b: a connector call (the stdio wrapper over the socket, the HTTP bridge here) is judged by
        // its stored row's scope for the tool and "Never ask for sends", never by what the asker sent.
        let mut step = None;
        let mut pilot_asks = false;
        let input = match tool == sequence_core::connectors::APPROVAL_TOOL {
            true => {
                use sequence_core::connectors as cx;
                let id = input["connector"].as_str().unwrap_or_default();
                let t = input["tool"].as_str().unwrap_or_default();
                let row = self.0.store.guard().connector(id).ok().flatten();
                // A Gmail import's own run is judged by the three read tools it calls, not the stored grant.
                let row = row.map(|c| crate::gmail_import::as_import_run(&caller.run_id, c));
                // The stdio wrapper checks the grant it was launched with, so a scope turned off
                // mid-run is refused here from the stored row's grant, with the card the wrapper would post. No row
                // (deleted mid-run, or unreadable) is no grant: refused.
                match row {
                    Some(c) if cx::allowed(&c, t, cx::hint(&c, t)) => {
                        let mut v = cx::stamp_scope(input, Some(&c));
                        // Item 9: a Pilot's call its profile says asks every time (a send, a merge it asks before,
                        // a tool its connector need names) goes to the owner. A Pilot that cannot be read asks.
                        if let Some(pid) = self.0.hub.run_pilot_id(&caller.run_id) {
                            let pilot = self.0.store.guard().teammate(&pid).ok().flatten();
                            pilot_asks =
                                pilot.is_none_or(|p| cx::pilot_tool_requires_approval(&c, t, &p));
                        }
                        // Slice 7: a call a cut turn began, with no end stored, is held for the person.
                        step = self.step(caller, &c, t, &input["arguments"]);
                        if let Some((thread, key)) = &step {
                            let s = self.0.store.guard();
                            if !matches!(s.step_left(*thread, key, &caller.run_id), Ok(None)) {
                                v["repeat"] = Value::Bool(true);
                            }
                        }
                        v
                    }
                    Some(c) => {
                        crate::connectors::post_denied(&self.0.hub, &caller.run_id, &c, t).await;
                        let told =
                            sequence_core::refusal::Refusal::connector_tool(&c.name, t).message();
                        return (Decision::Deny, Some(told));
                    }
                    None => {
                        let told = sequence_core::refusal::Refusal::connector_tool(id, t).message();
                        return (Decision::Deny, Some(told));
                    }
                }
            }
            false => input.clone(),
        };
        let (d, why) = if pilot_asks {
            self.0.hub.pilot_ask(&caller.run_id, tool, input).await
        } else {
            (self.0.hub)
                .harness_request_why(&caller.run_id, tool, input)
                .await
        };
        if let (true, Some((thread, key))) = (d.allowed(), step) {
            let s = self.0.store.guard();
            if s.step_begin(thread, &key, &caller.run_id).is_err() {
                let told = "This step could not be written down before it ran, so it did not run. Try it again.";
                return (Decision::Deny, Some(told.into()));
            }
        }
        (d, why)
    }

    async fn connector_approve(
        &self,
        caller: &Caller,
        _connector: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        self.approve_why(caller, sequence_core::connectors::APPROVAL_TOOL, input)
            .await
    }

    fn connector_current(&self, connector: &str, rev: &str) -> bool {
        let row = self.0.store.guard().connector_launch_rev(connector);
        !rev.is_empty() && row.ok().flatten().as_deref() == Some(rev)
    }

    async fn connector_run_authorize(
        &self,
        caller: &Caller,
        connector: &str,
        args: &[String],
    ) -> Result<bool, HarnessError> {
        let registered = self
            .0
            .connector_runs
            .guard()
            .get(&caller.run_id)
            .cloned()
            .unwrap_or_default();
        let registered = registered.iter().any(|argv| {
            argv == args
                && argv
                    .iter()
                    .position(|a| a == "--id")
                    .and_then(|i| argv.get(i + 1))
                    .is_some_and(|id| id == connector)
        });
        // The run was launched from one save of the row: once it is removed and added again, or its command line
        // changes, that save is gone and its wrapper starts nothing.
        let rev = sequence_core::connectors::wrapper_opt(args, "--rev").unwrap_or_default();
        let current = self
            .0
            .store
            .guard()
            .connector(connector)
            .ok()
            .flatten()
            .is_some_and(|c| !rev.is_empty() && c.launch_rev == rev);
        Ok(registered && current)
    }

    async fn connector_http(
        &self,
        caller: &Caller,
        connector: &str,
        session: &str,
        message: Value,
    ) -> Result<Vec<Value>, HarnessError> {
        let caller = &self.at(caller);
        let c = self
            .0
            .store
            .guard()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        // A wrapper without a run (or a run this app does not know) gets every tool call refused, as for stdio.
        let known = !caller.run_id.is_empty();
        let (store, c2) = (self.0.store.clone(), c.clone());
        let headers = || crate::connectors::bridge_headers(&self.0.store, &c);
        let renew = |ch| crate::connectors::renew(store, c2, ch);
        let approve = |input| async move {
            known
                && self
                    .approve(caller, sequence_core::connectors::APPROVAL_TOOL, &input)
                    .await
                    .allowed()
        };
        // #1051 slice 2b: a call out of the grant is one Denied card on the run.
        let (hub, row) = (&self.0.hub, &c);
        let deny = |tool: String| async move {
            if known {
                crate::connectors::post_denied(hub, &caller.run_id, row, &tool).await;
            }
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        // Slice 7: a call an earlier, cut turn finished is answered from its stored result, never sent again.
        let step = match sequence_core::connectors::client_msg(&message) {
            sequence_core::connectors::ClientMsg::Call {
                tool, arguments, ..
            } if sequence_core::connectors::refusal(&c, &id, &tool).is_none() => {
                self.step(caller, &c, &tool, &arguments)
            }
            _ => None,
        };
        if let Some((thread, key)) = &step {
            let (s, run) = (self.0.store.guard(), &caller.run_id);
            let left = s.step_left(*thread, key, run).ok().flatten().flatten();
            let kept = left.as_deref().map(crate::json_from_str::<Vec<Value>>);
            if let (Some(left), Some(Ok(mut kept))) = (left.as_deref(), kept) {
                let _ = s.step_begin(*thread, key, run);
                let _ = s.step_done(*thread, key, run, left);
                let ids = kept.iter_mut().filter_map(|m| m.get_mut("id"));
                ids.for_each(|i| *i = id.clone());
                return Ok(kept);
            }
        }
        let stored = |got: &Vec<Value>| {
            let (Some((thread, key)), Ok(got)) = (&step, crate::json_to_string(got)) else {
                return;
            };
            if got.len() <= STEP_RESULT_MAX {
                let s = self.0.store.guard();
                let _ = s.step_done(*thread, key, &caller.run_id, &got);
            }
        };
        // This computer's record of the call, written as it is sent: what the run's receipt counts.
        let lost = sequence_core::sync::Mutex::new(None::<String>);
        let sent = |tool: &str| {
            if let Ok(thread) = mapped_run_thread(&self.0.runs, &caller.run_id) {
                if crate::connectors::keep_dispatch(&self.0.store, thread, &caller.run_id, &c, tool)
                    .is_err()
                {
                    *lost.lock().expect("only this call holds it") = Some(tool.to_string());
                }
            }
        };
        let call = crate::connectors::http_call_sent(
            &c, session, message, approve, deny, headers, renew, sent,
        );
        let got = call.await.inspect(stored);
        let not_kept = lost.lock().expect("only this call holds it").take();
        if let (true, Some(tool)) = (known, not_kept) {
            crate::connectors::post_not_kept(&self.0.hub, &caller.run_id, &c, &tool).await;
        }
        match got {
            Err(_) if known && crate::connectors::kept_401(&c).is_some() => {
                // The server wants a sign-in: one Connect card on the run, and the call gets a refusal the agent can
                // answer ("try again once it is connected") instead of an exception that ends its turn.
                crate::connectors::post_sign_in(&self.0.hub, &caller.run_id, &c).await;
                crate::json_from_str::<Value>(&sequence_core::connectors::sign_in_refusal(&c, &id))
                    .map(|v| vec![v])
                    .map_err(|e| HarnessError::Failed(e.to_string()))
            }
            got => got.map_err(HarnessError::Failed),
        }
    }

    /// #1051 slice 2b: the stdio wrapper refused a call out of the grant; the card is built from this app's own row.
    async fn connector_denied(
        &self,
        caller: &Caller,
        connector: &str,
        tool: &str,
    ) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        let c = self
            .0
            .store
            .guard()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        crate::connectors::post_denied(&self.0.hub, &caller.run_id, &c, tool).await;
        Ok(())
    }

    /// MCP elicitation: the stdio wrapper's server asked a question mid-call. It is the run's `elicitation` question card
    /// (the one an ACP agent's form uses), naming the connector; a run nobody is at is declined by the hub without one.
    /// The card belongs to the save the wrapper's token was authorized for (`rev`, its `launch_rev`): a row that no
    /// longer names it gets no card, removing it withdraws the card, and an answer given after it was removed or saved
    /// again goes back as a decline.
    async fn connector_elicit_at(
        &self,
        caller: &Caller,
        connector: &str,
        rev: &str,
        params: &Value,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let c = self
            .0
            .store
            .guard()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        if rev.is_empty() || c.launch_rev != rev {
            return Ok(sequence_core::asks::elicit_declined());
        }
        let answer = self
            .0
            .hub
            .connector_elicit(&caller.run_id, &c, params)
            .await;
        if !self.connector_current(connector, rev) {
            return Ok(sequence_core::asks::elicit_declined());
        }
        Ok(answer)
    }

    /// The store stays locked, on a thread of its own (its guard cannot move between tasks), from the check that the row
    /// still names `rev` until the returned guard is dropped: no save or remove of the connector lands in between.
    fn connector_hold(&self, connector: &str, rev: &str) -> Option<Box<dyn std::any::Any + Send>> {
        let (held, checked) = std::sync::mpsc::sync_channel(0);
        let (release, released) = std::sync::mpsc::channel::<()>();
        let (store, connector, rev) = (self.0.store.clone(), connector.to_owned(), rev.to_owned());
        std::thread::spawn(move || {
            let store = store.guard();
            let current = !rev.is_empty()
                && store
                    .connector_launch_rev(&connector)
                    .ok()
                    .flatten()
                    .as_deref()
                    == Some(&rev);
            if held.send(current).is_ok() && current {
                let _ = released.recv();
            }
        });
        checked
            .recv()
            .unwrap_or(false)
            .then(|| Box::new(release) as Box<dyn std::any::Any + Send>)
    }

    /// #1205: the stdio wrapper's grant, from this app's stored row (never its command line). No row is an error, and
    /// the wrapper then has no scopes.
    async fn connector_grant(
        &self,
        caller: &Caller,
        connector: &str,
    ) -> Result<seq_mcp::ConnectorGrant, HarnessError> {
        let c = self
            .0
            .store
            .guard()
            .connector(connector)
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .ok_or_else(|| HarnessError::Failed(format!("no connector {connector}")))?;
        // A Gmail import's own run may call its three read tools and nothing else, whatever the stored grant.
        let c = crate::gmail_import::as_import_run(&caller.run_id, c);
        Ok(seq_mcp::ConnectorGrant {
            grants: c.grants,
            read_hints: c.read_hints,
            tool_scopes: c.tool_scopes,
        })
    }

    async fn computer(&self, caller: &Caller, args: &Value) -> Result<ComputerOut, HarnessError> {
        let caller = &self.at(caller);
        let c = self.0.computer.get().cloned().ok_or_else(|| {
            HarnessError::Failed("Computer use is not available on this platform yet".into())
        })?;
        run_computer(&c, &self.0.hub, &caller.run_id, args, |paused| {
            let mut v = crate::computer::state_json(Some(&c));
            v["run"] = json!(caller.run_id);
            v["paused"] = json!(paused);
            let _ = self.0.events.send("computer://state", v);
        })
        .await
    }

    async fn delegate(&self, caller: &Caller, task: &DelegateArgs) -> Result<String, HarnessError> {
        if task.profile.is_some() {
            return Err(HarnessError::Failed(
                "delegate profile is unsupported".into(),
            ));
        }
        let caller = &self.at(caller);
        self.require_seated_caller(caller)?;
        let parent = self.lead_within_depth(caller)?;
        let live = self.0.clone();
        if let Some(cap) = {
            let s = live.store.guard();
            sequence_core::team::extra_child_cap(&s, parent, live.slots.limit())
                .map_err(|e| HarnessError::Failed(e.to_string()))?
        } {
            return Err(HarnessError::ChildCap(cap));
        }
        // An AI teammate (wave 28): its own agent, model and role, its name and role at the top of its prompt.
        let mate = match task
            .teammate
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(id) => Some(
                live.store
                    .guard()
                    .teammate(&id.to_lowercase())
                    .ok()
                    .flatten()
                    .ok_or_else(|| {
                        HarnessError::Failed(format!("no AI teammate is called {id}"))
                    })?,
            ),
            None => None,
        };
        // `machine` (cross-machine delegation): none named, `local` or this computer's name is the delegate it always
        // was. Another computer is judged on the live device list and Settings, and refused with nothing made or sent
        // when it is unknown, unlinked, offline, turned off or one of two by that name, when this run may not send
        // work to another computer, or when the ask carries what a linked computer cannot honour.
        let machine = match task
            .machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            None => None,
            Some(wanted) => {
                let rows = machine_rows(&live);
                let picked = {
                    let s = live.store.guard();
                    pick_machine(
                        &rows,
                        |k| sequence_core::settings::device_off(&s, k),
                        wanted,
                    )
                };
                // A run that may not reach another computer learns nothing of them.
                if !matches!(picked, Ok(MachinePick::Here)) {
                    if let Some(why) = machine_refused(&live, &caller.run_id) {
                        return Err(HarnessError::Failed(why.into()));
                    }
                }
                match picked {
                    Ok(MachinePick::Here) => None,
                    Ok(MachinePick::There(r)) => Some(r),
                    // Peer chats off: no device list, so only this computer's own name is here.
                    Err(_)
                        if rows.is_empty()
                            && wanted.eq_ignore_ascii_case(
                                &crate::peers::devices::default_device_name(),
                            ) =>
                    {
                        None
                    }
                    Err(why) => return Err(HarnessError::Failed(why)),
                }
            }
        };
        let machine_ask = match &machine {
            None => None,
            Some(r) => {
                if mate.is_some() {
                    return Err(HarnessError::Failed(MACHINE_TEAMMATE_REFUSED.into()));
                }
                if task.readonly {
                    return Err(HarnessError::Failed(MACHINE_READ_ONLY_REFUSED.into()));
                }
                if task.folder.as_deref().is_some_and(|f| !f.trim().is_empty()) {
                    return Err(HarnessError::Failed(format!(
                        "folder names a folder on this computer: leave it out, and the work runs in the folder picked on {}.",
                        r.name
                    )));
                }
                Some(machine_pick(&live, &caller.run_id, task, r)?)
            }
        };
        // Where a Pilot runs is one fact (541, 650): allowed by its sandbox first, then placed on a linked computer
        // (itself one, or a sandbox naming one) it runs there through that computer's Pilot, judged as the lead's
        // run is here; a place that resolves to nothing refuses, never running here instead.
        let placed = match &mate {
            Some(t) => resolve_delegate_target(&live, t, parent)?,
            None => None,
        };
        // A friend's run is judged by its seat here only: a linked computer would take the work as the person's own.
        let friend = live.hub.is_friend(&caller.run_id);
        if friend && placed.is_some() {
            return Err(HarnessError::Failed(FRIEND_COMPUTER_REFUSED.into()));
        }
        // A read only run hands its hold to nothing: the device ask carries an approval mode, not the
        // restriction, so a delegation placed on a linked computer is refused rather than run writable there.
        // A run outside a coding thread still places its coding child — handing coding off is what it is for.
        if placed.is_some() && live.hub.run_read_only(&caller.run_id) {
            return Err(HarnessError::Failed(READ_ONLY_COMPUTER_REFUSED.into()));
        }
        // Coding goes to coding threads: a handoff from a run that is not one works in the folder it names, the lead's,
        // or the newest coding thread's, else the person picks; and on the model it names, the person's default for
        // that agent, else the person picks. Each pick is one question card, asked once.
        let routed = live.hub.run_codes_elsewhere(&caller.run_id);
        // A Pilot answering in a room keeps its work in its own chat: the coding thread goes under it there, and the
        // person is asked in the room, where they are.
        let (parent, ask_in, by) = {
            let s = live.store.guard();
            let bound = crate::teammates::run_mate(&caller.run_id).map(|m| m.teammate);
            let room = s
                .thread(parent)
                .ok()
                .flatten()
                .is_some_and(|t| sequence_core::groupchat::is_room(&t.kind));
            let own = bound
                .as_deref()
                .filter(|_| routed && room)
                .and_then(|m| crate::dm::dm_thread(&s, m));
            let by = bound
                .or_else(|| crate::teammates::of_thread(&s, parent).map(|t| t.id))
                .map(|m| sequence_core::groupchat::mate_member_id(&m));
            (own.unwrap_or(parent), parent, by)
        };
        let root = live.hub.run_root(&caller.run_id);
        // `Some(None)`: nothing to pick, so no folder (it runs where it would have). A friend's run picks nothing of the
        // person's: the folder it names (a relative one from where its lead works), else where its lead works.
        let folder = match (friend, routed || task.folder.is_some()) {
            _ if placed.is_some() || machine.is_some() => None,
            (true, _) => {
                let base = side_folder(&live.store.guard(), parent, None).1;
                task.folder
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(|n| match base.as_ref().or(root.as_ref()) {
                        Some(b) => b.join(n),
                        None => PathBuf::from(n),
                    })
                    // Resolved once, here: the folder checked, shown on the card and worked in is one path, whatever
                    // a link along the way points to later. One that does not resolve is refused below.
                    .map(|p| std::fs::canonicalize(&p).map_or(p, |real| plain_path(&real)))
                    .map(|p| p.to_string_lossy().into_owned())
            }
            (false, true) => {
                pick(|| {
                    let s = live.store.guard();
                    Ok(
                        match sequence_core::team::handoff_folder(
                            &s,
                            ask_in,
                            task.folder.as_deref(),
                            &live.home,
                            by.as_deref(),
                        )? {
                            sequence_core::team::Folder::At(p) => Some(Some(p)),
                            sequence_core::team::Folder::Here => Some(None),
                            sequence_core::team::Folder::Asked(_) => None,
                        },
                    )
                })
                .await?
            }
            (false, false) => None,
        };
        // The folder the side thread works in, as `spawn_side_at` places it: on the card, and for a friend's run
        // within its own.
        let (project, works_in) = match (&placed, &machine) {
            (None, None) => side_folder(&live.store.guard(), parent, folder.clone()),
            _ => (None, None),
        };
        if friend && !friend_may_work_in(root.as_deref(), project.as_deref().map(Path::new)) {
            return Err(HarnessError::Failed(FRIEND_FOLDER_REFUSED.into()));
        }
        self.owner_allows(caller, || {
            let title = task
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let title = title.map_or_else(|| delegation_title(&task.prompt), str::to_string);
            let prompt = Some(task.prompt.trim()).filter(|p| *p != title);
            let folder = works_in.as_deref().map(Path::to_string_lossy);
            Ok(json!({ "action": "delegate", "title": title, "prompt": prompt, "folder": folder }))
        })
        .await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        live.turn_spawns
            .admit(&caller.run_id, now)
            .map_err(HarnessError::Failed)?;
        if let (Some(r), Some(pick)) = (machine.as_ref(), machine_ask) {
            let mode = if live.hub.is_unattended(&caller.run_id) {
                sequence_core::approval::Mode::Ask
            } else {
                live.hub.run_mode(&caller.run_id)
            };
            let device = sequence_core::teammates::Device {
                key: r.key.clone(),
                name: r.name.clone(),
            };
            return crate::peers::commands::ask_machine(
                &live,
                ask_in,
                &device,
                &task.prompt,
                mode,
                pick,
                Some(caller.depth + 1),
            )
            .map(|(_, task_id)| task_id)
            .map_err(HarnessError::Failed);
        }
        if let (Some(d), Some(t)) = (placed.as_ref(), mate.as_ref()) {
            let mode = if live.hub.is_unattended(&caller.run_id) {
                sequence_core::approval::Mode::Ask
            } else {
                live.hub.run_mode(&caller.run_id)
            };
            return crate::peers::commands::ask_pilot_on(
                &live,
                ask_in,
                d,
                t,
                &task.prompt,
                mode,
                None,
                Some(caller.depth + 1),
            )
            .map(|(_, task_id)| task_id)
            .map_err(HarnessError::Failed);
        }
        let asked_agent = !task.agent.trim().is_empty();
        // The models this computer's CLIs reported, read before any store lock.
        let reg = crate::Api::run_models_for(Some(&live));
        // No agent named (a Pilot on Codex got Claude Code): the caller's own agent, model and effort as
        // its turn was opened; a model named alone picks its own CLI.
        let own;
        let task = match live.starts.guard().get(&caller.run_id) {
            Some(s) if mate.is_none() && task.agent.trim().is_empty() => {
                let named = task.model.as_deref().is_some_and(|m| !m.trim().is_empty());
                let (model, effort) = match named {
                    true => (task.model.clone(), task.effort.clone()),
                    false => (
                        s.model.clone(),
                        task.effort.clone().or_else(|| s.effort.clone()),
                    ),
                };
                own = DelegateArgs {
                    agent: sequence_core::providers::agent_for(&s.agent, model.as_deref()),
                    model,
                    effort,
                    ..task.clone()
                };
                &own
            }
            _ => task,
        };
        // A handoff to the caller's own provider runs as the caller's would; only another provider with no default the
        // person picked asks which model.
        let own_provider = live
            .starts
            .guard()
            .get(&caller.run_id)
            .is_some_and(|s| s.agent == task.agent.trim());
        let picked;
        let task = match routed
            && mate.is_none()
            && asked_agent
            && !own_provider
            && task.model.as_deref().is_none_or(|m| m.trim().is_empty())
        {
            true => {
                let agent = task.agent.trim().to_string();
                // The default-model order a room's member starts on: Settings' default for this agent (the lead's
                // workspace's, else Main's), else the card asks; no label shows a handoff's model before it runs.
                let settings = {
                    let s = live.store.guard();
                    sequence_core::groupchat::settings_model(&s, Some(ask_in))
                };
                let ask = sequence_core::groupchat::ModelAsk {
                    agent: Some(&agent),
                    pinned: sequence_core::groupchat::Pinned::None,
                    pilot: None,
                    settings,
                    kept: None,
                    added: &[],
                    shown: false,
                };
                let found = sequence_core::groupchat::default_model(&ask, &reg);
                let m = match found.map(|(_, m)| m) {
                    Some(m) => m,
                    None => {
                        let names: Vec<String> = reg
                            .provider(&agent)
                            .map(|p| p.models.iter().map(|m| m.name.clone()).collect())
                            .unwrap_or_default();
                        let question = format!("Which model should {agent} run on?");
                        let model = pick(|| {
                            let s = live.store.guard();
                            match sequence_core::team::ask_once(
                                &s,
                                ask_in,
                                sequence_core::team::MODEL_TOPIC,
                                &question,
                                &names,
                                by.as_deref(),
                            )? {
                                sequence_core::team::Asked::Picked(m) => Ok(Some(m)),
                                sequence_core::team::Asked::Waiting(_) => Ok(None),
                                sequence_core::team::Asked::None => {
                                    Err(format!("{agent} has no model to pick."))
                                }
                            }
                        })
                        .await?;
                        sequence_core::groupchat::MemberModel {
                            model,
                            effort: None,
                        }
                    }
                };
                picked = DelegateArgs {
                    model: Some(m.model),
                    effort: task.effort.clone().or(m.effort),
                    ..task.clone()
                };
                &picked
            }
            false => task,
        };
        // A delegation that names no model runs the order a label names for its agent (Settings' default for the lead's
        // workspace, then its first listed); a Pilot starts on its own, then the same. A read-only one keeps its cheap
        // child model.
        let filled;
        let task = match mate.is_none() {
            true => {
                let (model, effort) = {
                    let s = live.store.guard();
                    sequence_core::groupchat::delegate_default_in(
                        &reg,
                        &s,
                        Some(ask_in),
                        &task.agent,
                        task.model.as_deref(),
                        task.effort.as_deref(),
                        task.readonly,
                    )
                };
                filled = DelegateArgs {
                    model,
                    effort,
                    ..task.clone()
                };
                &filled
            }
            false => task,
        };
        let (agent, run) = match &mate {
            Some(t) => (t.agent.clone(), {
                let s = live.store.guard();
                sequence_core::groupchat::spawn_run_in(&reg, &s, ask_in, &t.agent, Some(t))
                    .map_err(HarnessError::Failed)?
            }),
            // The model and effort the lead asked for, or the reason they cannot be honoured (before anything is made).
            // The connected check is a direct message's: its pilot cannot otherwise see what it may delegate to, so the
            // refusal names what is connected. Every other lead delegates as it always did; a provider without a
            // signed-in account row in Nova never blocked a spawn here.
            None => {
                let dm = mapped_run_thread(&live.runs, &caller.run_id)
                    .ok()
                    .is_some_and(|t| crate::dm::teammate_of(&live.store.guard(), t).is_some());
                if dm {
                    ensure_delegate_connected(&live, &task.agent).map_err(HarnessError::Failed)?;
                }
                (
                    task.agent.clone(),
                    delegation_run_in_data(task, &live.data).map_err(HarnessError::Failed)?,
                )
            }
        };
        // Polish 3.1 (D2): a writing child works in its own worktree; a reader shares the lead's folder. The
        // restriction is the child's own — a read only caller's child inherits read only — not the `readonly`
        // field the caller wrote, so a read only run's delegation never makes a branch or a worktree.
        live.spawn_side_for(
            SideSpawn {
                parent,
                agent,
                run,
                prompt: task.prompt.clone(),
                title: task.title.clone(),
                depth: caller.depth + 1,
                judge: Judge::Inherit(caller.run_id.clone()),
                teammate: mate,
                capped: true,
            },
            !task.readonly && !live.hub.run_read_only(&caller.run_id),
            folder,
            (parent != ask_in).then(|| (ask_in, caller.run_id.clone())),
        )
        .map(|(_, task_id)| task_id)
        .map_err(HarnessError::Failed)
    }

    /// Hand work to another agent of the caller's chat: stored in its inbox, delivered with its next turn. The caller is
    /// the thread its run belongs to, as for `thread_message` (the run id is self-asserted, L5; a handoff only reaches
    /// the threads of that run's own tree).
    async fn handoff(
        &self,
        caller: &Caller,
        to: i64,
        stage: &str,
        body: &str,
    ) -> Result<i64, HarnessError> {
        let caller = &self.at(caller);
        let from = self.lead_within_depth(caller)?;
        let target = self.0.store.guard().thread(to).ok().flatten();
        if let Some(t) = target {
            let works_in = self.friend_reaches(caller, to)?;
            let ask = json!({ "action": "handoff", "thread_id": to, "title": t.title, "prompt": body, "folder": works_in });
            self.owner_allows(caller, || Ok(ask)).await?;
        }
        let id = sequence_core::inbox::send_in(
            &self.0.store.guard(),
            Some(&caller.run_id),
            from,
            to,
            stage,
            body,
            caller.depth,
        )
        .map_err(HarnessError::NoTeam)?;
        let _ = self.0.events.send(
            "thread://handoff",
            json!({ "id": id, "from": from, "to": to, "stage": stage }),
        );
        Ok(id)
    }

    async fn inbox(&self, caller: &Caller) -> Result<seq_mcp::InboxView, HarnessError> {
        let caller = &self.at(caller);
        let me = self.lead_of(caller)?;
        sequence_core::inbox::view(&self.0.store.guard(), me).map_err(HarnessError::Failed)
    }

    async fn threads(&self, caller: &Caller) -> Result<Vec<TeamThread>, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        sequence_core::team::list(&self.0.store.guard(), lead)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn thread_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        self.thread_read_page(caller, thread_id, limit, 0).await
    }

    async fn thread_read_page(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        sequence_core::team::read_page(
            &self.0.store.guard(),
            lead,
            thread_id,
            limit as usize,
            offset as usize,
        )
        .map_err(HarnessError::NoTeam)
    }

    async fn thread_archive(
        &self,
        caller: &Caller,
        thread_id: i64,
        archived: bool,
    ) -> Result<TeamThread, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        self.owner_allows(caller, || {
            let mut ask = self.edit_ask(lead, Some(thread_id), "archive")?;
            ask["archived"] = json!(archived);
            Ok(ask)
        })
        .await?;
        let t = sequence_core::team::set_archived(&self.0.store.guard(), lead, thread_id, archived)
            .map_err(HarnessError::NoTeam)?;
        let _ = self.0.events.send(
            "thread://archived",
            crate::archived_event(
                thread_id,
                archived,
                sequence_core::store::ArchiveSource::Tool,
            ),
        );
        if !archived {
            self.0.idle_archive_wake.notify_one();
        }
        Ok(t)
    }

    /// Rename or settle a thread the caller may edit: its own, a side thread, or one the person @-mentioned in this chat.
    /// A run someone else started asks the owner first; the sidebar hears the change.
    async fn thread_edit(
        &self,
        caller: &Caller,
        thread_id: Option<i64>,
        edit: &ThreadEdit,
    ) -> Result<EditedThread, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        self.owner_allows(caller, || match edit {
            ThreadEdit::Rename { title } => {
                let mut ask = self.edit_ask(lead, thread_id, "rename")?;
                ask["prompt"] = json!(title);
                Ok(ask)
            }
            ThreadEdit::Settle => self.edit_ask(lead, thread_id, "settle"),
        })
        .await?;
        let t = sequence_core::team::edit(&self.0.store.guard(), lead, thread_id, edit)
            .map_err(HarnessError::NoTeam)?;
        let _ = match edit {
            ThreadEdit::Rename { .. } => self.0.events.send(
                "thread://renamed",
                json!({ "thread_id": t.thread_id, "title": t.title }),
            ),
            ThreadEdit::Settle => self.0.events.send(
                "thread://settled",
                json!({ "thread_id": t.thread_id, "settled": t.settled }),
            ),
        };
        Ok(t)
    }

    /// A lead asks for a new Pilot: Ask and Auto put it on a card and only a yes makes it; Skip runs it (the owner's
    /// rule). It is made from the Pilot defaults where the request leaves a field out, with the request's instructions.
    async fn bot_create(&self, caller: &Caller, a: &BotCreateArgs) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        self.require_seated_caller(caller)?;
        let ask = json!({"name": a.name, "provider": a.provider, "model": a.model, "instructions": a.instructions});
        if !self
            .0
            .hub
            .request(&caller.run_id, "bot_create", ask)
            .await
            .allowed()
        {
            return Err(HarnessError::Failed(
                "the person did not create this Pilot".into(),
            ));
        }
        let draft = sequence_core::teammates::Draft {
            name: a.name.clone(),
            agent: a.provider.clone().unwrap_or_default(),
            model: a.model.clone(),
            ..Default::default()
        };
        let s = self.0.store.guard();
        let t = s
            .pilot_create(&draft)
            .map_err(|e| HarnessError::Failed(e.message))?;
        let t = s
            .pilot_set(&t.id, &json!({"instructions": a.instructions}))
            .map_err(|e| HarnessError::Failed(e.message))?;
        Ok(json!({"id": t.id, "name": t.name, "agent": t.agent}))
    }

    /// A Pilot sets its own routine from its chat, the way Details' Add routine does: an interval and a prompt, saved
    /// on the Pilot whose chat this is and no other. The person's yes comes first in every mode, Skip included
    /// (`ask_person`); the routine only looks (its access is left unset), so an agent cannot start unattended work
    /// that writes. An invalid one (under the interval floor) and a second one are refused before anyone is asked.
    async fn routine_set(
        &self,
        caller: &Caller,
        a: &seq_mcp::RoutineSetArgs,
    ) -> Result<Value, HarnessError> {
        use sequence_core::teammates as tm;
        let caller = &self.at(caller);
        let thread = self.lead_of(caller)?;
        let fail = |m: &str| HarnessError::Failed(m.into());
        // Read before the store is held below: the lock is not re-entrant.
        let folder = thread_project(&self.0.store.guard(), thread);
        let draft = |t: &tm::Teammate| -> Result<tm::Routine, HarnessError> {
            if t.routine.is_some() {
                return Err(fail(
                    "This Pilot already has a routine. Change it in its Details.",
                ));
            }
            let r = tm::Routine {
                every_minutes: Some(a.every_minutes),
                prompt: a.prompt.clone(),
                enabled: true,
                name: a.name.clone(),
                project: folder.clone(),
                ..Default::default()
            };
            tm::check_routine_at(None, &r, crate::routines::now_ms()).map_err(|m| fail(&m))
        };
        let pilot = |s: &Store| {
            crate::dm::teammate_of(s, thread)
                .and_then(|id| self.routine_pilot(s, caller, thread, &id))
                .ok_or_else(|| fail("routine_set is for a local Pilot's own chat"))
        };
        let (id, name) = {
            let s = self.0.store.guard();
            let t = pilot(&s)?;
            draft(&t)?;
            (t.id, t.name)
        };
        let ask = json!({
            "pilot": name, "prompt": a.prompt, "every_minutes": a.every_minutes, "access": "read"
        });
        if !self
            .0
            .hub
            .ask_person(&caller.run_id, "routine_set", ask)
            .await
            .allowed()
        {
            return Err(fail("the person did not set this routine"));
        }
        // Read again under the lock that saves: a second call that was answered first, or a routine the person
        // added by hand while the card was open, is never overwritten.
        let saved = {
            let s = self.0.store.guard();
            let mut t = pilot(&s)?;
            if t.id != id {
                return Err(fail("The Pilot changed while waiting for approval."));
            }
            t.routine = Some(draft(&t)?);
            s.put_teammate(&t).map_err(|e| fail(&e.to_string()))?;
            t
        };
        let _ = self.0.events.send("teammates://changed", json!({}));
        self.0.teammates_wake.notify_one();
        let r = saved.routine.unwrap_or_default();
        Ok(json!({"pilot": saved.id, "every_minutes": r.every_minutes, "enabled": r.enabled}))
    }

    /// Stop a side thread or a selected chat, including its running turn and delegated work.
    async fn thread_stop(
        &self,
        caller: &Caller,
        thread_id: i64,
    ) -> Result<TeamThread, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_of(caller)?;
        self.owner_allows(caller, || self.edit_ask(lead, Some(thread_id), "stop"))
            .await?;
        let target = sequence_core::team::stop_view(&self.0.store.guard(), lead, thread_id)
            .map_err(HarnessError::NoTeam)?;
        self.0.run_ids.stop_thread(thread_id);
        let stopped = self.0.stop_delegated(thread_id, true);
        self.0.close_thread_session(thread_id).await;
        stopped.map_err(HarnessError::Failed)?;
        Ok(target)
    }

    /// A new turn in an earlier side thread: its history and memory are packed around the prompt as for a turn the person
    /// types in it, it runs on the model it was started on, and its reply reports to the lead again.
    async fn thread_message(
        &self,
        caller: &Caller,
        thread_id: i64,
        prompt: &str,
    ) -> Result<String, HarnessError> {
        let caller = &self.at(caller);
        self.require_seated_caller(caller)?;
        let parent = self.lead_within_depth(caller)?;
        let live = self.0.clone();
        let works_in = self.friend_reaches(caller, thread_id)?;
        self.owner_allows(caller, || {
            let mut ask = self.side_ask(parent, thread_id, "message")?;
            ask["prompt"] = json!(prompt);
            ask["folder"] = json!(works_in);
            Ok(ask)
        })
        .await?;
        let reg = crate::Api::run_models_for(Some(&live));
        let (t, packed, resume_prompt, run, folder) = {
            let s = live.store.guard();
            let t =
                sequence_core::team::owned(&s, parent, thread_id).map_err(HarnessError::NoTeam)?;
            sequence_core::sessions::check_local_resume(&s, &t)
                .map_err(|e| HarnessError::Failed(e.message))?;
            // A read only run continues only the side threads its own run started: the lead's tree is
            // shared by every turn the lead takes, and a later read only turn must not unarchive and
            // re-queue a thread an earlier run made. A thread no run claims is not its own (fail closed).
            if live.hub.run_read_only(&caller.run_id)
                && live
                    .thread_starts
                    .guard()
                    .get(&thread_id)
                    .map(String::as_str)
                    != Some(caller.run_id.as_str())
            {
                return Err(HarnessError::NoTeam(format!(
                    "thread {thread_id} is not one of this run's side threads."
                )));
            }
            if matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Running | ThreadStatus::Queued)
            ) {
                return Err(HarnessError::NoTeam(format!(
                    "thread {thread_id} is still working. await it, then message it."
                )));
            }
            // The lead's workspace and the thread's own, as they are now, may bar its agent or be unreadable: then
            // nothing is written and no turn starts, as a new side thread would be refused.
            for th in [parent, thread_id] {
                if let Some(why) = sequence_core::workspace_rules::agent_barred(&s, th, &t.agent) {
                    return Err(HarnessError::Failed(why));
                }
            }
            // #1042: a Pilot's side thread at or over its spend limit takes no new turn; the lead's call gets why.
            if let Some(m) = crate::teammates::of_thread(&s, thread_id) {
                crate::home::pilot_cap(&s, Some(&live.data), &m.id)
                    .map_err(HarnessError::Failed)?;
            }
            let (model, effort) = sequence_core::team::asked_of(&s, thread_id);
            let run = sequence_core::providers::delegate_args_in_registry(
                &reg,
                &t.agent,
                model.as_deref(),
                effort.as_deref(),
                false,
            )
            .map_err(HarnessError::Failed)?;
            let mem: Vec<_> = s
                .mem_recall_turn(prompt, 24_000, thread_id, t.project.as_deref())
                .map(|r| r.items())
                .unwrap_or_default();
            let hist = s.text_messages(thread_id, 4000).unwrap_or_default();
            let packed = sequence_core::context::pack(&mem, &hist, prompt, 24_000).prompt;
            let continued = sequence_core::context::pack(&mem, &[], prompt, 24_000).prompt;
            // An AI teammate's thread keeps who it is on every turn.
            let brief = crate::teammates::of_thread(&s, thread_id).map(|m| {
                crate::teammates::brief_with_memory(
                    &s,
                    &m,
                    &s.teammates().unwrap_or_default(),
                    t.project.as_deref(),
                    false,
                )
            });
            // `packed` starts a fresh vendor session, `continued` goes into a resumed one.
            let packed = turn_prompt(&t.agent, false, brief.as_deref(), &packed);
            let continued = turn_prompt(&t.agent, true, brief.as_deref(), &continued);
            let folder = sequence_core::sessions::working_folder(&s, &t)
                .map_err(|e| HarnessError::Failed(e.to_string()))?
                .map(PathBuf::from);
            (t, packed, continued, run, folder)
        };
        if !seq_providers::chat_runnable(&t.agent) {
            return Err(HarnessError::Failed(format!(
                "{} cannot run {} as a side agent yet",
                sequence_core::brand::PRODUCT,
                t.agent
            )));
        }
        let program = live
            .program_for(&t.agent)
            .ok_or_else(|| HarnessError::Failed(format!("{} CLI not found on PATH", t.agent)))?;
        let run_id = live.run_ids.run_id(thread_id, &t.agent);
        // The check above is repeated with the claim, in one call under the store lock: of two calls that race, one
        // runs the turn and the other is told the thread is working (security review of ux-w17, M1).
        let (noted, prompt_id) = {
            // A review holds this reservation until its snapshot is complete. The claim then marks the turn queued.
            let _start = live
                .run_ids
                .reserve_start(thread_id)
                .map_err(|why| HarnessError::NoTeam(why.into()))?;
            let s = live.store.guard();
            let (_, prompt_id) =
                sequence_core::team::claim_turn_for_run(&s, parent, thread_id, prompt, &run_id)
                    .map_err(HarnessError::NoTeam)?;
            // The lead's chat shows which Pilot it messaged (`messaged`), as it shows one it started.
            let by = s
                .dm_teammate(parent)
                .ok()
                .flatten()
                .or_else(|| s.thread_teammate(parent).map(|t| t.id))
                .map(|id| sequence_core::groupchat::mate_member_id(&id));
            let noted = s
                .note_messaged(parent, by.as_deref(), thread_id)
                .ok()
                .flatten();
            (noted, prompt_id)
        };
        if let Some(id) = noted {
            live.thread_tools_changed(parent, id - 1, id);
        }
        live.child_runs.guard().insert(thread_id, run_id.clone());
        // The message brought an archived thread back (`claim_turn` cleared the flag); the rail shows it again.
        if t.archived {
            let _ = live.events.send(
                "thread://archived",
                json!({ "thread_id": thread_id, "archived": false }),
            );
            live.idle_archive_wake.notify_one();
        }
        let permit = live.slots.try_acquire(parent);
        if permit.is_some() {
            let _ = live.store.guard().set_status(thread_id, "running");
        }
        live.hub.inherit_run(&caller.run_id, &run_id);
        vouch_child_prompt(&live, &run_id, thread_id, prompt_id);
        // `inherit_run` copied the lead's limits over the thread's own; its teammate's setup holds again.
        apply_thread_setup(&live.hub, &live.store.guard(), &run_id, thread_id);
        let task_id = sequence_core::team::task_id(thread_id);
        let _ = live.events.send("thread://resumed", json!({ "parent": parent, "thread_id": thread_id, "task_id": task_id, "prompt": prompt, "queued": permit.is_none() }));
        let tx = live.register_task(&task_id, thread_id, &t.agent, run.label.as_deref());
        // A new turn asked for: it lifts the thread's own earlier stop, and a Stop from now on holds while it queues.
        live.children.queue(thread_id, parent);
        // A writer keeps working in its own worktree (made again when a merge removed it). A read only
        // caller's turn inherits read only (`inherit_run` above): it makes no worktree and keeps none.
        let isolate = !live.hub.run_read_only(&run_id)
            && live
                .store
                .guard()
                .thread_worktree(thread_id)
                .ok()
                .flatten()
                .is_some();
        live.clone().run_child(ChildTurn {
            tid: thread_id,
            parent,
            task_id: task_id.clone(),
            agent: t.agent,
            title: t.title,
            label: run.label,
            args: run.args,
            program,
            folder,
            run_id,
            depth: caller.depth + 1,
            prompt: packed,
            resume_prompt: Some(resume_prompt),
            permit,
            tx,
            isolate,
        });
        Ok(task_id)
    }

    async fn await_task(
        &self,
        caller: &Caller,
        task_id: &str,
        timeout_ms: u64,
    ) -> Result<TaskResult, HarnessError> {
        let task = {
            let tasks = self.0.tasks.guard();
            // A linked computer's child is opened as `remote-<thread>`; its thread's id names it as well.
            tasks.get(task_id).cloned().or_else(|| {
                let thread = sequence_core::team::task_thread(task_id)?;
                tasks
                    .values()
                    .find(|task| task.rx.borrow().thread_id == Some(thread))
                    .cloned()
            })
        };
        let Some(LiveTask { rx, routed_from }) = task else {
            return self.stored_task(caller, task_id);
        };
        let caller = self.at(caller);
        let lead = self.lead_of(&caller)?;
        let unknown = || HarnessError::UnknownTask(task_id.into());
        let thread = rx.borrow().thread_id.ok_or_else(unknown)?;
        if routed_from != Some((lead, caller.run_id)) {
            sequence_core::team::owned(&self.0.store.guard(), lead, thread)
                .map_err(|_| unknown())?;
        }
        let live = self.0.clone();
        // Time the side thread waits on the person (its question shows in the lead's chat) or queued for a slot does
        // not count against the timeout (the Oct 26 stall).
        let waiting = move || {
            let run_id = live.child_runs.guard().get(&thread).cloned();
            if let Some(q) = run_id.as_deref().and_then(|id| live.hub.waiting_for(id)) {
                return Some(format!("approval: {q}"));
            }
            let queued = live
                .store
                .guard()
                .thread(thread)
                .ok()
                .flatten()
                .is_some_and(|th| ThreadStatus::Queued.is(&th.status));
            queued.then(|| "a free slot in its batch".to_string())
        };
        let mut r = seq_mcp::await_with(rx, timeout_ms, seq_mcp::AWAIT_HARD_MS, waiting).await;
        r.machine = sequence_core::sessions::runs_on(&self.0.store.guard(), thread);
        Ok(r)
    }

    async fn memory_read_scoped(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        memory_gate(
            &self.0.hub,
            &self.0.store,
            &self.0.runs,
            &self.at(caller).run_id,
        )?;
        if !matches!(scope, Some("bot") | Some("workspace") | Some("team")) {
            return match scope.filter(|s| !s.is_empty()) {
                None => self.memory_read(caller, query, limit).await,
                Some(sc) => self.memory_read_in(caller, query, Some(sc), limit).await,
            };
        }
        let caller = &self.at(caller);
        let thread = self.0.runs.guard().get(&caller.run_id).copied();
        let v = (|| {
            let s = self.0.store.guard();
            if matches!(scope, Some("workspace") | Some("team")) {
                // The workspace layer is the team's shared brain: every run in a project of it reads
                // these notes; a run whose project links no workspace has no shared brain.
                let (who, place) = workspace_brain(&s, thread.unwrap_or(-1))?;
                let r = s
                    .mem_search_in(thread.unwrap_or(-1), &who, &place, query)
                    .map_err(HarnessError::Failed)?;
                return Ok(r
                    .into_iter()
                    .filter(|(e, _)| e.layer == sequence_core::memlayers::Layer::Workspace)
                    .take(limit as usize)
                    .map(|(e, unverified)| MemoryEntry {
                        scope: "workspace".into(),
                        key: e.topic,
                        body: marked_body(e.text, unverified),
                        project: None,
                        aliases: None,
                    })
                    .collect());
            }
            let bot = s
                .bot_of_thread(thread.unwrap_or(-1))
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(seq_mcp::NOT_A_BOT_CHAT.into()))?;
            let bot_who = sequence_core::memlayers::Who::Bot(bot.clone());
            let r = s
                .mem_search_as(
                    &sequence_core::memlayers::Asker::of(&bot_who, None),
                    thread,
                    &bot_who,
                    &sequence_core::memlayers::Place::default(),
                    query,
                    |_| true,
                    usize::MAX,
                )
                .map_err(HarnessError::Failed)?;
            Ok::<_, HarnessError>(
                r.into_iter()
                    .take(limit as usize)
                    .map(|(e, unverified)| MemoryEntry {
                        scope: "bot".into(),
                        key: bot.clone(),
                        body: marked_body(e.text, unverified),
                        project: None,
                        aliases: None,
                    })
                    .collect::<Vec<_>>(),
            )
        })();
        let hub = &self.0.hub;
        audit_read(
            hub,
            &caller.run_id,
            "Read memory",
            format!(
                "search {query:?} ({})",
                if matches!(scope, Some("workspace") | Some("team")) {
                    "the workspace's notes"
                } else {
                    "this bot's notes"
                }
            ),
            v.is_ok(),
            !hub.has_policy(&caller.run_id)
                || hub.is_unattended(&caller.run_id)
                || hub.is_peer(&caller.run_id),
        )
        .await;
        v
    }

    async fn memory_read(
        &self,
        caller: &Caller,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        self.memory_read_in(caller, query, None, limit).await
    }

    async fn run_search(
        &self,
        caller: &Caller,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[sequence_core::runlog::Kind],
        limit: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        let caller = &self.at(caller);
        let own = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
        let thread = seq_mcp::own_runlog_thread(own, thread_id)?;
        let root = self.0.data.join("runlogs");
        sequence_core::runlog::RunLog::at(root)
            .search(query, Some(thread), kinds, limit as usize)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn run_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        from: u64,
        to: Option<u64>,
    ) -> Result<sequence_core::runlog::Page, HarnessError> {
        let caller = &self.at(caller);
        let own = mapped_run_thread(&self.0.runs, &caller.run_id).ok();
        let thread = seq_mcp::own_runlog_thread(own, Some(thread_id))?;
        let root = self.0.data.join("runlogs");
        let log = sequence_core::runlog::RunLog::at(&root);
        log.read_page(thread, from, to)
            .map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn memory_write(&self, caller: &Caller, e: MemoryEntry) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        // A search after a write reads the store again (`mem_repeats`).
        lock_reads().clear();
        let agent = caller.run_id.clone();
        // D4: a note an agent writes is tagged with the calling thread's project, its chat and the thread itself. An agent
        // writes only there (ticket 6.3: a project it named won, so a run could write into another project's memory, which
        // its reads never see). A project it names must be its own; a global note is the person's (`memory_remember`).
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let s = self.0.store.guard();
        if e.scope == "bot" {
            let bot = s
                .bot_of_thread(thread)
                .map(|(b, _)| b)
                .ok_or_else(|| HarnessError::Failed(seq_mcp::NOT_A_BOT_CHAT.into()))?;
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                ..Default::default()
            };
            return remember_logged(
                &s,
                thread,
                &sequence_core::memlayers::Who::Bot(bot),
                &sequence_core::memlayers::Place::default(),
                sequence_core::memlayers::Layer::Bot,
                &note_text(&e),
                &opts,
            );
        }
        if matches!(e.scope.as_str(), "workspace" | "team") {
            // The workspace layer of `mem_entries` is the team's shared brain: the note reaches every
            // run in a project of it; a run whose project links no workspace is refused plainly.
            let (who, place) = workspace_brain(&s, thread)?;
            s.mem_may_write_in(thread, sequence_core::memlayers::Layer::Workspace, &place)
                .map_err(HarnessError::Failed)?;
            let opts = sequence_core::memlayers::MemOpts {
                kind: "note".into(),
                source: format!("run:{}", caller.run_id),
                topic: e.key.trim().to_string(),
                aliases: e.aliases.clone().unwrap_or_default(),
                ..Default::default()
            };
            return remember_logged(
                &s,
                thread,
                &who,
                &place,
                sequence_core::memlayers::Layer::Workspace,
                &note_text(&e),
                &opts,
            );
        }
        let tags = s
            .memory_tags_for_thread(thread)
            .map_err(|e| HarnessError::Failed(e.to_string()))?;
        if let Some(asked) = e
            .project
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let own = tags
                .project
                .as_deref()
                .map(sequence_core::store::project_key);
            if own.as_deref() != Some(sequence_core::store::project_key(asked).as_str()) {
                return Err(HarnessError::Failed(format!(
                    "memory_write files a note in this thread's own project only ({}); leave project out",
                    tags.project.as_deref().unwrap_or("this chat has no project folder")
                )));
            }
        }
        if !["personal", "agent"].contains(&e.scope.as_str()) {
            return Err(HarnessError::Failed(seq_mcp::unknown_memory_scope(
                &e.scope,
            )));
        }
        s.mem_remember_scoped(
            thread,
            &e.scope,
            &e.key,
            &e.body,
            e.aliases.as_deref(),
            &agent,
        )
        .map(|_| ())
        .map_err(HarnessError::Failed)
    }

    /// The calling run's own teammate memory: a direct teammate turn in a chat is bound by its run id
    /// (`teammates::bind_run`); a teammate's side thread (asked, delegated or a routine) by its thread's marker. Any other
    /// run has none.
    async fn teammate_memory(
        &self,
        caller: &Caller,
        a: &seq_mcp::TeammateMemoryArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        // A Pilot another person's computer called keeps its owner's notes to itself: the reply streams back to them.
        if self.0.hub.is_peer(&caller.run_id) {
            return Err(HarnessError::Failed(seq_mcp::MEMORY_REFUSED.into()));
        }
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let s = self.0.store.guard();
        let mate = crate::teammates::mate_of_run(&s, &caller.run_id, thread);
        let Some(m) = mate else {
            return Err(HarnessError::Failed(
                "only an AI teammate's run has its own memory; use memory_write for the shared one"
                    .into(),
            ));
        };
        let out = crate::teammates::memory_call(&s, &m, a).map_err(HarnessError::Failed)?;
        drop(s);
        if a.action.trim() != "list" {
            let _ = self
                .0
                .events
                .send("teammates://memory", json!({ "id": m.teammate }));
        }
        Ok(out)
    }

    async fn team(&self, caller: &Caller, a: &seq_mcp::TeamArgs) -> Result<Value, HarnessError> {
        let (peers, thread) = self.team_thread(&self.at(caller))?;
        let now = crate::peers::commands::now_ms();
        let (out, wait) = peers
            .with(|m| m.team_call(thread, a, now))
            .map_err(HarnessError::Failed)?;
        let Some(wait) = wait else { return Ok(out) };
        // The chat's host orders the change, so its answer is the result.
        match tokio::time::timeout(std::time::Duration::from_secs(10), wait).await {
            Ok(Ok(Ok(()))) => Ok(out),
            Ok(Ok(Err(why))) => Err(HarnessError::Failed(why)),
            _ => Ok(
                json!({ "sent": true, "note": "the chat's host has not answered yet: read the board to see the result" }),
            ),
        }
    }

    async fn artifact(
        &self,
        caller: &Caller,
        a: ArtifactArgs,
    ) -> Result<ArtifactRef, HarnessError> {
        let caller = &self.at(caller);
        let thread = self.0.runs.guard().get(&caller.run_id).copied();
        let open = a.open || a.id.as_deref().is_some_and(is_page_path);
        let r = publish_artifact(&self.0.store, &self.0.hub, thread, &caller.run_id, a).await?;
        if let (true, Some(thread)) = (open, thread) {
            self.send_open(thread, &r);
        }
        Ok(r)
    }

    async fn show(&self, caller: &Caller, kind: &str, data: &Value) -> Result<(), HarnessError> {
        let caller = &self.at(caller);
        // A page is a document, not a card: kept as a `page` artifact (versions, the chip, Docs, the pane).
        if kind == "page" {
            let thread = self.0.runs.guard().get(&caller.run_id).copied();
            let p = sequence_core::artifacts::page_from_show(data).map_err(HarnessError::Failed)?;
            let a = ArtifactArgs {
                id: Some(p.key),
                title: Some(p.title),
                kind: "page".into(),
                content: p.content,
                open: true,
            };
            let r = publish_artifact(&self.0.store, &self.0.hub, thread, &caller.run_id, a).await?;
            if let Some(thread) = thread {
                self.send_open(thread, &r);
            }
            return Ok(());
        }
        let thread = self.0.runs.guard().get(&caller.run_id).copied();
        if kind == "setting" {
            // A connector setting is the person's way in, not only a sentence: the same Connect card a refused
            // connector call posts. Its click resolves the catalogue id and starts that connector's own sign-in.
            let keys: Vec<String> = data["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|it| it["key"].as_str())
                .filter_map(|k| k.strip_prefix("tool.").map(str::to_string))
                .collect();
            if !keys.is_empty() {
                let github_app = crate::github_app::here::signed_in();
                let found = {
                    let s = self.0.store.guard();
                    keys.into_iter()
                        .filter_map(|id| {
                            crate::connectors::connector_for_setting(
                                &s,
                                &crate::connectors::Vault,
                                &id,
                                github_app,
                            )
                            .map(|found| (id, found))
                        })
                        .filter(|(_, (_, needs))| *needs)
                        .map(|(id, (c, _))| (id, c))
                        .collect::<Vec<_>>()
                };
                for (id, mut c) in found {
                    c.id = id;
                    crate::connectors::post_sign_in(&self.0.hub, &caller.run_id, &c).await;
                }
            }
        }
        show_card(
            &self.0.store,
            &self.0.hub,
            thread,
            &caller.run_id,
            kind,
            data,
        )
        .await
    }

    /// The `browser` tool: the policy asks through the approval hub (a new domain as a network call, a form submit as
    /// destructive in every mode), and each result goes into the run's chat as a `browser` card, which the workbench
    /// Browser tab reads too.
    /// A teammate's direct message reads the workspace (UI wave 2 slice 10): only a DM's run, only reads
    /// (`crate::dm::workspace_call`), off the async threads because a search walks the DM's folder.
    async fn workspace(
        &self,
        caller: &Caller,
        args: &seq_mcp::WorkspaceArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        workspace_gate(&self.0.hub, &caller.run_id, &args.action)?;
        if workspace_reads_chats(&args.action) {
            audit_read(
                &self.0.hub,
                &caller.run_id,
                "Read chats",
                format!("workspace {}", args.action),
                true,
                false,
            )
            .await;
        }
        let live = self.0.clone();
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            let ctx = {
                let s = live.store.guard();
                let teammate = crate::dm::teammate_of(&s, thread)
                    .ok_or("workspace is only for an AI teammate's direct message")?;
                let folder = s
                    .thread(thread)
                    .ok()
                    .flatten()
                    .and_then(|t| t.project)
                    .map(PathBuf::from);
                crate::dm::DmCtx { teammate, folder }
            };
            let usage = live.usage_db();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            crate::dm::workspace_call(&live.store, usage.as_deref(), &ctx, &a, now)
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The person's own chats (ticket 80, `sequence_core::mychats`), read-only, for the lead of a run the person here asked
    /// in their own chat ([`own_seat`]), asked again at the call: a warm session's next turn may be a peer's. The calling
    /// chat is left out of list and search.
    async fn chats(
        &self,
        caller: &Caller,
        args: &seq_mcp::ChatsArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.guard(), thread).is_some();
        if caller.depth > 0 || !reads_chats(&self.0.hub, &caller.run_id, dm) {
            return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into()));
        }
        // A bot's run reads only inside its scope: the project or chat its starter named, else the chat it was started in
        // (and that chat's side threads). The person's own seat reads all.
        let scope = match chat_access(&self.0.hub, &caller.run_id, dm) {
            ChatAccess::All => None,
            ChatAccess::Scoped => Some(
                self.0
                    .hub
                    .chat_read_scope(&caller.run_id)
                    .unwrap_or(sequence_core::mychats::ChatScope::Thread(thread)),
            ),
            ChatAccess::Blocked => return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into())),
        };
        let live = self.0.clone();
        let ask = sequence_core::mychats::Ask {
            action: args.action.clone(),
            query: args.query.clone(),
            chat_id: args.chat_id,
            limit: args.limit,
            scope: scope.clone(),
        };
        let out = crate::rt::spawn_blocking(move || {
            sequence_core::mychats::call(&live.store.guard(), Some(thread), &ask)
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed);
        // Every chat read is logged; a run nobody watches also shows it on its card as a step.
        let target = match args.chat_id {
            Some(id) => format!("{} chat {id} ({scope:?})", args.action),
            None => format!("{} ({scope:?})", args.action),
        };
        audit_read(
            &self.0.hub,
            &caller.run_id,
            "Read chats",
            target,
            out.is_ok(),
            scope.is_some(),
        )
        .await;
        out
    }

    /// The person's past words on a choice, for the run the person here asked in their own chat (ticket 85), from
    /// `brain.db` in the data folder, for the thread's project. Any other caller gets `not_known` with no quote.
    async fn query_user_brain(
        &self,
        caller: &Caller,
        args: &seq_mcp::BrainArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.guard(), thread).is_some();
        let db = sequence_core::brain::db_path(&self.0.data);
        if caller.depth > 0 || !own_seat(&self.0.hub, &caller.run_id, dm) || !db.is_file() {
            return Ok(sequence_core::brain::BrainReply::not_known().to_value());
        }
        let project = self
            .0
            .store
            .guard()
            .thread(thread)
            .ok()
            .flatten()
            .and_then(|t| t.project);
        let here = sequence_core::brain::Here {
            project,
            now_ms: seq_accounts::now_ms(),
        };
        let ask = args.ask();
        crate::rt::spawn_blocking(move || {
            let b =
                sequence_core::brain::BrainStore::open_read_only(&db).map_err(|e| e.to_string())?;
            b.ask(&ask, &here).map(|a| a.reply.to_value())
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// The team's corpus, for the run the person here asked in their own chat: searched and read as the person
    /// would (every tag), from `corpus.db` in the data folder. Any other caller gets `unavailable`.
    async fn corpus(
        &self,
        caller: &Caller,
        args: &seq_mcp::CorpusArgs,
    ) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let thread = mapped_run_thread(&self.0.runs, &caller.run_id)?;
        let dm = crate::dm::teammate_of(&self.0.store.guard(), thread).is_some();
        let db = sequence_core::corpus::db_path(&self.0.data);
        if caller.depth > 0 || !own_seat(&self.0.hub, &caller.run_id, dm) || !db.is_file() {
            return Ok(seq_mcp::corpus_unavailable());
        }
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            use sequence_core::corpus::{CorpusStore, Reader};
            use sequence_core::memembed::Embedder;
            let s = CorpusStore::open(&db).map_err(|e| e.to_string())?;
            let reader = Reader::new(s.all_tags().map_err(|e| e.to_string())?);
            if a.action == "read" {
                return match s
                    .read_doc(a.doc_id.unwrap_or_default(), &reader)
                    .map_err(|e| e.to_string())?
                {
                    Some(d) => Ok(seq_mcp::corpus_doc_json(
                        &d,
                        a.offset.unwrap_or_default() as usize,
                    )),
                    None => Ok(serde_json::json!({"status": "not_found"})),
                };
            }
            let embedder = seq_providers::embed_ollama::OllamaEmbedder::detect();
            let budget = a
                .budget
                .unwrap_or(seq_mcp::CORPUS_BUDGET)
                .clamp(seq_mcp::CORPUS_BUDGET_MIN, seq_mcp::CORPUS_BUDGET_MAX)
                as usize;
            let f = s
                .search(
                    a.query.as_deref().unwrap_or_default(),
                    &reader,
                    embedder.as_ref().map(|e| e as &dyn Embedder),
                    budget,
                )
                .map_err(|e| e.to_string())?;
            Ok(seq_mcp::corpus_found_json(&f))
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    async fn research(
        &self,
        caller: &Caller,
        method: &str,
        args: Value,
    ) -> Result<Value, HarnessError> {
        let caller = self.at(caller);
        if !self.caps(&caller).await.research {
            return Err(HarnessError::Failed(
                "Research is unavailable in this run".into(),
            ));
        }
        let request =
            crate::parallax::Request::named(method, args.clone()).map_err(HarnessError::Failed)?;
        // A fresh directory is not a sandbox. Ask about the actual snapshot and command, including replay.
        if request.runs_command() {
            let decision = self.0.hub.ask_person(&caller.run_id, method, args).await;
            if !decision.allowed() || !self.caps(&caller).await.research {
                return Err(HarnessError::Failed("Local probe was not approved".into()));
            }
        }
        crate::rt::spawn_blocking(move || request.execute())
            .await
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .map_err(HarnessError::Failed)
    }

    /// The lead's `worktree` tool on one of its own side threads (polish 3.1). The model never forces a discard.
    async fn worktree(&self, caller: &Caller, args: &WorktreeArgs) -> Result<Value, HarnessError> {
        let caller = &self.at(caller);
        let lead = self.lead_within_depth(caller)?;
        sequence_core::team::owned(&self.0.store.guard(), lead, args.thread_id)
            .map_err(HarnessError::NoTeam)?;
        // Socket callers can bypass the MCP descriptor. Only worktree writes reach the desktop handler.
        if !matches!(args.action.as_str(), "commit" | "merge" | "discard") {
            return Err(HarnessError::Failed(format!(
                "worktree has no action {:?}",
                args.action
            )));
        }
        self.owner_allows(caller, || {
            let mut ask = self.side_ask(lead, args.thread_id, &args.action)?;
            ask["prompt"] = json!(args.message);
            Ok(ask)
        })
        .await?;
        let live = self.0.clone();
        let a = args.clone();
        crate::rt::spawn_blocking(move || {
            live.worktree_action(a.thread_id, &a.action, a.message.as_deref(), false, 0)
        })
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)
    }

    /// A look at the build preview, through the desktop bridge's link: refused for a run that may not have it, and by the
    /// link itself while the person does not share it. The link waits on the host, so the look runs off the runtime.
    async fn preview_inspect(&self, caller: &Caller, what: &str) -> Result<Value, HarnessError> {
        if !self.caps(caller).await.preview {
            return Err(HarnessError::Failed(
                "this run cannot inspect the build preview".into(),
            ));
        }
        let inspect = self
            .0
            .preview
            .get()
            .cloned()
            .ok_or_else(|| HarnessError::Failed("this app shows no build preview".into()))?;
        let what = what.to_string();
        crate::rt::spawn_blocking(move || inspect(&what))
            .await
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .map_err(HarnessError::Failed)
    }

    /// An agent's `project_actions` call, in the folder its thread works in (its worktree, else its project): refused for
    /// a run that may not have them, and answered by the desktop bridge, which runs only what the project offers and
    /// the person approved. A run waits for its action, so the call runs off the runtime.
    async fn project_actions(&self, caller: &Caller, args: &Value) -> Result<Value, HarnessError> {
        if !self.caps(caller).await.actions {
            return Err(HarnessError::Failed(
                "this run cannot run the project's actions".into(),
            ));
        }
        let act = self
            .0
            .actions
            .get()
            .cloned()
            .ok_or_else(|| HarnessError::Failed("this app runs no project actions".into()))?;
        let thread = self.lead_of(&self.at(caller))?;
        let (folder, project) = {
            let s = self.0.store.guard();
            let t = s
                .thread(thread)
                .map_err(|e| HarnessError::Failed(e.to_string()))?
                .ok_or_else(|| HarnessError::Failed(format!("unknown thread {thread}")))?;
            let project = super::thread_project(&s, thread).unwrap_or_default();
            let folder = t
                .worktree
                .map(|w| w.path)
                .filter(|p| !p.is_empty())
                .or(t.project)
                .ok_or_else(|| HarnessError::Failed("this thread works in no project".into()))?;
            (PathBuf::from(folder), project)
        };
        let args = args.clone();
        crate::rt::spawn_blocking(move || act(&folder, &project, &args))
            .await
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .map_err(HarnessError::Failed)
    }

    async fn browser(&self, caller: &Caller, a: &BrowserArgs) -> Result<BrowserOut, HarnessError> {
        let caller = &self.at(caller);
        let out = self.0.browser.tool.call(caller, a).await?;
        self.0
            .hub
            .post(
                &caller.run_id,
                AgentEvent::Widget {
                    kind: "browser".into(),
                    data: crate::browser::frame(&out, &caller.run_id),
                },
            )
            .await;
        Ok(out)
    }
}

/// The connected providers a lead may delegate to: signed in, installed and runnable in a chat.
/// The linked computer a Pilot's delegation runs on, if its sandbox allows it and its place names one; `None` runs it
/// here. A place that resolves to nothing, or to a computer no longer linked, refuses.
fn resolve_delegate_target(
    live: &Arc<Live>,
    t: &sequence_core::teammates::Teammate,
    parent: i64,
) -> Result<Option<sequence_core::teammates::Device>, HarnessError> {
    let no = |e: sequence_core::chatapi::ApiError| HarnessError::Failed(e.message);
    let (p, project) = {
        let s = live.store.guard();
        s.sandbox_allows(&t.id).map_err(no)?;
        let project = s.thread(parent).ok().flatten().and_then(|t| t.project);
        (s.pilot_place(t).map_err(no)?, project)
    };
    // Auto asks the router outside the store's lock (item 4); none qualifies refuses.
    let p = crate::peers::commands::resolve_place(live, t, p, project.as_deref())
        .map_err(HarnessError::Failed)?;
    let s = live.store.guard();
    p.strip_prefix("device:")
        .map(|k| {
            crate::peers::devices::placement(&s, k)
                .ok_or_else(|| HarnessError::Failed("That computer is unlinked.".into()))
        })
        .transpose()
}

/// A memory body as a run reads it: one nobody vouched for says so.
fn marked_body(text: String, unverified: bool) -> String {
    if unverified {
        format!("[unverified] {text}")
    } else {
        text
    }
}

/// The team's shared brain a run's thread reads and writes: refused when its project links no workspace.
fn workspace_brain(
    s: &Store,
    thread: i64,
) -> Result<
    (
        sequence_core::memlayers::Who,
        sequence_core::memlayers::Place,
    ),
    HarnessError,
> {
    let (who, place) = s.mem_brain_seat(thread);
    if place.workspace.is_none() {
        return Err(HarnessError::Failed(
            "this run's project sits in no workspace".into(),
        ));
    }
    Ok((who, place))
}

/// A note an agent writes, as stored: its key, when it has one, before its body.
fn note_text(e: &MemoryEntry) -> String {
    if e.key.trim().is_empty() {
        e.body.clone()
    } else {
        format!("{}: {}", e.key.trim(), e.body)
    }
}

/// Keep a note in a memory layer and log the write for the thread's sync.
fn remember_logged(
    s: &Store,
    thread: i64,
    who: &sequence_core::memlayers::Who,
    place: &sequence_core::memlayers::Place,
    layer: sequence_core::memlayers::Layer,
    text: &str,
    opts: &sequence_core::memlayers::MemOpts,
) -> Result<(), HarnessError> {
    let before = s.mem_last_id();
    let kept = s
        .mem_remember(who, place, layer, text, opts)
        .map_err(HarnessError::Failed)?;
    s.mem_log_write(thread, &kept, before);
    Ok(())
}

pub(super) fn connected_delegate_agents(live: &Live) -> Vec<String> {
    let installed: Vec<String> = live.detected().into_iter().map(|d| d.kind).collect();
    let mut out: Vec<String> = live
        .accounts
        .with(|accounts| accounts.by_provider().unwrap_or_default())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p.accounts
                .iter()
                .any(|a| a.sign_in == sequence_core::accounts::SignIn::SignedIn)
        })
        .map(|p| p.provider)
        .filter(|p| installed.iter().any(|i| i == p) && seq_providers::chat_runnable(p))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `agent` may run a side thread, or the plain list of what can.
pub(super) fn ensure_delegate_connected(live: &Live, agent: &str) -> Result<(), String> {
    let connected = connected_delegate_agents(live);
    if connected.iter().any(|p| p == agent) {
        return Ok(());
    }
    if connected.is_empty() {
        return Err(format!(
            "{agent} is not connected. No connected agent can run a side thread; connect one in Settings > Providers."
        ));
    }
    Err(format!(
        "{agent} is not connected. Connected agents you can delegate to: {}",
        connected.join(", ")
    ))
}

/// The flags, model and effort a delegated thread starts with (`providers::delegate_args`): what the lead asked for, or
/// why it cannot be honoured.
pub fn delegation_run(
    task: &DelegateArgs,
) -> Result<sequence_core::providers::DelegateRun, String> {
    sequence_core::providers::delegate_args_for(
        &task.agent,
        task.model.as_deref(),
        task.effort.as_deref(),
        task.readonly,
    )
}

/// [`delegation_run`] in the registry this data folder's model cache shows: a model the owner can pick is one a lead
/// may delegate to.
/// How long a handoff waits for the person's pick on its question card.
pub(super) const PICK_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// Polls `read` until it has the person's pick: `Ok(None)` while the question card waits.
pub(super) async fn pick<T>(
    read: impl Fn() -> Result<Option<T>, String>,
) -> Result<T, HarnessError> {
    let until = tokio::time::Instant::now() + PICK_WAIT;
    loop {
        if let Some(v) = read().map_err(HarnessError::Failed)? {
            return Ok(v);
        }
        if tokio::time::Instant::now() >= until {
            return Err(HarnessError::Failed(
                "The person has not picked yet; ask again later.".into(),
            ));
        }
        // wait: the pick lands in the store from the app's card, with no event this run can await.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

pub(super) fn delegation_run_in_data(
    task: &DelegateArgs,
    data: &Path,
) -> Result<sequence_core::providers::DelegateRun, String> {
    let cache = seq_providers::models::Cache::load(&seq_providers::models::cache_path(data));
    let reg = seq_providers::models::merged(
        sequence_core::providers::registry(),
        &cache,
        &Default::default(),
    );
    sequence_core::providers::delegate_args_for_in_registry(
        &reg,
        &task.agent,
        task.model.as_deref(),
        task.effort.as_deref(),
        task.readonly,
    )
}

/// A side thread's title: the task's first sentence or line, at most 48 characters.
pub fn delegation_title(prompt: &str) -> String {
    sequence_core::team::title_of(prompt)
}

/// Where a side thread under `parent` works: folder `at` when one was given, else its lead's worktree (its work so far is
/// there), else its lead's project. The project is kept beside the folder: a lead's worktree stands in for the folder,
/// and the folder's own policy is keyed by the project.
pub(super) fn side_folder(
    s: &Store,
    parent: i64,
    at: Option<String>,
) -> (Option<String>, Option<PathBuf>) {
    let named = at.is_some();
    let project = at.or_else(|| {
        s.thread(parent)
            .ok()
            .flatten()
            .and_then(|t| t.project)
            .filter(|p| !p.trim().is_empty())
    });
    let lead_dir = if named {
        None
    } else {
        s.thread(parent)
            .ok()
            .flatten()
            .and_then(|t| {
                sequence_core::sessions::working_folder(s, &t)
                    .ok()
                    .flatten()
            })
            .map(PathBuf::from)
            .filter(|dir| dir.is_dir())
    };
    let folder = lead_dir.or(project.clone().map(PathBuf::from));
    (project, folder)
}

/// A friend's run hands work only to its own folder or one inside it, and a run with no folder only to none:
/// `works_in` is where the side thread would work, `root` the friend's run's folder.
pub(super) fn friend_may_work_in(root: Option<&Path>, works_in: Option<&Path>) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    match (root, works_in) {
        (None, None) => true,
        (Some(root), Some(at)) => real(root)
            .zip(real(at))
            .is_some_and(|(root, at)| at.starts_with(root)),
        _ => false,
    }
}

/// `p` without the verbatim prefix `canonicalize` adds on Windows, so a stored folder reads as the person knows it.
pub(super) fn plain_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with(r"UNC\") => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

/// Why a friend's run may not hand work to a folder.
pub(super) const FRIEND_FOLDER_REFUSED: &str =
    "A friend's run hands work only to this chat's folder or a folder inside it.";

/// Why a friend's run may not hand work to a Pilot on a linked computer: that computer would take it as the person's own.
pub(super) const FRIEND_COMPUTER_REFUSED: &str =
    "A friend's run hands no work to another computer.";

/// Why a read only run may not hand work to a Pilot on a linked computer: the device ask carries an approval
/// mode, not the read-only hold, so it would run writable there.
pub(super) const READ_ONLY_COMPUTER_REFUSED: &str =
    "A read only run hands no work to another computer.";

/// Why a run another computer started here may not hand work on to a linked computer: work goes one hop, from the
/// person's own seat.
pub(super) const PEER_COMPUTER_REFUSED: &str =
    "A run another computer started here hands no work to a linked computer.";

/// Why `delegate` takes a Pilot or a computer, not both: a Pilot runs where it is placed.
pub(super) const MACHINE_TEAMMATE_REFUSED: &str =
    "delegate takes teammate or machine, not both: a Pilot runs where it is placed.";

/// Why a read only child runs only here: a linked computer is sent an approval mode, not the read only hold.
pub(super) const MACHINE_READ_ONLY_REFUSED: &str =
    "A read only sub-thread runs on this computer only: a linked computer is sent an approval mode, not the read only hold.";

/// Only a personal reply bound to an owner thread can send work on from a linked computer.
/// A guest, a delegated child and a read-only run cannot.
fn machine_refused(live: &Live, run_id: &str) -> Option<&'static str> {
    if live.hub.is_friend(run_id) {
        Some(FRIEND_COMPUTER_REFUSED)
    } else if live.hub.is_peer(run_id)
        && !(live.hub.is_device(run_id)
            && live
                .starts
                .guard()
                .get(run_id)
                .is_some_and(|s| s.reply_mark.is_some()))
    {
        Some(PEER_COMPUTER_REFUSED)
    } else if live.hub.run_read_only(run_id) {
        Some(READ_ONLY_COMPUTER_REFUSED)
    } else {
        None
    }
}

/// This computer's row and its linked computers' rows of the device list, as the peer layer has them now; none while
/// peer chats are off. A computer waiting for its pairing yes, or no longer linked, is not one.
fn machine_rows(live: &Live) -> Vec<crate::peers::devices::DeviceRow> {
    let Some(peers) = live.peers.get().filter(|p| p.running()) else {
        return vec![];
    };
    peers
        .with_quiet(|m| {
            let rows = m.device_list().devices;
            Ok(rows
                .into_iter()
                .filter(|r| r.this || (r.pair_number.is_none() && m.is_linked(&r.key)))
                .collect())
        })
        .unwrap_or_default()
}

/// The agent, model and effort a `delegate {machine}` runs on there: the ones it names, else the caller's own as its
/// turn was opened (a model named alone picks its own agent), checked against what that computer offers before
/// anything is made.
fn machine_pick(
    live: &Live,
    run_id: &str,
    task: &DelegateArgs,
    row: &crate::peers::devices::DeviceRow,
) -> Result<crate::peers::devices::DevicePick, HarnessError> {
    let failed = HarnessError::Failed;
    let named = (task.model.as_deref().map(str::trim))
        .filter(|m| !m.is_empty())
        .map(String::from);
    let own = (live.starts.guard().get(run_id))
        .map(|s| (s.agent.clone(), s.model.clone(), s.effort.clone()));
    let (provider, model, effort) = match (task.agent.trim(), own) {
        ("", Some((agent, model, effort))) => match named {
            Some(m) => (
                sequence_core::providers::agent_for(&agent, Some(&m)),
                Some(m),
                task.effort.clone(),
            ),
            None => (agent, model, task.effort.clone().or(effort)),
        },
        ("", None) => {
            return Err(failed(format!(
                "Name the agent to run on {}: delegate's agent, such as claude or codex.",
                row.name
            )))
        }
        (agent, _) => (agent.to_string(), named, task.effort.clone()),
    };
    if row.agents.is_empty() {
        return Err(failed(format!(
            "{} has not said which agents it runs yet. Try again in a moment.",
            row.name
        )));
    }
    if !row.agents.iter().any(|a| a.provider == provider) {
        return Err(failed(format!("{} does not offer {provider}.", row.name)));
    }
    // The target can have newer CLI models and effort levels. Preserve an exact id the
    // built-in list does not know, and let only the target authorize it.
    let model =
        model.map(|m| crate::peers::runner::sent_model(&row.name, &provider, &m).unwrap_or(m));
    if model.as_deref().is_some_and(|m| {
        !sequence_core::providers::safe_model_id(m)
            || sequence_core::providers::agent_for(&provider, Some(m)) != provider
    }) || effort
        .as_deref()
        .is_some_and(|e| !sequence_core::providers::safe_model_id(e))
    {
        return Err(failed(
            "Choose a valid model and effort for that computer.".into(),
        ));
    }
    Ok(crate::peers::devices::DevicePick {
        provider,
        model,
        effort,
    })
}

/// A Pilot's side thread is named by that Pilot's task: when an open thread already has its
/// `title` (two Pilots asked for "Open items"), the Pilot's name leads it, so the two read apart in Threads.
pub fn distinct_title(s: &Store, title: String, pilot: Option<&str>) -> String {
    let Some(pilot) = pilot.map(str::trim).filter(|p| !p.is_empty()) else {
        return title;
    };
    let taken = s
        .threads()
        .is_ok_and(|ts| ts.iter().any(|t| !t.archived && t.title == title));
    if taken {
        format!("{pilot}: {title}")
    } else {
        title
    }
}

/// The `model` marker stored first in a side thread that was asked for a model or effort (`thread_messages` kind
/// `"model"`): a reopened thread's header shows the model it ran ("Haiku 5.5"). Not text: no prompt carries it.
pub fn model_marker(run: &sequence_core::providers::DelegateRun) -> Option<String> {
    sequence_core::team::model_marker(run)
}

impl AppHarness {
    /// `thread://open` for the listeners that read it, then `room://open_artifact` when the thread has a room.
    pub(super) fn send_open(&self, thread: i64, r: &ArtifactRef) {
        let _ = self.0.events.send("thread://open", open_payload(thread, r));
        let Ok(store) = self.0.store.lock() else {
            return;
        };
        let room = room_open_payload(&store, thread, r);
        drop(store);
        if let Some(p) = room {
            let _ = self.0.events.send("room://open_artifact", p);
        }
    }
}

/// The harness `artifact` tool in the app: the version is stored in the thread the run belongs to (so the pane lists
/// it after a restart too), then the same event goes into that run's chat, which shows its chip and opens the pane. The
/// pump records that event again; the store keeps one version for the same content. A run the app does not know, or
/// a page that does not pass `artifacts::publish`, is refused with the reason.
/// `thread://open`: the pane of `thread` opens on what the Pilot just published (`artifact {open: true}`): a page in
/// the Preview tab, anything else in the Files tab's outputs.
pub fn open_payload(thread: i64, r: &ArtifactRef) -> Value {
    let surface = if matches!(r.kind.as_str(), "html" | "page") {
        "preview"
    } else {
        "outputs"
    };
    json!({"thread_id": thread, "surface": surface, "key": r.id, "version": r.version})
}

/// `room://open_artifact`: the same open named by the room of `thread` and the artifact's portable id
/// (`rooms::stage_artifact_id`, the id a Stage tab keeps), with the `thread://open` fields beside them. `None` when the
/// thread has no room.
pub fn room_open_payload(store: &Store, thread: i64, r: &ArtifactRef) -> Option<Value> {
    let room = store.room_by_thread_id(thread).ok().flatten()?;
    let mut p = open_payload(thread, r);
    p["artifact_id"] = json!(sequence_core::rooms::stage_artifact_id(&room.room_uid, &r.id).0);
    p["room_id"] = json!(room.room_uid);
    Some(p)
}

pub async fn publish_artifact(
    store: &Mutex<Store>,
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    a: ArtifactArgs,
) -> Result<ArtifactRef, HarnessError> {
    if let Some(path) =
        a.id.as_deref()
            .filter(|p| std::path::Path::new(p.trim()).is_absolute())
    {
        return show_file(store, hub, thread, run_id, path).await;
    }
    let p =
        sequence_core::artifacts::publish(a.id.as_deref(), a.title.as_deref(), &a.kind, &a.content)
            .map_err(HarnessError::Failed)?;
    let thread = thread.ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))?;
    let row = hub
        .with_attached_run(run_id, || {
            store.guard().add_run_artifact(
                run_id,
                thread,
                &p.key,
                &p.title,
                "",
                &p.kind,
                &p.language,
                &p.content,
            )
        })
        .ok_or_else(|| HarnessError::Failed(format!("run {run_id} has no chat open")))?
        .map_err(|e| HarnessError::Failed(e.to_string()))?;
    let mut event = p.event();
    if let AgentEvent::Artifact {
        artifact_id,
        version,
        ..
    } = &mut event
    {
        *artifact_id = Some(row.id);
        *version = Some(row.version);
    }
    hub.post(run_id, event).await;
    Ok(ArtifactRef {
        id: row.key,
        version: row.version,
        title: row.title,
        kind: p.language,
    })
}

/// An `artifact` id that names a page on disk: an absolute `.html` path.
pub(super) fn is_page_path(id: &str) -> bool {
    let p = std::path::Path::new(id.trim());
    p.is_absolute()
        && p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// `artifact {id: <absolute path>}`: a page the run wrote on disk, kept under its path (the key its own write has) and shown in the
/// chat; the caller opens the pane on it.
pub(super) async fn show_file(
    store: &Mutex<Store>,
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    path: &str,
) -> Result<ArtifactRef, HarnessError> {
    let p = std::path::Path::new(path.trim());
    if !is_page_path(path) {
        return Err(HarnessError::Failed(
            "path must be the absolute path of a .html file".into(),
        ));
    }
    let thread = thread.ok_or_else(|| HarnessError::Failed(format!("unknown run {run_id}")))?;
    let real = std::fs::canonicalize(p)
        .map_err(|e| HarnessError::Failed(format!("cannot read {}: {e}", p.display())))?;
    if !is_page_path(&real.to_string_lossy()) || !real.is_file() {
        return Err(HarnessError::Failed(format!(
            "{} must resolve to a .html file",
            p.display()
        )));
    }
    let content = match sequence_core::fsx::read_capped(&real, sequence_core::artifacts::MAX_BYTES)
    {
        sequence_core::fsx::Capped::Bytes(bytes) => String::from_utf8(bytes)
            .map_err(|_| HarnessError::Failed(format!("{} is not text", p.display())))?,
        sequence_core::fsx::Capped::TooLarge => {
            return Err(HarnessError::Failed(format!(
                "the page must be a regular file of at most {} bytes",
                sequence_core::artifacts::MAX_BYTES
            )))
        }
        sequence_core::fsx::Capped::Missing => {
            return Err(HarnessError::Failed(format!("cannot read {}", p.display())))
        }
    };
    if content.trim().is_empty() {
        return Err(HarnessError::Failed("the page must have content".into()));
    }
    let path = real.to_string_lossy().into_owned();
    let mut event = sequence_core::artifacts::artifact_event(&path, &content);
    let AgentEvent::Artifact {
        title,
        kind,
        language,
        ..
    } = &event
    else {
        unreachable!()
    };
    let row = hub
        .with_attached_run(run_id, || {
            store.guard().add_run_artifact(
                run_id, thread, &path, title, &path, kind, language, &content,
            )
        })
        .ok_or_else(|| HarnessError::Failed(format!("run {run_id} has no chat open")))?
        .map_err(|e| HarnessError::Failed(e.to_string()))?;
    if let AgentEvent::Artifact {
        artifact_id,
        version,
        ..
    } = &mut event
    {
        *artifact_id = Some(row.id);
        *version = Some(row.version);
    }
    hub.post(run_id, event).await;
    Ok(ArtifactRef {
        id: row.key,
        version: row.version,
        title: row.title,
        kind: row.kind,
    })
}

/// The audit trail of a read of the person's chats or memory: a log line for every read, and when `show` (a run nobody
/// watches) a step in the run's chat, so the result card names what was read.
pub(super) async fn audit_read(
    hub: &ApprovalHub,
    run_id: &str,
    label: &str,
    target: String,
    ok: bool,
    show: bool,
) {
    eprintln!("[live] run {run_id} {label}: {target}");
    if !show {
        return;
    }
    hub.post(
        run_id,
        AgentEvent::Step {
            place: None,
            kind: sequence_core::StepKind::Read,
            label: label.into(),
            target,
            status: if ok {
                sequence_core::StepStatus::Done
            } else {
                sequence_core::StepStatus::Failed
            },
            id: None,
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
        },
    )
    .await;
}

/// What Claude calls the harness computer tool.
pub const COMPUTER_MCP: &str = "mcp__seq__computer";

/// The permission prompt passes this tool through: the call itself asks (`run_computer`). Only the harness's own tool.
pub fn asks_inside(tool: &str) -> bool {
    tool == COMPUTER_MCP
}

/// The harness `computer` tool in the app: check and resolve the call, ask the person about the window that was found
/// (computer use asks in every mode until the app is granted for the run; a harmless wait or pointer read does not ask),
/// run it off the async runtime, then put the screenshot card and the action mark into the run's chat. `state` is told
/// whether the person has the screen, for the Walk tab.
pub async fn run_computer(
    c: &Arc<crate::computer::Computer>,
    hub: &ApprovalHub,
    run_id: &str,
    args: &Value,
    state: impl Fn(bool),
) -> Result<ComputerOut, HarnessError> {
    use crate::computer::TAKEN_OVER;
    let p = c.prepare(run_id, args).map_err(HarnessError::Failed)?;
    if !p.action.harmless() {
        let d = hub
            .request(
                run_id,
                sequence_core::approval::COMPUTER_TOOL,
                p.approval.clone(),
            )
            .await;
        if !d.allowed() {
            return Err(HarnessError::Failed(if c.paused() {
                TAKEN_OVER.into()
            } else if hub.is_device(run_id) {
                "The paired computer said no, or did not answer in time".into()
            } else if hub.is_peer(run_id) {
                "A peer's run cannot use this computer".into()
            } else if hub.is_unattended(run_id) {
                "Computer use runs only in the person's own chat while they are there".into()
            } else {
                "The person said no to that".into()
            }));
        }
    }
    let c2 = c.clone();
    let done = tokio::task::spawn_blocking(move || c2.execute(&p))
        .await
        .map_err(|e| HarnessError::Failed(e.to_string()))?
        .map_err(HarnessError::Failed)?;
    if let Some(card) = done.card {
        hub.post(
            run_id,
            AgentEvent::Widget {
                kind: "screen".into(),
                data: card,
            },
        )
        .await;
    }
    if let Some(mark) = done.mark {
        hub.post(
            run_id,
            AgentEvent::Widget {
                kind: "screen_act".into(),
                data: mark,
            },
        )
        .await;
    }
    state(c.paused());
    Ok(done.out)
}

/// The harness `show` tool in the app: a checked card into the run's chat. Refused when the card cannot be drawn or the
/// run has no chat to show it in. `thread` is the run's chat: its card's links may name a ticket, a Page or a file.
pub async fn show_card(
    store: &Mutex<Store>,
    hub: &ApprovalHub,
    thread: Option<i64>,
    run_id: &str,
    kind: &str,
    data: &Value,
) -> Result<(), HarnessError> {
    sequence_core::artifacts::check_widget_in(kind, data, thread).map_err(HarnessError::Failed)?;
    let field = |name: &str| {
        data[name]
            .as_str()
            .ok_or_else(|| HarnessError::Failed(format!("Missing {name}")))
    };
    let data = match (kind, thread) {
        ("file", Some(id)) => {
            let folder = crate::peers::thread_files::local_folder(&store.guard(), id)
                .map_err(HarnessError::Failed)?
                .ok_or_else(|| HarnessError::Failed("This thread has no project".into()))?;
            let path = field("path")?.to_owned();
            // Probe one bounded page on the host. The viewer rechecks the file at read time.
            tokio::task::spawn_blocking(move || {
                let (_, own) = sequence_core::runfolder::own_folders()?;
                sequence_core::envapi::thread::thread_file(Path::new(&folder), &path, 0, &own)
                    .map(|_| ())
                    .map_err(|e| e.message)
            })
            .await
            .map_err(|e| HarnessError::Failed(e.to_string()))?
            .map_err(HarnessError::Failed)?;
            data.clone()
        }
        ("artifact", Some(id)) => {
            let key = field("id")?.trim();
            let row = store
                .guard()
                .published_artifact(id, key)
                .map_err(|e| HarnessError::Failed(e.to_string()))?
                .ok_or_else(|| {
                    HarnessError::Failed("No such published artifact in this thread".into())
                })?;
            json!({"id":row.key, "artifact_id":row.id, "language":row.language, "title":row.title})
        }
        _ => data.clone(),
    };
    let ev = AgentEvent::Widget {
        kind: kind.into(),
        data,
    };
    if hub.post(run_id, ev).await {
        Ok(())
    } else {
        Err(HarnessError::Failed(format!(
            "run {run_id} has no chat open to show the card in"
        )))
    }
}
