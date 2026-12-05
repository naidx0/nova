//! Home and Factory (401 to 406, 501 to 507): thin `Api` methods over core's Home commands (`sequence_core::homeapi`,
//! docs/CORE-API.md "Home and Factory back ends for the Pilots redesign"), run as `seqd home` runs them: against the
//! chat store, the factory store `factory.json` in the data folder names (else the chat store), now, the system time
//! zone, and the spend in `usage.db` (read only for the commands that show it).
use crate::Api;
use sequence_core::approval::{Decision, Mode};
use sequence_core::chatapi::ApiError;
use sequence_core::docs::DocItem;
use sequence_core::factory::FactoryBoard;
use sequence_core::factorystore;
use sequence_core::home::{HomeOverview, Spend};
use sequence_core::homeapi::{self, Ctx, TicketActivity};
use sequence_core::sandboxes::{run_setup, Sandbox, SandboxKind, SetupRun};
use sequence_core::store::ThreadStatus;
use sequence_core::sync::Mutex;
use sequence_core::waiting::Answered;
use sequence_core::Store;
use serde_json::Value;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::SystemTime;

/// The factory store `factory.json` names, opened once per path (the board is read on every factory change).
static FACTORY: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);
/// Cached `factory.json` contents keyed by `(data_dir, stamp)` so `home_ctx` skips disk reads when unchanged.
#[allow(clippy::type_complexity)]
static FACTORY_CFG: Mutex<Vec<(PathBuf, Option<(u64, SystemTime)>, Option<PathBuf>)>> =
    Mutex::new(Vec::new());

fn factory_path(data: &Path) -> Result<Option<PathBuf>, ApiError> {
    let cfg = factorystore::setting_path(data);
    let stamp = file_stamp(&cfg);
    if let Some((_, _, path)) = FACTORY_CFG
        .lock()
        .unwrap()
        .iter()
        .find(|(d, s, _)| d == data && *s == stamp)
    {
        return Ok(path.clone());
    }
    let path = factorystore::load(&cfg).map_err(store_err)?;
    let mut cache = FACTORY_CFG.lock().unwrap();
    cache.retain(|(d, ..)| d != data);
    cache.push((data.to_path_buf(), stamp, path.clone()));
    Ok(path)
}

fn store_err(message: impl std::fmt::Display) -> ApiError {
    ApiError {
        code: "store",
        message: message.to_string(),
    }
}

/// What a spend was read from: `usage.db`'s and its journal's size and change time, and the local day.
type SpendKey = ([Option<(u64, SystemTime)>; 2], jiff::civil::Date);

/// The spend read last from each `usage.db`. Home reads it on every reload, and `usage.db` changes only when usage is
/// ingested, so most reloads read nothing (a month of events took most of a second on a real store).
static SPEND: Mutex<Vec<(PathBuf, SpendKey, Spend)>> = Mutex::new(Vec::new());

/// Each `usage.db` a spend was read from (tests count the reads of their own).
#[cfg(test)]
static SPEND_READS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn file_stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Today's and this month's spend from `usage.db` in `data` (opened read-only), or why it could not be read.
fn spend(data: &Path, now: i64) -> Result<Spend, String> {
    let db = data.join("usage.db");
    // #1042: no usage.db yet (nothing has run on this computer) is nothing spent, not an unreadable spend.
    if !db.exists() {
        return Ok(Spend::default());
    }
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    let tz = jiff::tz::TimeZone::system();
    let day = jiff::Timestamp::from_millisecond(now)
        .map_err(|e| e.to_string())?
        .to_zoned(tz.clone())
        .date();
    let key = ([file_stamp(&db), file_stamp(Path::new(&wal))], day);
    if let Some((_, _, s)) = SPEND
        .lock()
        .unwrap()
        .iter()
        .find(|(p, k, _)| *p == db && *k == key)
    {
        return Ok(s.clone());
    }
    #[cfg(test)]
    SPEND_READS.lock().unwrap().push(db.clone());
    let u = seq_usage::Usage::open_read_only(&db, tz).map_err(|e| e.to_string())?;
    let s = u.spend(now).map_err(|e| e.to_string())?;
    let s = Spend {
        today_usd: s.today_usd,
        month_usd: s.month_usd,
        unpriced_tokens: s.unpriced_tokens,
        pilots: s.pilots,
    };
    let mut cache = SPEND.lock().unwrap();
    cache.retain(|(p, ..)| *p != db);
    cache.push((db, key, s.clone()));
    Ok(s)
}

/// Stores the embedder thread already serves (the weak handles a dropped store, as the UI readers' registry does).
static MEM_EMBEDDER: Mutex<Vec<std::sync::Weak<Mutex<Store>>>> = Mutex::new(Vec::new());

/// The layered memory's local embedder (brain plan slice 2): one thread per store, started the first time home
/// touches it, that keeps `mem_vec` filled while Ollama's `nomic-embed-text` is on this machine — 16 entries every
/// 30 s while any land, then a check every 10 min, detecting again each tick. Detect and backfill run only on the
/// thread, so app start and every home call are as fast as before; a dropped store ends it quietly, and no Ollama
/// means no embedder and the recall stays lexical.
fn mem_embedder_start(store: &Arc<Mutex<Store>>) {
    let mut all = MEM_EMBEDDER.lock().unwrap();
    all.retain(|w| w.strong_count() > 0);
    if all.iter().any(|w| w.as_ptr() == Arc::as_ptr(store)) {
        return;
    }
    all.push(Arc::downgrade(store));
    drop(all);
    let weak = Arc::downgrade(store);
    std::thread::spawn(move || loop {
        let Some(store) = weak.upgrade() else {
            return;
        };
        let mut wait = std::time::Duration::from_secs(600);
        if let Some(x) = seq_providers::embed_ollama::OllamaEmbedder::detect() {
            let s = store.lock().unwrap();
            s.mem_set_embedder(Some(Arc::new(x)));
            if s.mem_backfill_vectors(16) > 0 {
                wait = std::time::Duration::from_secs(30);
            }
        }
        drop(store);
        // wait: the embedder's tick is a real timer by design (30 s while vectors land, then every 10 min).
        std::thread::sleep(wait);
    });
}

/// #1042: may `pilot` start a run? Refused at or over its own (or the app's) cap, or when spend cannot be read while a
/// cap is set (`spend_unknown`, fail closed). `data` holds `usage.db`; none (no run engine) is nothing spent. Paused
/// pilots and parallel runs are not this check's.
pub(crate) fn pilot_cap(store: &Store, data: Option<&Path>, pilot: &str) -> Result<(), String> {
    let now = jiff::Timestamp::now().as_millisecond();
    let read = || data.map_or(Ok(Spend::default()), |d| spend(d, now));
    match store.run_start_check(read, Some(pilot)) {
        Err(e) if matches!(e.code, "over_cap" | "spend_unknown") => Err(e.message),
        _ => Ok(()),
    }
}

