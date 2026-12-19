//! The Pilots redesign's chat commands (docs/CORE-API.md "Chat back ends for the Pilots redesign"): each is the core
//! `Store` method of the same name on the Api's store, with core's typed refusal (`ApiError { code, message }`), and the
//! change events the chat screens follow.
use crate::computer::ComputerFrame;
use crate::Api;
use sequence_core::changes::Change;
use sequence_core::chatapi::ApiError;
use sequence_core::goals::{Goal, GoalStep};
use sequence_core::groupchat::{Handoff, Said};
use sequence_core::pilot_morning::Morning;
use sequence_core::pilots::{Paused, PilotDefaults, PilotState, PilotStatus, PilotsWatch};
use sequence_core::slash::{self, Aside, Slash, SlashCommand};
use sequence_core::store::ThreadStatus;
use sequence_core::sync::Mutex;
use sequence_core::teamfile::{self, Imported, Plan};
use sequence_core::teammates::{Draft, Teammate};
use sequence_core::turnqueue::{QueueItem, Retry, TurnNext};
use sequence_core::unread::{Replies, Unread};
use serde_json::Value;
use std::sync::{Arc, LazyLock};

type C<T> = Result<T, ApiError>;

/// Captured under the same store lock as the due prompt, before any route lookup.
pub(crate) struct TimedResume {
    pub(crate) reply_mark: Option<String>,
}

/// The most turns one Auto send runs, its own included (T56).
pub const AUTO_TURNS: u32 = 5;
/// The most turns [`Api::queue_send_unattended`] sends for a closed chat in one go.
pub const QUEUE_UNATTENDED_MAX: u32 = 20;
/// How long the unattended sender, once a turn has ended, leaves its open chat to send the next itself:
/// [`SETTLE_TICKS`] of [`SETTLE_TICK`], a minute. A running turn it waits out however long it takes.
const SETTLE_TICKS: u32 = 240;
const SETTLE_TICK: std::time::Duration = std::time::Duration::from_millis(250);

/// The unattended senders, one per thread (gap 5): each claim takes a new number and stands until a newer claim on its
/// thread replaces it, so two never send the same queue. Keyed by the writer store, as `UI_READERS` is, so the stores
/// of tests running side by side never share an entry.
type Senders = Vec<(std::sync::Weak<Mutex<sequence_core::Store>>, i64, u64)>;
static SENDERS: LazyLock<Mutex<Senders>> = LazyLock::new(Mutex::default);
static SENDER_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// One claim on a thread's queue; dropping it gives the thread up unless a newer claim already took it.
struct Sender {
    store: std::sync::Weak<Mutex<sequence_core::Store>>,
    thread_id: i64,
    n: u64,
}

impl Sender {
    fn claim(api: &Api, thread_id: i64) -> Self {
        let store = Arc::downgrade(&api.store);
        let n = SENDER_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut all = SENDERS.lock().unwrap();
        all.retain(|(w, _, _)| w.strong_count() > 0);
        match all
            .iter_mut()
            .find(|(w, t, _)| w.ptr_eq(&store) && *t == thread_id)
        {
            Some(e) => e.2 = n,
            None => all.push((store.clone(), thread_id, n)),
        }
        Sender {
            store,
            thread_id,
            n,
        }
    }

    /// Still the thread's sender: no newer claim replaced this one.
    fn stands(&self) -> bool {
        SENDERS
            .lock()
            .unwrap()
            .iter()
            .any(|(w, t, n)| w.ptr_eq(&self.store) && *t == self.thread_id && *n == self.n)
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        SENDERS
            .lock()
            .unwrap()
            .retain(|(w, t, n)| !(w.ptr_eq(&self.store) && *t == self.thread_id && *n == self.n));
    }
}
/// The prompt an Auto turn continues with; a reply that ends with [`AUTO_DONE`] ends the run of turns.
pub const AUTO_CONTINUE: &str =
    "Continue on your own with the next step. When the work is done, end your reply with DONE.";
pub const AUTO_DONE: &str = "DONE";

/// The thread's line for an app-queued message refused for good (a friend's lead's wake whose folder is not known, or a
/// wake with no record of whose lead it was): it is dropped, never sent as the owner's, and never blocks the queue.
pub const WAKE_DROPPED: &str =
    "The results of the threads a lead started could not be sent: whose lead it was is not known here, so they were dropped rather than sent as yours.";

/// What a message sent while a turn runs does (T56): Steer interrupts the turn with it, Queue sends it after the turn
/// (the default), Auto sends it after the turn and lets the Pilot go on by itself, at most [`AUTO_TURNS`] turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendVerb {
    Steer,
    #[default]
    Queue,
    Auto,
}

/// What to send when a turn ends ([`Api::queue_after_turn`]): a queued message, or an Auto turn's continue prompt.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NextSend {
    pub text: String,
    /// An Auto turn's own prompt (not the person's): the view shows no person line for it.
    pub auto: bool,
    /// Which turn of [`AUTO_TURNS`] an Auto continue is (2 for the first continue; 0 for a queued message).
    pub turn: u32,
    /// Who queued it ([`sequence_core::turnqueue::QueueItem::who`]): `None` for the person's own message. One the app
    /// queued is sent held ([`Api::send_held`]), never as the person's.
    pub who: Option<String>,
    /// The run an app-queued message was sent for ([`sequence_core::approval::Origin`], a lead's wake): its turn keeps
    /// that run's seat and limits.
    pub origin: Option<sequence_core::approval::Origin>,
}

fn auto_key(thread_id: i64) -> String {
    format!("turn_auto:{thread_id}")
}

/// The last `pilots://status` sent, so a read that changed nothing is not sent again.
static PILOTS: LazyLock<Mutex<PilotsWatch>> = LazyLock::new(Mutex::default);

/// What Export team says when the file cannot be written where the person chose.
pub const TEAM_UNWRITTEN: &str = "Nova could not write the team file there, so nothing was saved.";
/// What Export team and Import team say when the profile's store cannot be reached.
pub const TEAM_UNREACHABLE: &str = teamfile::say::UNREACHABLE;

/// A team file's text, read at most one byte past the limit.
fn team_text(r: impl std::io::Read) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = vec![];
    r.take(teamfile::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| teamfile::say::NOT_A_TEAM.to_string())?;
    if bytes.len() > teamfile::MAX_BYTES {
        return Err(teamfile::say::TOO_BIG.into());
    }
    String::from_utf8(bytes).map_err(|_| teamfile::say::NOT_A_TEAM.to_string())
}

/// The roster and the active side threads behind its status, newest first.
#[derive(Default)]
pub struct PilotActivity {
    pub status: Vec<PilotStatus>,
    pub threads: Vec<(String, sequence_core::store::Thread)>,
}