impl Api {
    /// Runs `f` with homeapi's context; `spend_too` reads `usage.db` first. The data folder (`usage.db`, `factory.json`) is
    /// the run engine's; an Api with no run engine (a test) reads no spend and keeps its tickets in the chat store.
    fn home_ctx<T>(
        &self,
        spend_too: bool,
        read_only: bool,
        f: impl FnOnce(&Ctx) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let data = self.live.get().map(|l| l.data.clone());
        let now = jiff::Timestamp::now().as_millisecond();
        let spend = match (&data, spend_too) {
            (Some(d), true) => spend(d, now),
            _ => Err("not read".into()),
        };
        let tz = jiff::tz::TimeZone::system();
        let store_arc = if read_only {
            self.ui_store()
        } else {
            self.store.clone()
        };
        let store = store_arc.lock().unwrap();
        mem_embedder_start(&self.store);
        let path = match &data {
            Some(d) => factory_path(d)?,
            None => None,
        };
        let Some(path) = path else {
            return f(&Ctx {
                store: &store,
                factory: &store,
                now,
                tz,
                spend,
            });
        };
        let mut slot = FACTORY.lock().unwrap();
        if slot.as_ref().is_none_or(|(p, _)| *p != path) {
            factorystore::check(&path).map_err(store_err)?;
            *slot = Some((path.clone(), Store::open(&path).map_err(store_err)?));
        }
        let factory = &slot.as_ref().expect("opened above").1;
        f(&Ctx {
            store: &store,
            factory,
            now,
            tz,
            spend,
        })
    }

    /// One Home or Factory command by its name and JSON arguments, as `seqd home` runs it.
    pub fn home_call(&self, cmd: &str, args: Value) -> Result<Value, ApiError> {
        let spend = matches!(
            cmd,
            "home_overview" | "spend_cap_get" | "spend_cap_set" | "run_start_check"
        );
        let read_only = matches!(
            cmd,
            "home_overview"
                | "spend_cap_get"
                | "guardrails_get"
                | "runtime_settings_get"
                | "gate_run_output"
                | "waiting_history"
                | "factory_board"
                | "docs_list"
                | "sandboxes_list"
                | "ticket_activity"
        );
        self.home_ctx(spend, read_only, |ctx| homeapi::call(ctx, cmd, &args))
    }

    pub fn home_overview(&self) -> Result<HomeOverview, ApiError> {
        self.home_ctx(true, true, |c| {
            c.store.home_overview(c.factory, c.now, &c.tz, &c.spend)
        })
    }

    pub fn waiting_history(&self, limit: usize) -> Result<Vec<Answered>, ApiError> {
        self.home_ctx(false, true, |c| c.store.waiting_history(c.factory, limit))
    }

    pub fn factory_board(&self) -> Result<FactoryBoard, ApiError> {
        self.home_ctx(false, true, |c| Ok(c.factory.factory_board(c.now)?))
    }

    /// The board of one project (its factory id); `None` is the whole board.
    pub fn factory_board_in(&self, project: Option<&str>) -> Result<FactoryBoard, ApiError> {
        self.home_ctx(false, true, |c| {
            Ok(c.factory.factory_board_in(c.now, project)?)
        })
    }

    /// Workspace `workspace`'s default project (its first factory), if it has any.
    pub fn default_project(&self, workspace: &str) -> Result<Option<String>, ApiError> {
        self.home_ctx(false, true, |c| Ok(c.factory.default_factory(workspace)?))
    }

    /// Workspace `workspace`'s projects as (id, name), the default one first.
    pub fn factories_in(&self, workspace: &str) -> Result<Vec<(String, String)>, ApiError> {
        self.home_ctx(false, true, |c| Ok(c.factory.factories_in(workspace)?))
    }

    pub fn ticket_activity(&self, id: i64) -> Result<TicketActivity, ApiError> {
        self.home_ctx(false, true, |c| homeapi::ticket_activity(c, id))
    }

    pub fn docs_list(&self, sort: &str, limit: Option<usize>) -> Result<Vec<DocItem>, ApiError> {
        self.home_ctx(false, true, |c| c.store.docs_list(sort, limit))
    }

    pub fn sandboxes_list(&self) -> Result<Vec<Sandbox>, ApiError> {
        self.home_ctx(false, true, |c| c.store.sandboxes_list())
    }

    /// 504 follow-up: the person's `text` on ticket `id`, run in the ticket's conversation as a chat send is (the thread
    /// made and linked first when the ticket has none): the thread's agent, the ticket's model and pilot, the person's
    /// saved permission mode, in the thread's folder, else the ticket's repository, else the one `folder` gives (the shell's
    /// default, asked only then). The turn's events go to `emit`; returns the thread once the turn is done. A thread that
    /// is running refuses it (`conflict`).
    pub async fn ticket_follow_up(
        &self,
        id: i64,
        text: String,
        folder: impl FnOnce() -> Option<String>,
        emit: crate::Emit,
    ) -> Result<i64, ApiError> {
        let text = text.trim().to_string();
        if text.is_empty() {
            return Err(ApiError::invalid("Write the follow-up first."));
        }
        let tid = self.home_call("ticket_thread", serde_json::json!({ "id": id }))?["thread_id"]
            .as_i64()
            .ok_or_else(|| store_err("The ticket has no conversation."))?;
        let ticket = self.home_ctx(false, true, |c| Ok(c.factory.ticket(id)?));
        let ticket =
            ticket?.ok_or_else(|| ApiError::not_found(format!("There is no ticket {id}.")))?;
        let th = self.store.lock().unwrap().thread(tid).map_err(store_err)?;
        let th = th.ok_or_else(|| store_err("The ticket's conversation is gone."))?;
        if ThreadStatus::Running.is(&th.status) {
            return Err(ApiError::conflict(
                "The pilot is still working on this ticket. Send it when the run ends.",
            ));
        }
        let repo = ticket
            .link("repo")
            .map(String::from)
            .filter(|r| Path::new(r).is_dir());
        let project = th
            .project
            .clone()
            .or(repo)
            .or_else(|| folder().filter(|f| !f.trim().is_empty()));
        if th.project.is_none() && project.is_some() {
            self.thread_set_project(tid, project.clone())
                .map_err(store_err)?;
        }
        let mode = self.person_mode();
        let model = Some(ticket.model.clone()).filter(|m| !m.is_empty());
        self.run_agent(
            tid,
            text,
            th.agent,
            mode,
            model,
            None,
            project,
            None,
            None,
            ticket.pilot,
            emit,
        )
        .await
        .map_err(|m| ApiError {
            code: "run",
            message: m,
        })?;
        Ok(tid)
    }