/// [`Api::pilots_status`] on one store read, given the Pilots answering in a channel now.
fn pilots_status_in(
    s: &sequence_core::Store,
    turning: &[(String, i64, String)],
) -> C<PilotActivity> {
    let threads = s.pilot_threads()?;
    let mut list = s.pilots_status_for(&threads)?;
    for st in list.iter_mut().filter(|x| {
        matches!(
            x.state,
            PilotState::Idle
                | PilotState::Watching
                | PilotState::Done
                | PilotState::Error
                | PilotState::HandingOff
        )
    }) {
        let at = match turning.iter().find(|(id, _, _)| *id == st.id) {
            Some((_, thread, chat)) => Some((*thread, chat.clone())),
            None => crate::dm::dm_thread(s, &st.id)
                .map(|t| (t, sequence_core::groupchat::chat_id_of(t))),
        };
        let Some((thread, chat)) = at else { continue };
        let Some(t) = s.thread(thread).ok().flatten() else {
            continue;
        };
        let dm_busy = ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working);
        if dm_busy || turning.iter().any(|(id, _, _)| *id == st.id) {
            st.state = if ThreadStatus::Waiting.is(&t.status) {
                PilotState::Waiting
            } else {
                PilotState::Working
            };
            st.task = Some(t.title);
            st.thread_id = Some(thread);
            st.place = Some(chat);
        }
    }
    Ok(PilotActivity {
        status: list,
        threads,
    })
}

impl Api {
    /// The core's status, with what runs no side thread of its own (the sidebar must not keep saying Idle): a
    /// Pilot answering in a channel now, and one whose direct message runs, is working there.
    pub fn pilots_status(&self) -> C<Vec<PilotStatus>> {
        self.pilot_activity().map(|a| a.status)
    }

    pub fn pilot_activity(&self) -> C<PilotActivity> {
        let turning = crate::team::turning(Arc::as_ptr(&self.store) as usize);
        self.reads(move |s| pilots_status_in(s, &turning))
    }

    pub fn pilot_set(&self, id: &str, pilot: &Value) -> C<Teammate> {
        self.store.lock().unwrap().pilot_set(id, pilot)
    }

    pub fn pilot_pause(&self, id: &str, paused: bool) -> C<Paused> {
        self.store.lock().unwrap().pilot_pause(id, paused)
    }

    pub fn pilots_pause_all(&self, paused: bool) -> C<Paused> {
        self.store.lock().unwrap().pilots_pause_all(paused)
    }

    pub fn pilot_defaults_get(&self) -> C<PilotDefaults> {
        self.store.lock().unwrap().pilot_defaults()
    }

    pub fn pilot_defaults_set(&self, defaults: &PilotDefaults) -> C<PilotDefaults> {
        self.store.lock().unwrap().set_pilot_defaults(defaults)
    }

    pub fn pilot_create(&self, draft: &Draft) -> C<Teammate> {
        self.store.lock().unwrap().pilot_create(draft)
    }

    /// Create a Pilot with the wizard's validated mark and optional schedule in the same write.
    pub fn pilot_create_configured(
        &self,
        draft: &Draft,
        mark: sequence_core::pilots::Mark,
        routine: Option<&sequence_core::teammates::Routine>,
    ) -> C<Teammate> {
        self.store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pilot_create_configured(draft, Some(mark), routine)
    }

    /// The Pilot as `<folder>/.claude/agents/<id>.md` (Settings, a Pilot, "Export to .claude/agents").
    pub fn pilot_export(
        &self,
        id: &str,
        folder: &std::path::Path,
    ) -> C<sequence_core::chatapi::Exported> {
        sequence_core::chatapi::pilot_export(&self.store.lock().unwrap(), id, folder)
    }

    /// Inspect a Pilot's declarative required connectors against the store's installed connectors
    /// and per-Pilot grants (used to render inline Setup Cards in real time).
    pub fn pilot_missing_connectors(
        &self,
        pilot_id: String,
    ) -> crate::R<Vec<sequence_core::connectors::MissingConnector>> {
        sequence_core::connectors::pilot_missing_connectors(
            &self.store.lock().unwrap_or_else(|e| e.into_inner()),
            &pilot_id,
        )
    }

    /// Grant a connector and its requested scopes to a Pilot in real time: wraps
    /// `connector_set("teammate:{id}")` and `connector_set_scope` while keeping `Send` tools
    /// fail-closed under `AUTO_ASKS`.
    pub fn pilot_grant_connector(
        &self,
        pilot_id: String,
        connector_id: String,
        scopes: Vec<sequence_core::connectors::Scope>,
    ) -> crate::R<sequence_core::connectors::Connector> {
        let mut c = self.connector_set(
            connector_id.clone(),
            format!("teammate:{pilot_id}"),
            Some(true),
        )?;
        for scope in scopes {
            c = self.connector_set_scope(connector_id.clone(), scope, true)?;
        }
        if c.never_ask_sends {
            c = self.connector_set_never_ask_sends(connector_id, false)?;
        }
        Ok(c)
    }

    /// List the built-in token-free starter Team Packs (`engineering`, `founder-gtm`).
    pub fn team_packs() -> Vec<sequence_core::team_packs::TeamPack> {
        sequence_core::team_packs::starter_packs()
    }

    /// Install a built-in starter Team Pack atomically through `.nova-team.json` (`team_plan` + `team_import`).
    pub fn team_pack_install(
        &self,
        pack_id: String,
        home: Option<&std::path::Path>,
        person: &str,
    ) -> crate::R<sequence_core::team_packs::TeamPackInstallReport> {
        let pack = sequence_core::team_packs::starter_pack(&pack_id)
            .ok_or_else(|| format!("Unknown starter team pack: {pack_id}."))?;
        let who = if person.trim().is_empty() {
            "Me"
        } else {
            person.trim()
        };
        pack.install_into(
            &self.store.lock().unwrap_or_else(|e| e.into_inner()),
            home,
            who,
        )
    }