    /// Turn into tickets: the channel's conversation (thread `thread_id`) split into tickets with one worker each, by the
    /// Pilot it addresses (`pilot`) on its own agent and model, else the default planning model (Settings, Pilots),
    /// else the cheap naming model. One short session in an empty folder that may use no tools; nothing is filed yet.
    pub async fn tickets_propose(
        &self,
        thread_id: i64,
        pilot: Option<String>,
    ) -> Result<Vec<homeapi::Proposed>, ApiError> {
        use sequence_core::tickets::Worker;
        let (said, roster, defaults) = {
            let s = self.store.lock().unwrap();
            let said = s.text_messages(thread_id, 200).map_err(store_err)?;
            (said, s.teammates().unwrap_or_default(), s.pilot_defaults()?)
        };
        let lv = self
            .live
            .get()
            .cloned()
            .ok_or_else(|| store_err("Nothing can plan here yet."))?;
        let detected = lv.detected();
        let available: Vec<String> = detected.iter().map(|d| d.kind.clone()).collect();
        let mate = pilot
            .as_deref()
            .and_then(|c| roster.iter().find(|m| m.id == c));
        let (agent, model) = match (mate, &defaults.agent) {
            (Some(m), _) => (m.agent.clone(), m.model.clone().unwrap_or_default()),
            (None, Some(a)) => (a.clone(), defaults.model.clone().unwrap_or_default()),
            (None, None) => match sequence_core::naming::title_model(&available) {
                Some((a, m, _)) => (a.to_string(), m.to_string()),
                None => {
                    return Err(ApiError::conflict(
                        "Connect an agent to turn this into tickets.",
                    ))
                }
            },
        };
        let program = detected
            .iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path.clone())
            .ok_or_else(|| ApiError::conflict(format!("{agent} is not on this computer.")))?;
        let args = sequence_core::providers::registry()
            .provider(&agent)
            .map(|p| p.args(&model, None))
            .unwrap_or_default();
        let default = match &pilot {
            Some(id) if mate.is_some() => Worker::Pilot { id: id.clone() },
            _ => Worker::Model {
                agent: agent.clone(),
                model: model.clone(),
            },
        };
        let mut workers: Vec<String> = roster.iter().map(|m| format!("pilot {}", m.id)).collect();
        workers.extend(available.iter().map(|a| {
            format!(
                "model {a} {}",
                if *a == agent {
                    model.as_str()
                } else {
                    "default"
                }
            )
        }));
        let transcript: Vec<(String, String)> = said
            .iter()
            .map(|m| {
                (
                    if m.role == "user" {
                        "person".to_string()
                    } else {
                        agent.clone()
                    },
                    m.body.clone(),
                )
            })
            .collect();
        if transcript.is_empty() {
            return Err(ApiError::invalid(
                "There is nothing in this conversation to turn into tickets yet.",
            ));
        }
        let ask = homeapi::split_prompt(&transcript, &workers);
        let account = lv.account_for(thread_id, &agent);
        let _active = crate::live::ACTIVE.begin(&agent);
        let raw = crate::naming::ask_raw(
            program,
            account,
            args,
            &ask,
            std::time::Duration::from_secs(90),
        )
        .await
        .ok_or_else(|| store_err("The planner did not answer. Try again."))?;
        let pilots: Vec<String> = roster.iter().map(|m| m.id.clone()).collect();
        let rows = homeapi::parse_split(&raw, &pilots, &default);
        if rows.is_empty() {
            return Err(store_err(
                "The planner found no tickets in this conversation.",
            ));
        }
        Ok(rows)
    }

    /// A question about the board (the Factory prompt box answers it): `snapshot` is the board's tickets, asked
    /// of the workspace's default Pilot (Settings), else the default planning model, else the cheap naming model, as one
    /// short session in an empty folder that may use no tools. Nothing is filed and no thread is made.
    pub async fn board_ask(&self, question: String, snapshot: String) -> Result<String, ApiError> {
        let question = question.trim().to_string();
        if question.is_empty() {
            return Err(ApiError::invalid("Write the question first."));
        }
        let ask = format!(
            "You answer a question about a software factory's board. Use only the tickets below and answer briefly in plain Markdown; say so when the board does not show it.\n\nBoard (newest first; id, title, column, owner, checks, updated):\n{snapshot}\n\nQuestion: {question}"
        );
        self.ask_own_pilot(
            &ask,
            std::time::Duration::from_secs(90),
            "Connect an agent to ask about the board.",
        )
        .await
    }

    /// One shot to the person's own Pilot: the default Pilot from Settings, else the default planning model, else the
    /// naming model, with no tools and no thread. `none` is the refusal when no agent is connected. The answer comes
    /// back trimmed; no answer in `wait` is an error.
    pub(crate) async fn ask_own_pilot(
        &self,
        ask: &str,
        wait: std::time::Duration,
        none: &str,
    ) -> Result<String, ApiError> {
        let (roster, defaults, default_pilot) = {
            let s = self.store.lock().unwrap();
            let id = s
                .app_settings(None)
                .ok()
                .and_then(|a| a.values["default_pilot"].as_str().map(String::from));
            (s.teammates().unwrap_or_default(), s.pilot_defaults()?, id)
        };
        let lv = self
            .live
            .get()
            .cloned()
            .ok_or_else(|| store_err("Nothing can answer here yet."))?;
        let detected = lv.detected();
        let available: Vec<String> = detected.iter().map(|d| d.kind.clone()).collect();
        let mate = default_pilot
            .as_deref()
            .and_then(|c| roster.iter().find(|m| m.id == c));
        let (agent, model) = match (mate, &defaults.agent) {
            (Some(m), _) => (m.agent.clone(), m.model.clone().unwrap_or_default()),
            (None, Some(a)) => (a.clone(), defaults.model.clone().unwrap_or_default()),
            (None, None) => match sequence_core::naming::title_model(&available) {
                Some((a, m, _)) => (a.to_string(), m.to_string()),
                None => return Err(ApiError::conflict(none)),
            },
        };
        let program = detected
            .iter()
            .find(|d| d.kind == agent)
            .map(|d| d.path.clone())
            .ok_or_else(|| ApiError::conflict(format!("{agent} is not on this computer.")))?;
        let args = sequence_core::providers::registry()
            .provider(&agent)
            .map(|p| p.args(&model, None))
            .unwrap_or_default();
        let account = lv.account_for(0, &agent);
        let _active = crate::live::ACTIVE.begin(&agent);
        crate::naming::ask_raw(program, account, args, ask, wait)
            .await
            .map(|t| t.trim().to_string())
            .ok_or_else(|| store_err("The Pilot did not answer. Try again."))
    }

    /// Create from a Turn into tickets card: each row filed into the queue with its one worker and a `source` link to
    /// the channel's thread, then one line in the channel from the person naming them. Returns the tickets in the card's order.
    pub fn tickets_file(
        &self,
        thread_id: i64,
        rows: Vec<homeapi::Proposed>,
    ) -> Result<Vec<sequence_core::tickets::Ticket>, ApiError> {
        self.tickets_file_by(thread_id, rows, None)
    }

    /// [`Api::tickets_file`] with the Pilot that planned them (`planner`, a teammate id; `None`: each row's own Pilot
    /// or agent). Each ticket records who asked (the thread's last person before the split, T31) and who planned it.
    pub fn tickets_file_by(
        &self,
        thread_id: i64,
        rows: Vec<homeapi::Proposed>,
        planner: Option<String>,
    ) -> Result<Vec<sequence_core::tickets::Ticket>, ApiError> {
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|r| !r.title.trim().is_empty())
            .collect();
        if rows.is_empty() {
            return Err(ApiError::invalid("Keep at least one ticket."));
        }
        let (asker, planner) = {
            let s = self.store.lock().unwrap();
            let name = |id: &str| s.find_teammate(id).map_or(id.to_string(), |t| t.name);
            let planner = planner.as_deref().map(name);
            let asker = s.asker_of(thread_id).map_err(store_err)?;
            let by_row: Vec<String> = rows
                .iter()
                .map(|r| match (&planner, &r.worker) {
                    (Some(p), _) => p.clone(),
                    (None, sequence_core::tickets::Worker::Pilot { id }) => name(id),
                    (None, sequence_core::tickets::Worker::Model { agent, .. }) => agent.clone(),
                })
                .collect();
            (asker, by_row)
        };
        let mut out = Vec::new();
        for (r, planned) in rows.into_iter().zip(planner) {
            let v = self.home_call(
                "ticket_create",
                serde_json::json!({ "title": r.title.trim(), "worker": r.worker, "by": "person" }),
            )?;
            let id = v["id"]
                .as_i64()
                .ok_or_else(|| store_err("The ticket was not filed."))?;
            let mut links = vec![sequence_core::tickets::Link::new(
                "source",
                &thread_id.to_string(),
            )];
            for (key, who) in [("planned_by", Some(&planned)), ("asked_by", asker.as_ref())] {
                if let Some(w) = who.filter(|w| !w.trim().is_empty()) {
                    links.push(sequence_core::tickets::Link::new(key, w));
                }
            }
            let mut t = None;
            for link in &links {
                t = Some(self.home_ctx(false, false, |c| Ok(c.factory.link_ticket(id, link)?))?);
            }
            out.extend(t);
        }
        let names: Vec<String> = out
            .iter()
            .map(|t| format!("{} (#{})", t.title, t.id))
            .collect();
        let line = match out.len() {
            1 => format!("Filed 1 ticket in Mission Control: {}", names[0]),
            n => format!("Filed {n} tickets in Mission Control: {}", names.join(", ")),
        };
        let s = self.store.lock().unwrap();
        s.add_message(thread_id, "user", "text", &line)
            .map_err(store_err)?;
        Ok(out)
    }

    /// The person's saved permission mode (Settings, Agents), as a chat starts with; the hub's without a run engine.
    fn person_mode(&self) -> Mode {
        match self.live.get() {
            Some(l) => sequence_core::router::load(&l.data.join("agent-settings.json")).permission,
            None => self.hub.mode(),
        }
    }

    fn sandbox(&self, id: &str) -> Result<Sandbox, ApiError> {
        self.sandboxes_list()?
            .into_iter()
            .find(|b| b.id == id)
            .ok_or_else(|| ApiError::not_found(format!("There is no sandbox {id}.")))
    }

    /// Restart (616): the runner of sandbox `id` starts fresh. This computer's is the run engine: its warm agent
    /// sessions close, so the next run starts its agent again. A sandbox that is not `restartable` is `conflict`.
    pub fn sandbox_restart(&self, id: &str) -> Result<Sandbox, ApiError> {
        let b = self.sandbox(id)?;
        if !b.restartable {
            return Err(ApiError::conflict(format!(
                "{} has no runner to restart from here.",
                b.name
            )));
        }
        if let Some(live) = self.live.get() {
            live.close_sessions();
        }
        Ok(b)
    }

    /// Set up (616): runs the setup script of local sandbox `id` in its folder once the approval rules agree, judged as
    /// a `Bash` call of the person's own run in their saved mode with the folder as its root (their "Always allow" rules
    /// answer it). One they would be asked about returns `ask` with the question; `allow` is their yes to it. A pass
    /// marks the sandbox set up.
    pub async fn sandbox_setup(&self, id: &str, allow: bool) -> Result<SetupRun, ApiError> {
        let b = self.sandbox(id)?;
        if b.kind != SandboxKind::Local {
            return Err(ApiError::invalid(format!(
                "Only this computer runs setup scripts today; {} is not on it.",
                b.name
            )));
        }
        let script = b
            .setup_script
            .ok_or_else(|| ApiError::invalid(format!("{} has no setup script.", b.name)))?;
        let folder = b
            .folder
            .filter(|f| Path::new(f).is_dir())
            .ok_or_else(|| ApiError::invalid(format!("Choose a folder for {} first.", b.name)))?;
        let run_id = format!("sandbox-setup:{id}");
        let input = serde_json::json!({ "command": script });
        self.hub.set_run_mode(&run_id, self.person_mode());
        self.hub.set_run_root(&run_id, PathBuf::from(&folder));
        if allow {
            self.hub
                .grant_once(&run_id, sequence_core::approval::rule_key("Bash", &input));
        }
        // Decided now by a rule or the mode, or a question for the person; dropping the request withdraws the question.
        let decided = {
            let mut ask = std::pin::pin!(self.hub.request(&run_id, "Bash", input));
            match ask.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(d) => Some(d),
                Poll::Pending => None,
            }
        };
        // The decision is all this run needed the hub for: no mode, root or grant outlives the call.
        self.hub.detach(&run_id);
        match decided {
            None => {
                return Err(ApiError {
                    code: "ask",
                    message: format!("Run {script} in {folder}?"),
                })
            }
            Some(Decision::Deny) => {
                return Err(ApiError {
                    code: "denied",
                    message: format!("Your approval rules do not allow {script} here."),
                })
            }
            Some(_) => {}
        }
        let (dir, cmd) = (folder.clone(), script.clone());
        let run = crate::rt::spawn_blocking(move || run_setup(Path::new(&dir), &cmd))
            .await
            .map_err(store_err)?
            .map_err(store_err)?;
        if run.ok {
            self.store.lock().unwrap().sandbox_set_up(id, &script)?;
        }
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::ApprovalHub;
    use serde_json::json;
    use std::sync::Arc;

    /// Home reads the spend on every reload: `usage.db` is read only when it took new usage since the last read (or the
    /// day changed), and what it took is counted.
    #[test]
    fn spend_reads_usage_db_only_when_it_changed() {
        let dir = std::env::temp_dir().join(format!("seq-shell-spend-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = jiff::Timestamp::now().as_millisecond();
        let u = seq_usage::Usage::open(dir.join("usage.db"), jiff::tz::TimeZone::system()).unwrap();
        let run = |ts: i64, input: u64| seq_usage::RunUsage {
            provider: "claude".into(),
            account_id: "acc".into(),
            session_id: format!("s{ts}"),
            project: String::new(),
            model: "claude-sonnet-4-5".into(),
            ts,
            input,
            output: 0,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            request_id: None,
            task_class: seq_usage::RunClass::Unknown,
        };
        assert!(u.insert_run(run(now - 2_000, 1_000_000)).unwrap());
        let reads = || {
            SPEND_READS
                .lock()
                .unwrap()
                .iter()
                .filter(|p| **p == dir.join("usage.db"))
                .count()
        };
        let before = reads();
        let first = spend(&dir, now).unwrap();
        assert!(first.today_usd > 0.0, "{first:?}");
        assert_eq!(spend(&dir, now + 1).unwrap(), first);
        assert_eq!(
            reads() - before,
            1,
            "an unchanged usage.db is not read again"
        );
        assert!(u.insert_run(run(now - 1_000, 1_000_000)).unwrap());
        let second = spend(&dir, now + 2).unwrap();
        assert!(
            second.today_usd > first.today_usd,
            "new usage is counted: {first:?} then {second:?}"
        );
        assert_eq!(reads() - before, 2);
        drop(u);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1042: a computer that has never run anything has no `usage.db` yet: it has spent nothing (a cap or a Pilot's
    /// limit then lets the run start), and reading it creates no file.
    #[test]
    fn a_missing_usage_db_is_zero_spend() {
        let dir = std::env::temp_dir().join(format!("seq-shell-nospend-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = jiff::Timestamp::now().as_millisecond();
        assert_eq!(spend(&dir, now), Ok(Spend::default()));
        assert!(
            !dir.join("usage.db").exists(),
            "reading spend creates no usage.db"
        );
        let s = sequence_core::store::Store::memory_db().unwrap();
        s.set_spend_cap(Some(50.0), None).unwrap();
        assert!(s.run_start_check(|| spend(&dir, now), None).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn home_and_factory_read_and_act_through_the_api() {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let t = api
            .home_call("ticket_create", json!({ "title": "Signup form" }))
            .unwrap();
        let id = t["id"].as_i64().unwrap();
        let board = api.factory_board().unwrap();
        assert_eq!(board.columns[0].cards[0].ticket.id, id);
        let a = api.ticket_activity(id).unwrap();
        assert_eq!((a.thread_id, a.run, a.mergeable), (None, None, false));
        let tid = api.home_call("ticket_thread", json!({ "id": id })).unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        assert_eq!(api.ticket_activity(id).unwrap().thread_id, Some(tid));
        assert_eq!(api.sandboxes_list().unwrap()[0].id, "local");
        assert!(api.docs_list("recent", None).unwrap().is_empty());
        assert!(api.waiting_history(5).unwrap().is_empty());
        assert_eq!(api.home_overview().unwrap().stats.running, 0);
        assert_eq!(
            api.home_call("no_such", json!({})).unwrap_err().code,
            "unknown_command"
        );
    }

    #[test]
    fn a_follow_up_needs_words_a_ticket_and_an_idle_conversation() {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let emit: crate::Emit = Arc::new(|_| true);
        let send = |id: i64, text: &str| {
            crate::rt::block_on(api.ticket_follow_up(id, text.into(), || None, emit.clone()))
        };
        let id = api
            .home_call("ticket_create", json!({ "title": "Signup form" }))
            .unwrap()["id"]
            .as_i64()
            .unwrap();
        assert_eq!(send(id, "  ").unwrap_err().code, "invalid");
        assert_eq!(send(999, "Run lint").unwrap_err().code, "not_found");
        assert_eq!(
            api.ticket_activity(id).unwrap().thread_id,
            None,
            "a refused follow-up makes no thread"
        );
        let tid = api.home_call("ticket_thread", json!({ "id": id })).unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .set_status(tid, "running")
            .unwrap();
        assert_eq!(send(id, "Run lint").unwrap_err().code, "conflict");
        api.store.lock().unwrap().set_status(tid, "done").unwrap();
        let e = send(id, "Run lint").unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            ("run", crate::NO_PROJECT),
            "an idle ticket reaches the run engine, which wants a folder"
        );
    }

    fn api_with(hub: Arc<ApprovalHub>) -> Api {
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

    fn folder(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("seq-shell-sandbox-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Set up runs the script only once the approval rules agree: the person's mode asks (and the question is withdrawn
    /// until they say yes), their "Always allow" rule answers it, and a pass makes the sandbox ready.
    #[test]
    fn set_up_runs_the_script_once_the_approval_rules_agree() {
        let (hub, _asks) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = api_with(hub.clone());
        let dir = folder("setup");
        let add = |args: Value| api.home_call("sandbox_add", args).unwrap();
        add(json!({ "name": "Site", "folder": dir, "setup_script": "echo ready > made.txt" }));
        add(json!({ "name": "Cloud box", "kind": "cloud", "setup_script": "pnpm install" }));
        add(json!({ "name": "Bare", "folder": dir }));
        let setup = |id: &str, allow: bool| {
            let r = crate::rt::block_on(api.sandbox_setup(id, allow));
            let run = format!("sandbox-setup:{id}");
            assert!(
                !hub.has_policy(&run) && hub.run_root(&run).is_none(),
                "{id}: its run mode and root are gone after the call"
            );
            r
        };
        let e = setup("Site", false).unwrap_err();
        assert_eq!(e.code, "ask", "{}", e.message);
        assert!(e.message.contains("echo ready > made.txt"), "{}", e.message);
        assert!(!dir.join("made.txt").exists(), "nothing ran before the yes");
        assert!(
            hub.pending_requests().is_empty(),
            "the question was withdrawn"
        );
        let run = setup("Site", true).unwrap();
        assert!(run.ok && run.exit_code == Some(0), "{run:?}");
        assert!(
            dir.join("made.txt").exists(),
            "it ran in the sandbox's folder"
        );
        assert_eq!(
            api.sandbox("Site").unwrap().state,
            sequence_core::sandboxes::SandboxState::Ready
        );
        // The person's rule for that exact command answers it next time.
        api.home_call(
            "sandbox_set",
            json!({ "id": "Site", "setup_script": "echo again > two.txt" }),
        )
        .unwrap();
        hub.add_always(sequence_core::approval::rule_key(
            "Bash",
            &json!({ "command": "echo again > two.txt" }),
        ));
        assert!(setup("Site", false).unwrap().ok);
        assert!(dir.join("two.txt").exists());
        for (id, code) in [
            ("Cloud box", "invalid"),
            ("Bare", "invalid"),
            ("Nowhere", "not_found"),
        ] {
            assert_eq!(setup(id, true).unwrap_err().code, code, "{id}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Idle(tokio::sync::mpsc::Receiver<sequence_core::event::AgentEvent>);

    #[async_trait::async_trait]
    impl seq_providers::Session for Idle {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut tokio::sync::mpsc::Receiver<sequence_core::event::AgentEvent> {
            &mut self.0
        }
        async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn steer(&mut self, _text: &str) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn respond(
            &mut self,
            _id: &str,
            _d: sequence_core::approval::Decision,
        ) -> seq_providers::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> seq_providers::Result<String> {
            Ok(String::new())
        }
        async fn close(&mut self) {}
    }

    /// Restart on this computer closes the run engine's warm agent sessions; a sandbox with no runner here refuses.
    #[test]
    fn restart_closes_this_computers_warm_sessions() {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = api_with(hub.clone());
        let dir = folder("restart");
        let live = crate::live::Live::new_in(
            api.store.clone(),
            hub,
            api.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd-not-built.exe"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let _ = api.live.set(live.clone());
        let warm = crate::sessions::Warm {
            key: crate::sessions::Key {
                thread_id: 1,
                agent: "claude".into(),
                account_id: "acc".into(),
                cwd: "C:/p".into(),
                config_id: "c".into(),
            },
            session: Box::new(Idle(tokio::sync::mpsc::channel(1).1)),
            identity: "w1".into(),
            session_event: None,
            last_used: std::time::Instant::now(),
        };
        live.sessions.put(warm, std::time::Instant::now());
        assert_eq!(live.sessions.len(), 1);
        api.home_call(
            "sandbox_add",
            json!({ "name": "Cloud box", "kind": "cloud" }),
        )
        .unwrap();
        let e = api.sandbox_restart("Cloud box").unwrap_err();
        assert_eq!(e.code, "conflict", "{}", e.message);
        assert_eq!(live.sessions.len(), 1, "a refused restart closes nothing");
        assert_eq!(api.sandbox_restart("local").unwrap().id, "local");
        assert_eq!(live.sessions.len(), 0, "the warm session closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // #1042 slice 3: every Pilot run start is checked against the Pilot's spend limit, with spend read from the run
    // engine's real `usage.db` (a session stamped to the Pilot in `session_captains`, as PR 1200 stamps it).
    enum Db {
        Spent,
        Corrupt,
        Missing,
    }

    /// An Api with a run engine (no CLIs found here) and Atlas, `cap` a month; Bea has no limit.
    fn cap_api(tag: &str, cap: f64, db: Db) -> (Api, PathBuf) {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = api_with(hub.clone());
        let dir = folder(tag);
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let usage = data.join("usage.db");
        match db {
            Db::Spent => {
                let u = seq_usage::Usage::open(&usage, jiff::tz::TimeZone::system()).unwrap();
                let run = seq_usage::RunUsage {
                    provider: "claude".into(),
                    account_id: "acc".into(),
                    session_id: "s-atlas".into(),
                    project: "p".into(),
                    model: "claude-sonnet-4-5".into(),
                    ts: jiff::Timestamp::now().as_millisecond(),
                    input: 1_000_000,
                    output: 0,
                    cache_write: 0,
                    cache_read: 0,
                    reasoning: 0,
                    request_id: None,
                    task_class: seq_usage::RunClass::ChatTurn,
                };
                assert!(u.insert_run(run).unwrap());
                u.set_session_pilot("s-atlas", "atlas").unwrap();
            }
            Db::Corrupt => std::fs::write(&usage, b"not a database").unwrap(),
            Db::Missing => {}
        }
        let live = crate::live::Live::new_in(
            api.store.clone(),
            hub,
            api.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd-not-built.exe"),
            Arc::new(crate::NoEvents),
            data,
            dir.join("home"),
            Box::new(Vec::new),
        );
        let _ = api.live.set(live);
        for t in [
            json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": cap }),
            json!({ "id": "bea", "name": "Bea", "agent": "claude" }),
        ] {
            let t: sequence_core::teammates::Teammate = serde_json::from_value(t).unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
        }
        (api, dir)
    }

    fn mate(api: &Api, id: &str) -> sequence_core::teammates::Teammate {
        api.store.lock().unwrap().teammate(id).unwrap().unwrap()
    }

    fn chat_turn(thread_id: i64, teammate: Option<&str>) -> crate::Turn {
        crate::Turn {
            thread_id,
            prompt: "hi".into(),
            agent: "claude".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: None,
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: teammate.map(String::from),
            class: seq_usage::RunClass::ChatTurn,
        }
    }

    /// Runs `t` and returns its error and how many events it streamed.
    fn run(api: &Api, t: crate::Turn) -> (String, usize) {
        let n = Arc::new(Mutex::new(0usize));
        let c = n.clone();
        let emit: crate::Emit = Arc::new(move |_| {
            *c.lock().unwrap() += 1;
            true
        });
        let err = crate::rt::block_on(crate::turn::start_turn(api, t, emit, None)).unwrap_err();
        let n = *n.lock().unwrap();
        (err, n)
    }

    fn dm(api: &Api, id: &str) -> i64 {
        let t = mate(api, id);
        crate::dm::open(&api.store.lock().unwrap(), &t, None).unwrap()
    }

    fn rows(api: &Api, tid: i64) -> Vec<(String, String)> {
        let s = api.store.lock().unwrap();
        let m = s.messages(tid, 0, 100).unwrap();
        m.into_iter().map(|m| (m.kind, m.body)).collect()
    }

    #[test]
    fn a_turn_with_agents_off_on_this_computer_is_refused_and_starts_nothing() {
        let (api, dir) = cap_api("local-off", 100.0, Db::Missing);
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread_as("work", "claude", None, "chat", None)
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({"local_runs": false}))
            .unwrap();
        let (err, events) = run(&api, chat_turn(tid, None));
        assert_eq!(err, sequence_core::settings::LOCAL_RUNS_OFF);
        assert_eq!(events, 0, "nothing streamed");
        assert_eq!(
            rows(&api, tid).last().unwrap(),
            &("error".to_string(), err.clone())
        );
        let th = api.store.lock().unwrap().thread(tid).unwrap().unwrap();
        assert_ne!(th.status, "running", "no run started");
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({"local_runs": true}))
            .unwrap();
        let (err, _) = run(&api, chat_turn(tid, None));
        assert_ne!(
            err,
            sequence_core::settings::LOCAL_RUNS_OFF,
            "on: the turn goes past the switch"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// New-thread plan slice 1: a thread made on computer X (`create_thread_on`) sends its first turn to X, through X's
    /// Pilot, never here: with both linked computers switched off, the refusal names X, the one the turn went to. The
    /// thread list's side map names X and its state; a thread made here is not in it; an unknown key makes no thread.
    #[test]
    fn a_thread_made_on_a_computer_sends_its_first_turn_there() {
        let (api, dir) = cap_api("made-on", 100.0, Db::Missing);
        let (x, y) = ("ab".repeat(32), "cd".repeat(32));
        for (id, key, name) in [("studio", &x, "Studio"), ("mini", &y, "Mac mini")] {
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": id, "name": name, "agent": "claude", "device": { "key": key, "name": name } }),
            )
            .unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
        }
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({"devices_enabled": { &x: false, &y: false }}))
            .unwrap();
        let on_x = api
            .create_thread_on(
                "work".into(),
                "claude".into(),
                None,
                None,
                None,
                Some(x.clone()),
            )
            .unwrap();
        let (err, _) = run(&api, chat_turn(on_x, None));
        assert_eq!(
            err, "Studio is turned off in Settings, Devices.",
            "the first turn went to Studio"
        );
        let here = api
            .create_thread_on("here".into(), "claude".into(), None, None, None, None)
            .unwrap();
        let computers = api.thread_computers().unwrap();
        let c = &computers[&on_x];
        assert_eq!(
            (c.key.as_str(), c.name.as_str(), c.online, c.linked),
            (x.as_str(), "Studio", false, true)
        );
        assert!(
            !computers.contains_key(&here),
            "a thread made here runs here"
        );
        let threads = || api.store.lock().unwrap().threads().unwrap().len();
        let before = threads();
        let err = api
            .create_thread_on(
                "nope".into(),
                "claude".into(),
                None,
                None,
                None,
                Some("ef".repeat(32)),
            )
            .unwrap_err();
        assert_eq!(err, "That computer has no Pilot here yet; pair it again.");
        assert_eq!(threads(), before, "no thread was made");
        // The Pilot row gone, the pin is stale: the list says so.
        api.store.lock().unwrap().remove_teammate("studio").unwrap();
        assert!(!api.thread_computers().unwrap()[&on_x].linked);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_ask_to_a_linked_computer_switched_off_is_refused_before_anything_is_made() {
        let (api, dir) = cap_api("device-off", 100.0, Db::Missing);
        let key = "ab".repeat(32);
        let t: sequence_core::teammates::Teammate = serde_json::from_value(
            json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": key, "name": "Studio" } }),
        )
        .unwrap();
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread("work", "claude", None)
            .unwrap();
        let threads = || api.store.lock().unwrap().threads().unwrap().len();
        let before = threads();
        let live = api.live.get().unwrap().clone();
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({"devices_enabled": { &key: false }}))
            .unwrap();
        let err = crate::peers::commands::ask_device(&live, tid, &t, "hi", Mode::Ask).unwrap_err();
        assert_eq!(err, "Studio is turned off in Settings, Devices.");
        assert_eq!(threads(), before, "no side thread was made");
        api.store
            .lock()
            .unwrap()
            .app_settings_set(None, &json!({"devices_enabled": { &key: true }}))
            .unwrap();
        let err = crate::peers::commands::ask_device(&live, tid, &t, "hi", Mode::Ask).unwrap_err();
        assert_eq!(
            err, "Peer chats are not running on this computer.",
            "on: the ask goes past the switch"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dm_turn_as_an_over_cap_pilot_is_refused_and_starts_nothing() {
        let (api, dir) = cap_api("cap-dm", 1.0, Db::Spent);
        let tid = dm(&api, "atlas");
        let before = rows(&api, tid).len();
        let (err, events) = run(&api, chat_turn(tid, None));
        assert!(err.starts_with("Atlas reached its $1"), "{err}");
        assert!(err.contains("a month limit"), "{err}");
        assert_eq!(events, 0, "nothing streamed");
        let r = rows(&api, tid);
        assert_eq!(r.len(), before + 1, "only the refusal row: {r:?}");
        assert_eq!(r.last().unwrap(), &("error".to_string(), err.clone()));
        let th = api.store.lock().unwrap().thread(tid).unwrap().unwrap();
        assert_ne!(th.status, "running", "no run started");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_automation_as_an_over_cap_pilot_is_refused() {
        let (api, dir) = cap_api("cap-auto", 1.0, Db::Spent);
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread_as("nightly", "claude", None, "automation", None)
            .unwrap();
        let t = crate::turn::automation_turn(
            tid,
            "go".into(),
            "claude".into(),
            None,
            Some(&mate(&api, "atlas")),
        );
        let emit: crate::Emit = Arc::new(|_| true);
        let start = crate::turn::start_turn_with_run_id(&api, t, emit, None, "run-auto".into());
        let err = crate::rt::block_on(start).unwrap_err();
        assert!(err.starts_with("Atlas reached its"), "{err}");
        assert!(rows(&api, tid)
            .iter()
            .any(|(k, b)| k == "error" && *b == err));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_home_ticket_run_with_an_over_cap_pilot_is_refused() {
        let (api, dir) = cap_api("cap-ticket", 1.0, Db::Spent);
        let id = api
            .home_call(
                "ticket_create",
                json!({ "title": "Signup form", "pilot": "atlas" }),
            )
            .unwrap()["id"]
            .as_i64()
            .unwrap();
        let emit: crate::Emit = Arc::new(|_| true);
        let e = crate::rt::block_on(api.ticket_follow_up(id, "Run lint".into(), || None, emit))
            .unwrap_err();
        assert_eq!(e.code, "run");
        assert!(e.message.starts_with("Atlas reached its"), "{}", e.message);
        let tid = api.ticket_activity(id).unwrap().thread_id.unwrap();
        assert!(rows(&api, tid)
            .iter()
            .any(|(k, b)| k == "error" && *b == e.message));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fail closed: a corrupt usage.db refuses a Pilot with a limit; a missing one is nothing spent.
    #[test]
    fn a_pilot_whose_spend_cannot_be_read_is_refused_but_a_missing_db_is_not() {
        let (api, dir) = cap_api("cap-corrupt", 1.0, Db::Corrupt);
        let (err, _) = run(&api, chat_turn(dm(&api, "atlas"), None));
        assert!(
            err.starts_with("Spend could not be read, so Atlas's"),
            "{err}"
        );
        let (free, _) = run(&api, chat_turn(dm(&api, "bea"), None));
        assert!(
            !free.contains("Spend could not be read"),
            "no limit, no read: {free}"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let (api, dir) = cap_api("cap-missing", 1.0, Db::Missing);
        let (err, _) = run(&api, chat_turn(dm(&api, "atlas"), None));
        let (free, _) = run(&api, chat_turn(dm(&api, "bea"), None));
        assert_eq!(err, free, "a missing usage.db runs as before");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Under its limit a Pilot's turn goes exactly where a Pilot with no limit goes (here: no CLI on this computer).
    #[test]
    fn an_under_cap_pilot_runs_as_before() {
        let (api, dir) = cap_api("cap-under", 100.0, Db::Spent);
        let (under, _) = run(&api, chat_turn(dm(&api, "atlas"), None));
        let (free, _) = run(&api, chat_turn(dm(&api, "bea"), None));
        assert_eq!(under, free);
        assert!(!under.contains("limit"), "{under}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A lead's turn is never held to a Pilot's limit, even in a chat that @-mentioned the over-cap Pilot.
    #[test]
    fn a_non_pilot_run_is_never_checked_against_a_pilots_cap() {
        let (api, dir) = cap_api("cap-lead", 1.0, Db::Spent);
        let tid = api
            .store
            .lock()
            .unwrap()
            .create_thread("lead", "claude", None)
            .unwrap();
        let (lead, _) = run(&api, chat_turn(tid, None));
        assert!(!lead.contains("Atlas"), "{lead}");
        let (atlas, _) = run(&api, chat_turn(tid, Some("atlas")));
        assert!(atlas.starts_with("Atlas reached its"), "control: {atlas}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reviewer tests for PR 1211 (#1042 slice 3).
    mod rev1211 {
        use super::*;

        /// A side thread of `parent` carrying `mate`'s marker, as spawn_side makes one.
        fn side_thread(api: &Api, parent: i64, mate_id: &str) -> i64 {
            let t = mate(api, mate_id);
            let s = api.store.lock().unwrap();
            let tid = s
                .create_thread_as("side", "claude", Some(parent), "chat", None)
                .unwrap();
            s.add_message(tid, "agent", "teammate", &crate::teammates::marker(&t))
                .unwrap();
            tid
        }

        /// R1: a reply the person types in an over-cap Pilot's side thread runs as that Pilot (setup by marker, spend
        /// stamped by marker) and must be refused like a DM turn.
        #[test]
        fn rev_a_reply_in_an_over_cap_pilots_side_thread_is_refused() {
            let (api, dir) = cap_api("rev-side-reply", 1.0, Db::Spent);
            let lead = api
                .store
                .lock()
                .unwrap()
                .create_thread("lead", "claude", None)
                .unwrap();
            let side = side_thread(&api, lead, "atlas");
            assert_eq!(
                api.store
                    .lock()
                    .unwrap()
                    .thread_teammate(side)
                    .map(|t| t.id),
                Some("atlas".into()),
                "precondition"
            );
            let (err, _) = run(&api, chat_turn(side, None));
            assert!(
                err.starts_with("Atlas reached its"),
                "reply in Atlas's side thread ran past the cap: {err}"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }

        /// R2: spawn_side for an over-cap Pilot makes no thread and returns the limit line (the live.rs call has no test).
        #[test]
        fn rev_spawn_side_for_an_over_cap_pilot_makes_nothing() {
            let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
            let api = api_with(hub.clone());
            let dir = folder("rev-spawn-side");
            let data = dir.join("data");
            std::fs::create_dir_all(&data).unwrap();
            let u = seq_usage::Usage::open(data.join("usage.db"), jiff::tz::TimeZone::system())
                .unwrap();
            assert!(u
                .insert_run(seq_usage::RunUsage {
                    provider: "claude".into(),
                    account_id: "acc".into(),
                    session_id: "s-atlas".into(),
                    project: "p".into(),
                    model: "claude-sonnet-4-5".into(),
                    ts: jiff::Timestamp::now().as_millisecond(),
                    input: 1_000_000,
                    output: 0,
                    cache_write: 0,
                    cache_read: 0,
                    reasoning: 0,
                    request_id: None,
                    task_class: seq_usage::RunClass::ChatTurn,
                })
                .unwrap());
            u.set_session_pilot("s-atlas", "atlas").unwrap();
            drop(u);
            let fake = dir.join("no-such-claude");
            let live = crate::live::Live::new_in(
                api.store.clone(),
                hub,
                api.runs.clone(),
                dir.join("approvals.sock"),
                dir.join("seqd-not-built.exe"),
                Arc::new(crate::NoEvents),
                data,
                dir.join("home"),
                Box::new(move || {
                    vec![sequence_core::detect::DetectedCli {
                        kind: "claude".into(),
                        name: "Claude".into(),
                        path: fake.clone(),
                    }]
                }),
            );
            let t: sequence_core::teammates::Teammate = serde_json::from_value(
                json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 1.0 }),
            )
            .unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
            let lead = api
                .store
                .lock()
                .unwrap()
                .create_thread("lead", "claude", None)
                .unwrap();
            let before = api.store.lock().unwrap().threads().unwrap().len();
            let got = live.spawn_side(crate::live::SideSpawn {
                parent: lead,
                agent: "claude".into(),
                run: Default::default(),
                prompt: "check it".into(),
                title: None,
                depth: 1,
                judge: crate::live::Judge::Mode(Mode::Ask),
                teammate: Some(t),
                capped: false,
            });
            let err = got.expect_err("an over-cap Pilot's side thread must be refused");
            assert!(err.starts_with("Atlas reached its"), "{err}");
            assert_eq!(
                api.store.lock().unwrap().threads().unwrap().len(),
                before,
                "no side thread made"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }

        /// R3: app-wide cap over -> a Pilot with NO own limit is refused, while a lead turn in the same app is not.
        /// (Documents the inconsistency; passes at head.)
        #[test]
        fn rev_app_wide_cap_refuses_only_pilot_runs() {
            let (api, dir) = cap_api("rev-app-cap", 100.0, Db::Spent);
            api.store
                .lock()
                .unwrap()
                .set_spend_cap(Some(1.0), None)
                .unwrap();
            let (bea, _) = run(&api, chat_turn(dm(&api, "bea"), None));
            let lead = api
                .store
                .lock()
                .unwrap()
                .create_thread("lead", "claude", None)
                .unwrap();
            let (plain, _) = run(&api, chat_turn(lead, None));
            eprintln!("bea: {bea}\nlead: {plain}");
            assert!(bea.starts_with("Spend reached the $1"), "bea: {bea}");
            assert!(!plain.contains("Spend reached"), "lead: {plain}");
            let _ = std::fs::remove_dir_all(&dir);
        }

        /// R4: corrupt usage.db + app-wide cap -> every Pilot (even one with no own limit) is refused; the message says
        /// nothing about what to do.
        #[test]
        fn rev_corrupt_db_with_app_cap_refuses_a_pilot_with_no_limit() {
            let (api, dir) = cap_api("rev-corrupt-app", 1.0, Db::Corrupt);
            api.store
                .lock()
                .unwrap()
                .set_spend_cap(Some(50.0), None)
                .unwrap();
            let (bea, _) = run(&api, chat_turn(dm(&api, "bea"), None));
            eprintln!("bea: {bea}");
            assert!(bea.starts_with("Spend could not be read"), "{bea}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