    /// Settings > Pilots, Export team: this profile's team file at `path`, named for the file, written whole through
    /// `<path>.part`. `home` is the profile's home folder, which no field may hold. Errors are the core's sentence.
    pub fn team_export(
        &self,
        path: &std::path::Path,
        home: &std::path::Path,
    ) -> Result<(), String> {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = match file.to_ascii_lowercase().ends_with(teamfile::EXTENSION) {
            true => &file[..file.len() - teamfile::EXTENSION.len()],
            false => &file,
        };
        let text = self
            .store
            .lock()
            .map_err(|_| TEAM_UNREACHABLE.to_string())?
            .team_export(name, Some(home))?;
        let part = path.with_file_name(format!("{file}.part"));
        let wrote = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, path));
        wrote.map_err(|_| {
            let _ = std::fs::remove_file(&part);
            TEAM_UNWRITTEN.to_string()
        })
    }

    /// Settings > Pilots, Import team: what importing the file at `path` would do, writing nothing. The file's size is
    /// checked before it is read, and a file that is not UTF-8 is not a team file.
    pub fn team_plan(
        &self,
        path: &std::path::Path,
        home: &std::path::Path,
    ) -> Result<Plan, String> {
        let not_a_team = |_| teamfile::say::NOT_A_TEAM.to_string();
        let mut open = std::fs::OpenOptions::new();
        open.read(true);
        // A named pipe opened for reading waits for a writer; opened without waiting, it is refused below.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut open, libc::O_NONBLOCK);
        let f = open.open(path).map_err(not_a_team)?;
        let meta = f.metadata().map_err(not_a_team)?;
        if !meta.is_file() {
            return Err(teamfile::say::NOT_A_TEAM.into());
        }
        if meta.len() > teamfile::MAX_BYTES as u64 {
            return Err(teamfile::say::TOO_BIG.into());
        }
        let file = teamfile::read(&team_text(f)?)?;
        self.store
            .lock()
            .map_err(|_| TEAM_UNREACHABLE.to_string())?
            .team_plan(&file, Some(home))
    }

    /// Import the plan the person confirmed, the same value the sheet showed: all of it or nothing.
    pub fn team_import(
        &self,
        plan: &Plan,
        home: &std::path::Path,
        person: &str,
    ) -> Result<Imported, String> {
        self.store
            .lock()
            .map_err(|_| TEAM_UNREACHABLE.to_string())?
            .team_import(plan, Some(home), person)
    }

    /// The "Own computer" Bot card's live screen (native/scenes `chat/bot_cards`): the newest frame
    /// of `who`'s current or latest computer run. `who` is a Pilot's slug or a thread id as text
    /// (a run id resolves to its thread); anything else is the idle frame — never an error and
    /// never a path outside the frames dir (`computer::plain_who`). `working` while a run of the
    /// thread is live; `png` the frame's real bytes, empty over `computer::MAX_FRAME_BYTES`; `at`
    /// the frame's time (ms).
    pub fn computer_frame(&self, who: &str) -> C<ComputerFrame> {
        let idle = ComputerFrame::default;
        if !crate::computer::plain_who(who) {
            return Ok(idle());
        }
        let thread = match who.parse::<i64>() {
            Ok(t) if t > 0 => t,
            _ => match sequence_core::runs::thread_id_from_run_id(who) {
                Some(t) => t,
                None => {
                    match crate::dm::dm_thread(&self.store.lock().unwrap(), &who.to_lowercase()) {
                        Some(t) => t,
                        None => return Ok(idle()),
                    }
                }
            },
        };
        let Some(live) = self.live.get() else {
            return Ok(idle());
        };
        let live_runs: Vec<String> = live
            .runs
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, t)| **t == thread)
            .map(|(r, _)| r.clone())
            .collect();
        let dir = crate::computer::frames_dir(&live.data);
        let runs = crate::computer::runs_of(&dir, thread);
        // A live run's newest frame; a run that started without one still shows the latest's.
        let pick = runs
            .iter()
            .filter(|(r, ..)| live_runs.contains(r))
            .max_by(|a, b| (a.2, &a.0).cmp(&(b.2, &b.0)))
            .or_else(|| runs.iter().max_by(|a, b| (a.2, &a.0).cmp(&(b.2, &b.0))));
        let Some((run, n, at)) = pick else {
            return Ok(ComputerFrame {
                working: !live_runs.is_empty(),
                ..ComputerFrame::default()
            });
        };
        Ok(ComputerFrame {
            working: !live_runs.is_empty(),
            png: crate::computer::frame_png(&dir, run, *n),
            at: *at,
        })
    }

    pub fn thread_unread(&self, thread_ids: Option<&[i64]>) -> C<Vec<Unread>> {
        let ids = thread_ids.map(<[i64]>::to_vec);
        self.reads(move |s| Ok(s.thread_unread(ids.as_deref())?))
    }

    pub fn thread_mark_seen(&self, thread_id: i64, message_id: Option<i64>) -> C<Unread> {
        self.store
            .lock()
            .unwrap()
            .thread_mark_seen(thread_id, message_id)
    }

    /// Mark as unread (the thread's right-click menu): its newest message that is news to the person is unread again.
    pub fn thread_mark_unread(&self, thread_id: i64) -> C<Unread> {
        self.store.lock().unwrap().thread_mark_unread(thread_id)
    }

    /// Unread @mentions per top-level thread, read on the UI's WAL connection for the sidebar.
    pub fn unread_mentions_by_thread(&self) -> C<std::collections::HashMap<i64, u32>> {
        self.reads(|s| Ok(s.unread_mentions_by_thread()?))
    }

    /// The "Takes initiative" Bot card (native/scenes `chat/bot_cards`): the pilot's newest run the store started on
    /// its own — its last reply and the threads it spawned — `None` when `slug` is no pilot or no run qualifies.
    /// Read only; nothing runs.
    pub fn pilot_morning(&self, slug: &str) -> C<Option<Morning>> {
        let slug = slug.to_string();
        self.reads(move |s| Ok(s.pilot_morning(&slug)?))
    }

    /// The composer's unsent text for `route` (1242), kept across a restart.
    pub fn draft_get(&self, route: &str) -> C<Option<String>> {
        let route = route.to_string();
        self.reads(move |s| Ok(s.draft(&route)?))
    }

    /// Keeps `text` as `route`'s draft (blank removes it); `thread://draft` when the route's draft came or went, so the
    /// sidebar redraws its pencil.
    pub fn draft_set(&self, route: &str, text: &str) -> C<()> {
        let moved = self.store.lock().unwrap().draft_set(route, text)?;
        if moved {
            self.events.emit(
                "thread://draft",
                serde_json::json!({ "route": route, "draft": !text.trim().is_empty() }),
            );
        }
        Ok(())
    }

    /// Every route with a kept draft (the sidebar's pencils).
    pub fn drafts_list(&self) -> C<Vec<String>> {
        self.reads(|s| Ok(s.draft_routes()?))
    }

    /// Puts the person's (`me`) `emoji` on message `message_id` or takes it back; true when it is on now. A reaction is
    /// an event on the thread, so it syncs like a message and never counts as unread.
    pub fn toggle_reaction(&self, thread_id: i64, message_id: i64, emoji: &str) -> C<bool> {
        Ok(self
            .store
            .lock()
            .unwrap()
            .toggle_reaction(thread_id, message_id, "me", emoji)?)
    }

    /// Each message's reactions in a thread, by message id, the person's own marked.
    pub fn thread_reactions(
        &self,
        thread_id: i64,
    ) -> C<std::collections::BTreeMap<i64, Vec<sequence_core::groupchat::Reaction>>> {
        Ok(self
            .store
            .lock()
            .unwrap()
            .thread_reactions(thread_id, "me")?)
    }

    /// Notes that the person's next line in the thread replies to message `reply_to` (the composer's quote).
    pub fn note_reply(&self, thread_id: i64, reply_to: i64) -> C<i64> {
        Ok(self
            .store
            .lock()
            .unwrap()
            .note_reply(thread_id, reply_to, "me")?)
    }

    /// Each reply line of a thread with the message it quotes (line id to quoted id).
    pub fn thread_replies(&self, thread_id: i64) -> C<std::collections::BTreeMap<i64, i64>> {
        Ok(self.store.lock().unwrap().thread_replies(thread_id)?)
    }

    /// The emoji the person reacted with lately, newest first (the picker's recent row).
    pub fn recent_reactions(&self, limit: usize) -> C<Vec<String>> {
        Ok(self.store.lock().unwrap().recent_reactions("me", limit)?)
    }

    /// A handoff's thread, opened from the channel's handoff row: its channel, who handed what to whom.
    pub fn handoff_thread(&self, thread_id: i64) -> C<Handoff> {
        self.store
            .lock()
            .unwrap()
            .handoff_thread(thread_id)?
            .ok_or_else(|| ApiError::not_found(format!("thread {thread_id} is not a handoff's")))
    }

    /// A handoff thread's lines, oldest first, each under its author (the Pilots' member ids, the person's).
    pub fn handoff_messages(&self, thread_id: i64) -> C<Vec<Said>> {
        self.handoff_thread(thread_id)?;
        Ok(self.store.lock().unwrap().transcript(thread_id, 4000)?)
    }

    /// The person's (`me`) post into a handoff's thread: nothing runs now; the peer reads it on its next turn in the
    /// channel and answers there and here.
    pub fn handoff_post(&self, thread_id: i64, text: &str) -> C<i64> {
        self.store
            .lock()
            .unwrap()
            .handoff_post(thread_id, "me", text)
    }

    pub fn thread_replies_summary(&self, message_ids: &[i64]) -> C<Vec<Replies>> {
        self.store
            .lock()
            .unwrap()
            .thread_replies_summary(message_ids)
    }

    pub fn goal_get(&self, thread_id: i64) -> C<Option<Goal>> {
        self.store.lock().unwrap().goal_get(thread_id)
    }

    pub fn goal_set(&self, thread_id: i64, title: &str, steps: Vec<GoalStep>) -> C<Goal> {
        self.store.lock().unwrap().goal_set(thread_id, title, steps)
    }

    pub fn goal_pause(&self, id: i64, paused: bool) -> C<Goal> {
        self.store.lock().unwrap().goal_pause(id, paused)
    }

    pub fn goal_stop(&self, id: i64) -> C<Goal> {
        self.store.lock().unwrap().goal_stop(id)
    }

    pub fn queue_list(&self, thread_id: i64) -> C<Vec<QueueItem>> {
        self.store.lock().unwrap().queue_list(thread_id)
    }

    pub fn queue_add(&self, thread_id: i64, text: &str) -> C<QueueItem> {
        self.store.lock().unwrap().queue_add(thread_id, text)
    }

    pub fn queue_edit(&self, id: i64, text: &str) -> C<QueueItem> {
        self.store.lock().unwrap().queue_edit(id, text)
    }

    pub fn queue_remove(&self, id: i64) -> C<bool> {
        self.store.lock().unwrap().queue_remove(id)
    }

    pub fn queue_reorder(&self, thread_id: i64, ids: &[i64]) -> C<Vec<QueueItem>> {
        self.store.lock().unwrap().queue_reorder(thread_id, ids)
    }

    pub fn queue_take_next(&self, thread_id: i64) -> C<Option<QueueItem>> {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        s.queue_take_next(thread_id)
    }

    /// A message sent while the thread's turn runs (T56, docs SHELL-API.md "queue_send"): queued; Steer also puts it
    /// first and stops the running turn, so the turn's end sends it at once; Auto also lets the Pilot go on after it,
    /// [`AUTO_TURNS`] turns at most, its own included.
    pub fn queue_send(&self, thread_id: i64, text: &str, verb: SendVerb) -> C<QueueItem> {
        let item = {
            let s = self.store.lock().unwrap();
            let item = s.queue_add(thread_id, text)?;
            if verb == SendVerb::Steer {
                let mut ids: Vec<i64> = s.queue_list(thread_id)?.iter().map(|q| q.id).collect();
                ids.retain(|i| *i != item.id);
                ids.insert(0, item.id);
                s.queue_reorder(thread_id, &ids)?;
            }
            if verb == SendVerb::Auto {
                s.set_kv(&auto_key(thread_id), &(AUTO_TURNS - 1).to_string())
                    .map_err(|e| ApiError::invalid(e.to_string()))?;
            }
            item
        };
        // Steer ends the turn only: its sub-threads keep working and report back.
        if verb == SendVerb::Steer {
            self.runs.stop_thread(thread_id);
        }
        Ok(item)
    }

    /// A queued message's Steer now or Auto pill (T56) on row `id`, which stays the row it is: who queued it and the run
    /// it was sent for go with it, so a lead's wake is never sent again as the person's own message. Steer puts it first
    /// and stops the running turn; Auto puts it first and lets the Pilot go on after it; Queue leaves it.
    pub fn queue_send_queued(&self, thread_id: i64, id: i64, verb: SendVerb) -> C<()> {
        {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let mut ids: Vec<i64> = s.queue_list(thread_id)?.iter().map(|q| q.id).collect();
            if !ids.contains(&id) {
                return Err(ApiError::conflict("That message was sent or removed."));
            }
            if verb == SendVerb::Queue {
                return Ok(());
            }
            ids.retain(|i| *i != id);
            ids.insert(0, id);
            s.queue_reorder(thread_id, &ids)?;
            if verb == SendVerb::Auto {
                s.set_kv(&auto_key(thread_id), &(AUTO_TURNS - 1).to_string())
                    .map_err(|e| ApiError::invalid(e.to_string()))?;
            }
        }
        if verb == SendVerb::Steer {
            self.runs.stop_thread(thread_id);
        }
        Ok(())
    }

    /// Send `text`, a message `who` queued (a part of the app, not the person: [`NextSend::who`]), as a held turn on the
    /// thread's agent and folder, as the app's own fix and wake turns start (`Live::send_turn_as`): its calls run,
    /// questions wait up to the hold and computer use is refused. An open chat calls it for such a queue head. `queued`
    /// or `started`; `None` with no live app.
    pub fn send_held(
        &self,
        thread_id: i64,
        text: String,
        who: String,
        origin: Option<sequence_core::approval::Origin>,
    ) -> Option<&'static str> {
        self.live
            .get()?
            .send_turn_as(thread_id, text, who, None, origin)
    }

    /// The turn ended (`last_reply` is its answer): what to send now. The queue's head first; else, after an Auto send,
    /// the continue prompt while turns are left and the reply did not end with [`AUTO_DONE`]. `None` while the thread
    /// still runs, and when there is nothing to send.
    pub fn queue_after_turn(&self, thread_id: i64, last_reply: &str) -> C<Option<NextSend>> {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((q, origin)) = s.queue_take_next_with_origin(thread_id)? {
            return Ok(Some(NextSend {
                text: q.text,
                auto: false,
                turn: 0,
                who: q.who,
                origin,
            }));
        }
        let left: u32 = s
            .kv(&auto_key(thread_id))
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let busy = s
            .thread(thread_id)?
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working));
        if left == 0 || busy {
            return Ok(None);
        }
        let done = last_reply
            .trim_end()
            .trim_end_matches('.')
            .ends_with(AUTO_DONE);
        let left = if done { 0 } else { left - 1 };
        s.set_kv(&auto_key(thread_id), &left.to_string())
            .map_err(|e| ApiError::invalid(e.to_string()))?;
        Ok((!done).then(|| NextSend {
            text: AUTO_CONTINUE.into(),
            auto: true,
            turn: AUTO_TURNS - left,
            who: None,
            origin: None,
        }))
    }

    /// The queue of a thread whose chat is closed, sent from here. Called as a turn
    /// starts (`run_agent` returns once it runs, not when it ends): it waits out that turn however long it takes, then
    /// sends the queue's head (or, during an Auto run, the continue prompt) as the next turn on the agent, mode, model
    /// and effort the last one ran with, and again until [`Self::queue_after_turn`] has nothing; at most
    /// [`QUEUE_UNATTENDED_MAX`] turns.
    ///
    /// `attached` says whether the chat that ran the turn is still open. That chat sends its own queue when the turn
    /// ends (its `end_turn`), so this leaves it [`SETTLE_TICKS`] to, and a turn the chat starts has a sender of its
    /// own: one sender stands per thread, the newest, and the one it replaced stops. A send refused before its turn
    /// began goes back to the head of the queue and the sending stops; nothing is dropped. A turn that does not run
    /// on this computer (one routed to a linked computer) is sent alone, never the rest after it at once. Returns how
    /// many turns it sent. A message another part of the app queued ([`NextSend::who`]) is sent held.
    #[allow(clippy::too_many_arguments)]
    pub async fn queue_send_unattended(
        &self,
        thread_id: i64,
        agent: String,
        mode: sequence_core::approval::Mode,
        model: Option<String>,
        effort: Option<String>,
        project: Option<String>,
        teammate: Option<String>,
        attached: impl Fn() -> bool + Send,
    ) -> C<u32> {
        self.queue_drain(
            thread_id, agent, mode, model, effort, project, teammate, false, attached,
        )
        .await
    }

    /// [`Self::queue_send_unattended`]; `held` sends every turn held (after a timed resume nobody may be at the computer),
    /// not only the ones the app queued.
    #[allow(clippy::too_many_arguments)]
    async fn queue_drain(
        &self,
        thread_id: i64,
        agent: String,
        mode: sequence_core::approval::Mode,
        model: Option<String>,
        effort: Option<String>,
        project: Option<String>,
        teammate: Option<String>,
        held: bool,
        attached: impl Fn() -> bool + Send,
    ) -> C<u32> {
        let me = Sender::claim(self, thread_id);
        let mut sent = 0;
        loop {
            // The turn runs: its end, however long it takes (an approval it waits on included).
            while self.thread_busy(thread_id)? {
                if !me.stands() {
                    return Ok(sent);
                }
                tokio::time::sleep(SETTLE_TICK).await;
            }
            // Ended. While the chat that ran it is open, that chat sends the next.
            let mut ticks = 0;
            while attached() {
                ticks += 1;
                if ticks > SETTLE_TICKS || !me.stands() {
                    return Ok(sent);
                }
                tokio::time::sleep(SETTLE_TICK).await;
            }
            if !me.stands() {
                return Ok(sent);
            }
            // Something else started a turn meanwhile: wait that one out too.
            if self.thread_busy(thread_id)? {
                continue;
            }
            if sent == QUEUE_UNATTENDED_MAX {
                return Ok(sent);
            }
            let (reply, before) = {
                let s = self.store.lock().unwrap();
                let reply = s.last_reply(thread_id).ok().flatten().unwrap_or_default();
                let before = s
                    .messages(thread_id, 0, 1)
                    .ok()
                    .and_then(|m| m.last().map(|m| m.id))
                    .unwrap_or(0);
                (reply, before)
            };
            let Some(next) = self.queue_after_turn(thread_id, &reply)? else {
                return Ok(sent);
            };
            // Nobody reads this turn's events as they come; its rows are stored, as every turn's are.
            let quiet: crate::Emit = Arc::new(|_| false);
            // A message the app queued goes as who queued it, for the run it was sent for: a friend's lead's wake stays
            // a friend's.
            let sent_for = next.who.clone().map(|w| (w, next.origin.clone()));
            let ran = self
                .run_agent_as(
                    thread_id,
                    next.text.clone(),
                    agent.clone(),
                    mode,
                    model.clone(),
                    effort.clone(),
                    project.clone(),
                    (held || next.who.is_some()).then_some(true),
                    None,
                    teammate.clone(),
                    quiet,
                    None,
                    sent_for,
                    None,
                    &[],
                    None,
                )
                .await;
            if let Err(why) = ran {
                if self.unsent(thread_id, &next, before, &why) {
                    continue;
                }
                return Err(ApiError::invalid(why));
            }
            sent += 1;
            if !self.thread_busy(thread_id)? {
                return Ok(sent);
            }
        }
    }

    /// Running, waiting on a question, or queued for a slot.
    fn thread_busy(&self, thread_id: i64) -> C<bool> {
        Ok(self
            .store
            .lock()
            .unwrap()
            .thread(thread_id)?
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)))
    }

    /// A send that failed (gap 5). Refused before its turn began, it stored nothing: the message goes back to the head
    /// of the queue, as it was, with its mode. Once its prompt is stored, the thread shows the failure under it. An Auto
    /// run stops. An app-queued message refused for good (a friend's lead's wake whose folder is not known, one for a
    /// thread on a linked computer, or a wake with no record of whose lead it was) can never pass: it is dropped with
    /// [`WAKE_DROPPED`] in the thread, so it never blocks the owner's messages behind it. `true` when it was dropped.
    fn unsent(&self, thread_id: i64, next: &NextSend, before: i64, why: &str) -> bool {
        if next.auto {
            let _ = self.auto_stop(thread_id);
            return false;
        }
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        // The mode the row was queued in, moved to the thread's next turn when it was taken: back with the row, never
        // left for the owner's next turn.
        let mode = s.take_next_mode(thread_id);
        let stored = s.messages(thread_id, before, 1_000).map_or(true, |m| {
            m.iter().any(|m| m.id > before && m.role == "user")
        });
        if stored {
            return false;
        }
        let for_good = [
            crate::turn::FRIEND_FOLDER_UNKNOWN,
            crate::turn::FRIEND_STAYS_HERE,
        ]
        .contains(&why);
        if next.who.is_some() && for_good {
            let _ = s.add_message(thread_id, "system", "system", WAKE_DROPPED);
            return true;
        }
        // Back as what it was: an app-queued message keeps who queued it and the run it was sent for, never becoming
        // the owner's own message that the next send runs on the owner's seat.
        let item = match &next.who {
            Some(w) => s.queue_add_in(thread_id, &next.text, Some(w), mode, next.origin.as_ref()),
            None => s.queue_add_in(thread_id, &next.text, None, mode, None),
        };
        if let Ok(item) = item {
            let mut ids: Vec<i64> = s
                .queue_list(thread_id)
                .map(|l| l.iter().map(|q| q.id).filter(|i| *i != item.id).collect())
                .unwrap_or_default();
            ids.insert(0, item.id);
            let _ = s.queue_reorder(thread_id, &ids);
        }
        false
    }

    /// Ends an Auto run of turns (the person's Stop): no more continue prompts.
    pub fn auto_stop(&self, thread_id: i64) -> C<()> {
        self.store
            .lock()
            .unwrap()
            .set_kv(&auto_key(thread_id), "0")
            .map_err(|e| ApiError::invalid(e.to_string()))
    }

    pub fn turn_aside(&self, thread_id: i64, prompt: &str) -> C<Aside> {
        self.store.lock().unwrap().turn_aside(thread_id, prompt)
    }

    /// The composer's slash menu, `/btw` first.
    pub fn slash_commands() -> &'static [SlashCommand] {
        slash::COMMANDS
    }

    /// The command the text is, or none when it is not a registered one.
    pub fn slash_parse(text: &str) -> C<Option<Slash>> {
        slash::parse(text).transpose()
    }

    pub fn turn_retry(&self, thread_id: i64) -> C<Retry> {
        self.store.lock().unwrap().turn_retry(thread_id)
    }

    pub fn turn_resume_at(&self, thread_id: i64, at: Option<i64>) -> C<TurnNext> {
        let out = self.store.lock().unwrap().turn_resume_at(thread_id, at)?;
        if at.is_some() {
            if let Some(live) = self.live.get() {
                live.resume_wake.notify_one();
            }
        }
        Ok(out)
    }

    pub fn turn_switch_model(
        &self,
        thread_id: i64,
        provider: &str,
        model: &str,
        effort: Option<&str>,
    ) -> C<TurnNext> {
        self.store
            .lock()
            .unwrap()
            .turn_switch_model(thread_id, provider, model, effort)
    }

    pub fn turn_clear_model(&self, thread_id: i64, provider: &str) -> C<TurnNext> {
        self.store
            .lock()
            .unwrap()
            .turn_clear_model(thread_id, provider)
    }

    pub fn turn_next_get(&self, thread_id: i64) -> C<TurnNext> {
        self.store.lock().unwrap().turn_next_get(thread_id)
    }

    pub fn turns_due(&self, now: i64) -> C<Vec<Retry>> {
        self.store.lock().unwrap().turns_due(now)
    }

    /// One pass of the services tick (114): every timed resume due at `now` starts as an unattended
    /// send does — its stored prompt on its own agent, model and effort, the thread's folder, the
    /// chat's permission mode, nobody reading the events live, seated held (nobody may be at the computer: its calls run
    /// and computer use is refused) — then its queue goes on the way a closed chat's does, held too. A thread still running, stopped, archived or gone gives nothing (the
    /// store's `turns_due` rules). Returns how many turns it started.
    pub async fn resume_due(&self, now: i64) -> C<u32> {
        let mut sent = 0;
        let due = self
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .due_threads(now)?;
        for id in due {
            let Ok(start) = self.runs.reserve_start(id) else {
                continue;
            };
            let (r, project, effort, resume) = {
                let s = self.store.lock().unwrap();
                let Some(r) = s.claim_due_turn(id, now)? else {
                    continue;
                };
                (
                    r,
                    s.thread(id)?.and_then(|t| t.project),
                    s.turn_next_get(id)?.effort,
                    TimedResume {
                        reply_mark: s
                            .kv(&sequence_core::store::placed_run_key(id))?
                            .filter(|v| v.starts_with(crate::peers::commands::REPLY_MARK)),
                    },
                )
            };
            let quiet: crate::Emit = Arc::new(|_| false);
            let mode = self.hub.mode();
            // It goes on with the run the limit ended, a placed one too ([`Api::run_agent_as`]).
            if self
                .run_agent_as(
                    r.thread_id,
                    r.prompt,
                    r.agent.clone(),
                    mode,
                    r.model.clone(),
                    effort.clone(),
                    project.clone(),
                    Some(true),
                    None,
                    None,
                    quiet,
                    Some(resume),
                    None,
                    None,
                    &r.mentions,
                    None,
                )
                .await
                .is_err()
            {
                continue;
            }
            drop(start);
            sent += 1;
            // Nobody watches: its queue goes when the turn ends, as for a chat that is closed (gap 5).
            let _ = self
                .queue_drain(
                    r.thread_id,
                    r.agent,
                    mode,
                    r.model,
                    effort,
                    project,
                    None,
                    true,
                    || false,
                )
                .await;
        }
        Ok(sent)
    }

    /// The repo and files each live run touches (`places_list`, ticket 465): edits are kept about
    /// 8 h, reads about 2 h.
    pub fn places_list(&self) -> C<Vec<sequence_core::places::RunPlace>> {
        self.store
            .lock()
            .unwrap()
            .places_list(crate::routines::now_ms())
    }

    /// Read the pilots' live status and send `pilots://status` when it changed: after a run event, a pilots
    /// change, or on a tick.
    pub fn pilots_refresh(&self) -> C<()> {
        let now = self.pilots_status()?;
        if let Some(list) = PILOTS.lock().unwrap().step(now) {
            let _ = self.events.send("pilots://status", &list);
        }
        Ok(())
    }

    /// Tell the shell what each chat write changed, through the Api's events (set once, where the shell builds the Api):
    /// the pilots' status read again, or the change itself on its event (`thread://unread`, `goal://changed`,
    /// `queue://changed`).
    pub fn watch_chat_changes(self: &Arc<Self>) {
        let api = Arc::downgrade(self);
        self.store
            .lock()
            .unwrap()
            .set_change_hook(move |change: &Change| {
                let Some(api) = api.upgrade() else {
                    return;
                };
                match change {
                    // The writer still holds the store: read it again once the write is done.
                    Change::Pilots => {
                        crate::rt::spawn_blocking(move || api.pilots_refresh());
                    }
                    other => {
                        let _ = api.events.send(other.event(), other);
                        // The writer is held here: tell a running read owner, never start one.
                        if let Some(reads) = api.store_reads_if_started() {
                            reads.changed();
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::Store;
    use std::path::PathBuf;

    /// A file that grew past the limit after it was sized is cut by the read, maybe inside a character: still too big.
    #[test]
    fn a_read_past_the_limit_is_too_big_even_cut_inside_a_character() {
        let mut bytes = vec![b'a'; teamfile::MAX_BYTES];
        bytes.extend("\u{e9}".as_bytes());
        assert_eq!(
            team_text(&bytes[..]),
            Err(teamfile::say::TOO_BIG.to_string())
        );
        assert_eq!(team_text(&b"{}"[..]), Ok("{}".to_string()), "control");
    }

    #[derive(Default)]
    struct Heard(Mutex<Vec<(String, Value)>>);

    impl crate::Events for Heard {
        fn emit(&self, topic: &str, payload: Value) {
            self.0.lock().unwrap().push((topic.into(), payload));
        }
    }

    fn api(heard: Arc<Heard>) -> Arc<Api> {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        Arc::new(Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: heard,
            live: Default::default(),
        })
    }

    /// Gap 5, review: a queued message whose unattended send is refused before its turn begins (here the thread is
    /// pinned to a computer that is no longer linked) goes back to the head of the queue. It was taken and lost.
    #[tokio::test]
    async fn a_refused_unattended_send_puts_the_message_back_first() {
        let api = api(Arc::default());
        let id = {
            let s = api.store.lock().unwrap();
            let id = s.create_thread("Queue", "claude", None).unwrap();
            s.queue_add(id, "then the docs").unwrap();
            s.queue_add(id, "and the tests").unwrap();
            s.set_kv(&format!("run_on:{id}"), "gone").unwrap();
            id
        };
        let r = api
            .queue_send_unattended(
                id,
                "claude".into(),
                Mode::Ask,
                None,
                None,
                None,
                None,
                || false,
            )
            .await;
        assert!(r.is_err(), "the pinned computer is gone: {r:?}");
        let s = api.store.lock().unwrap();
        let q: Vec<String> = s
            .queue_list(id)
            .unwrap()
            .into_iter()
            .map(|q| q.text)
            .collect();
        assert_eq!(
            q,
            ["then the docs", "and the tests"],
            "nothing is dropped, and the order holds"
        );
        assert!(
            s.messages(id, 0, 50)
                .unwrap()
                .iter()
                .all(|m| m.role != "user"),
            "and nothing was sent"
        );
    }

    /// Gap 5, review: one unattended sender stands per thread, the newest, so two never send the same queue at once.
    #[test]
    fn a_newer_unattended_sender_replaces_the_one_before_on_its_thread_only() {
        let (a, b) = (api(Arc::default()), api(Arc::default()));
        let first = Sender::claim(&a, 7);
        let other = Sender::claim(&b, 7);
        let second = Sender::claim(&a, 7);
        assert!(!first.stands(), "the newer claim on the thread replaces it");
        assert!(
            second.stands() && other.stands(),
            "another store's thread 7 is its own"
        );
        drop(first);
        assert!(
            second.stands(),
            "the replaced claim going does not give the thread up"
        );
        drop(second);
        let a_store = Arc::downgrade(&a.store);
        assert!(
            !SENDERS
                .lock()
                .unwrap()
                .iter()
                .any(|(w, t, _)| w.ptr_eq(&a_store) && *t == 7),
            "the last claim gone frees it"
        );
    }

    /// A PR watch's follow-up whose watch was turned off, or whose request merged or closed, is dropped when its turn
    /// comes, and the next message goes instead; one for a request still watched and open goes.
    #[test]
    fn a_pr_watch_follow_up_whose_watch_ended_is_dropped_when_its_turn_comes() {
        let api = api(Arc::new(Heard::default()));
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        let queue = |text: &str, who: Option<&str>| {
            api.store
                .lock()
                .unwrap()
                .queue_add_as(t, text, who)
                .unwrap();
        };
        let next = || api.queue_after_turn(t, "").unwrap().map(|n| n.text);
        queue("Fix the failing check.", Some(crate::pr_watch::WHO));
        queue("Then the docs.", None);
        assert_eq!(next().as_deref(), Some("Then the docs."), "no watch");
        {
            let s = api.store.lock().unwrap();
            s.set_kv(&format!("thread.pr_watch.{t}"), "{}").unwrap();
            s.set_session_pr(t, "https://github.com/acme/shop/pull/9")
                .unwrap();
            s.set_session_pr_state(t, Some("merged")).unwrap();
        }
        queue("Fix the failing check.", Some(crate::pr_watch::WHO));
        assert_eq!(next(), None, "the request merged");
        queue("Fix the failing check.", Some(crate::pr_watch::WHO));
        queue("Keep this message.", None);
        assert_eq!(
            api.queue_take_next(t).unwrap().unwrap().text,
            "Keep this message."
        );
        api.store
            .lock()
            .unwrap()
            .set_session_pr_state(t, Some("open"))
            .unwrap();
        queue("Fix the failing check.", Some(crate::pr_watch::WHO));
        assert_eq!(next().as_deref(), Some("Fix the failing check."));
    }

    /// T56: Steer puts its text first (and stops the turn), Queue sends after what is queued, Auto goes on by itself
    /// until the reply says DONE or [`AUTO_TURNS`] turns ran, and Stop ends it.
    #[test]
    fn steer_queue_and_auto_each_send_as_they_say() {
        let api = api(Arc::new(Heard::default()));
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        api.queue_send(t, "then the docs", SendVerb::Queue).unwrap();
        api.queue_send(t, "use the v2 API instead", SendVerb::Steer)
            .unwrap();
        let next = |r: &str| {
            api.queue_after_turn(t, r)
                .unwrap()
                .map(|n| (n.text, n.auto))
        };
        assert_eq!(
            next(""),
            Some(("use the v2 API instead".into(), false)),
            "steer goes first"
        );
        assert_eq!(
            next(""),
            Some(("then the docs".into(), false)),
            "queue after"
        );
        assert_eq!(next(""), None, "nothing more without Auto");
        // Auto: its own turn, then continue prompts while the fake keeps asking for more, five turns in all.
        api.queue_send(t, "build the page", SendVerb::Auto).unwrap();
        assert_eq!(next(""), Some(("build the page".into(), false)));
        let mut turns = 1;
        while let Some((text, auto)) = next("Next I will add the tests. Shall I go on?") {
            assert!(auto && text == AUTO_CONTINUE);
            turns += 1;
        }
        assert_eq!(turns, AUTO_TURNS, "capped");
        // A reply that says DONE ends it at once; so does Stop.
        api.queue_send(t, "fix the header", SendVerb::Auto).unwrap();
        assert!(next("").is_some());
        assert!(next("first step done, next the footer").is_some_and(|n| n.1));
        assert_eq!(next("All of it works. DONE"), None, "two turns, then done");
        api.queue_send(t, "fix the footer", SendVerb::Auto).unwrap();
        assert!(next("").is_some());
        api.auto_stop(t).unwrap();
        assert_eq!(next("more to do"), None, "stopped");
    }

    /// Steering a Pilot stops its turn only. The sub-threads it started keep working and report back;
    /// before, Steer was the person's Stop and ended them all at once.
    #[test]
    fn steer_stops_the_turn_and_leaves_its_sub_threads_running() {
        let dir = std::env::temp_dir().join(format!("seq-steer-kids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let api = api(Arc::default());
        let live = crate::live::Live::new_in(
            api.store.clone(),
            api.hub.clone(),
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        assert!(api.live.set(live.clone()).is_ok());
        let (lead, side) = {
            let s = api.store.lock().unwrap();
            let lead = s.create_thread("Lead", "claude", None).unwrap();
            (lead, s.create_thread("Side", "claude", Some(lead)).unwrap())
        };
        let (turn_tx, mut turn_rx) = tokio::sync::oneshot::channel();
        api.runs.register("turn", lead, turn_tx);
        let (side_tx, mut side_rx) = tokio::sync::oneshot::channel();
        assert!(live.children.register(side, lead, side_tx));
        api.queue_send(lead, "use the v2 API instead", SendVerb::Steer)
            .unwrap();
        assert!(turn_rx.try_recv().is_ok(), "the turn is stopped");
        assert!(side_rx.try_recv().is_err(), "the sub-thread keeps running");
        api.stop_agent(lead, None);
        assert!(
            side_rx.try_recv().is_ok(),
            "the person's Stop still ends it"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_queue_runs_on_the_store_and_each_write_tells_the_shell() {
        let heard = Arc::new(Heard::default());
        let api = api(heard.clone());
        api.watch_chat_changes();
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("Chat", "claude", None)
            .unwrap();
        let first = api.queue_add(t, "then the tests").unwrap();
        api.queue_add(t, "then the docs").unwrap();
        assert_eq!(
            api.queue_list(t)
                .unwrap()
                .iter()
                .map(|q| q.text.as_str())
                .collect::<Vec<_>>(),
            ["then the tests", "then the docs"]
        );
        assert!(api.queue_remove(first.id).unwrap());
        assert_eq!(api.queue_add(t, "  ").unwrap_err().code, "invalid");
        let topics: Vec<(String, Value)> = heard.0.lock().unwrap().clone();
        assert_eq!(topics.len(), 3, "{topics:?}");
        assert!(topics
            .iter()
            .all(|(n, v)| n == "queue://changed" && v["thread_id"] == t));
    }

    /// With the fake CLI, a Pilot's handoff makes its exchange a thread under the channel, which the Api
    /// opens from the handoff row and lists; the person's post there reaches the peer on its next turn; the reporter
    /// rule is unchanged (worker answers the reporter, then the reporter's one report).
    #[tokio::test]
    async fn a_handoff_thread_opens_lists_and_takes_the_persons_post_for_the_peer() {
        use sequence_core::teammates::Teammate;
        let api = api(Arc::new(Heard::default()));
        let t = {
            let s = api.store.lock().unwrap();
            for (id, name) in [("ux", "UX King"), ("xa", "X Assistant")] {
                let m: Teammate = serde_json::from_value(
                    serde_json::json!({ "id": id, "name": name, "agent": "claude" }),
                )
                .unwrap();
                s.put_teammate(&m).unwrap();
            }
            let t = s.create_thread("sequence-nova", "claude", None).unwrap();
            s.add_thread_person(t, "me", "Rae").unwrap();
            s.add_thread_teammate(t, "ux", "me").unwrap();
            s.add_thread_teammate(t, "xa", "me").unwrap();
            t
        };
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let spec = |m: &Teammate, prompt: &str| {
            let said = match m.id.as_str() {
                "ux" if prompt.contains("You report:") => "Report: merged, exe in dist/.",
                "ux" => "@X Assistant merge to main and post the paths.",
                // The worker says back what the person told it, so the test can see it arrived.
                _ if prompt.contains("Base it on main") => "Merged on main, as Rae asked.",
                _ => "Merged. Which base for the exe?",
            };
            sequence_core::AgentSpec::for_cli("claude", fake.clone(), said)
        };
        let r = crate::team::group_turn_in(&api.store, t, "me", "@UX King ship it", spec)
            .await
            .unwrap();
        assert_eq!(
            r.iter()
                .map(|x| (x.member_id.as_str(), x.asked_by.as_deref(), x.report))
                .collect::<Vec<_>>(),
            [
                ("mate:ux", None, false),
                ("mate:xa", Some("mate:ux"), false),
                ("mate:ux", None, true)
            ],
            "the reporter rule is unchanged"
        );
        let row = api
            .thread_messages(t, None, None)
            .unwrap()
            .into_iter()
            .find(|m| m.kind == "handoff")
            .expect("the handoff row");
        let child = crate::json_from_str::<Value>(&row.body).unwrap()["thread"]
            .as_i64()
            .expect("the row names the handoff's thread");
        let h = api.handoff_thread(child).unwrap();
        assert_eq!(
            (h.parent_id, h.from.as_str(), h.to.as_str()),
            (t, "mate:ux", "mate:xa")
        );
        assert_eq!(api.handoff_thread(t).unwrap_err().code, "not_found");
        let lines = |api: &Api| -> Vec<String> {
            api.handoff_messages(child)
                .unwrap()
                .into_iter()
                .map(|m| m.author.unwrap_or_default())
                .collect()
        };
        assert_eq!(lines(&api), ["mate:ux", "mate:xa"], "the brief, the answer");
        assert_eq!(api.handoff_post(child, " ").unwrap_err().code, "invalid");
        assert_eq!(api.handoff_post(t, "x").unwrap_err().code, "not_found");
        api.handoff_post(child, "Base it on main, not next.")
            .unwrap();
        assert_eq!(
            lines(&api),
            ["mate:ux", "mate:xa", "me"],
            "posted, nothing ran"
        );
        let r = crate::team::group_turn_in(&api.store, t, "me", "@X Assistant status?", spec)
            .await
            .unwrap();
        assert!(
            r[0].prompt.contains("Base it on main, not next.")
                && r[0].body.contains("as Rae asked"),
            "the post reached the peer: {r:?}"
        );
        assert_eq!(lines(&api), ["mate:ux", "mate:xa", "me", "mate:xa"]);
    }

    #[test]
    fn slash_commands_parse_through_the_api() {
        assert_eq!(Api::slash_commands()[0].name, "btw");
        assert!(matches!(
            Api::slash_parse("/btw what does it cost?").unwrap(),
            Some(Slash::Btw { .. })
        ));
        assert_eq!(Api::slash_parse("hello").unwrap(), None);
        assert_eq!(Api::slash_parse("/btw").unwrap_err().code, "invalid");
    }

    #[test]
    fn a_pilots_refresh_sends_the_status_only_when_it_changed() {
        let heard = Arc::new(Heard::default());
        let api = api(heard.clone());
        api.pilots_refresh().unwrap();
        api.pilots_refresh().unwrap();
        let sent: Vec<String> = heard
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        assert!(sent.len() <= 1, "{sent:?}");
        assert!(sent.iter().all(|n| n == "pilots://status"));
    }

    #[test]
    fn pilot_missing_connectors_and_real_time_grant_through_api() {
        let heard = Arc::new(Heard::default());
        let api = api(heard);
        let report = api
            .team_pack_install("founder-gtm".into(), None, "Me")
            .unwrap();
        assert!(report.imported_pilots.contains(&"inbox".to_string()));

        let missing = api.pilot_missing_connectors("inbox".into()).unwrap();
        assert!(missing.iter().any(|m| m.slug == "gmail"));

        let gmail = sequence_core::connectors::validate(
            &sequence_core::connectors::Draft {
                name: "Gmail".into(),
                kind: sequence_core::connectors::Kind::Stdio,
                command: "npx".into(),
                args: vec!["-y".into(), "@gongrzhe/server-gmail-autoauth-mcp".into()],
                url: String::new(),
            },
            &[],
            &[],
        )
        .unwrap();
        api.store.lock().unwrap().put_connector(&gmail).unwrap();

        let granted = api
            .pilot_grant_connector(
                "inbox".into(),
                gmail.id.clone(),
                vec![
                    sequence_core::connectors::Scope::Read,
                    sequence_core::connectors::Scope::Draft,
                ],
            )
            .unwrap();
        assert_eq!(granted.teammates.get("inbox"), Some(&true));
        assert!(!granted.never_ask_sends);

        let after = api.pilot_missing_connectors("inbox".into()).unwrap();
        assert!(after.iter().all(|m| m.slug != "gmail"));
    }
}
