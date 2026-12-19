//! Memory dreams while the app is open, on a routine the person can see and turn off easily.
//! A dream is the core's rule pass, then one short session on a cheap model of a connected agent
//! (`sequence_core::naming::cheap_model`) that names the notes saying the same thing and the ones about a finished
//! task. With no cheap model connected only the rules run. The session is the one a chat is named in: an empty folder,
//! every tool request denied.
use crate::live::Live;
use crate::{Api, R};
use seq_providers::AccountEnv;
use sequence_core::memlayers::Dream;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long the model may read the notes before the dream keeps what the rules did.
pub const DREAM_WAIT: Duration = Duration::from_secs(90);
const CHECK_EVERY: Duration = Duration::from_secs(600);
/// The app starts, opens its window and settles before the first check.
const START_AFTER: Duration = Duration::from_secs(120);
static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The one dream in flight; dropping it lets the next one start.
struct Running;

impl Running {
    fn take() -> Option<Running> {
        (!RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst)).then_some(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
/// The person whose notes the app's own dream tidies.
const ME: &str = "me";

/// The cheap model a dream asks: the agent, the model's label, its program and account, and the flags it starts with.
pub struct Cheap {
    pub(crate) live: Option<Arc<Live>>,
    pub agent: String,
    pub label: String,
    pub program: PathBuf,
    pub account: AccountEnv,
    pub args: Vec<String>,
}

/// One dream of `by`'s notes at `at`: the rules, then `cheap` when there is one and a note changed since it last
/// read them. A model that fails, says nothing in `wait` or asks to forget too much leaves the rules' dream as it is.
pub async fn dream(
    store: &Mutex<Store>,
    by: &str,
    at: i64,
    cheap: Option<Cheap>,
    wait: Duration,
) -> R<Dream> {
    let (ruled, ask) = {
        let s = store.lock().unwrap();
        let ruled = s.mem_dream(by, at, false)?;
        let ask = match cheap {
            Some(_) => s.mem_dream_ask(by)?,
            None => None,
        };
        (ruled, ask)
    };
    let (Some(c), Some(ask)) = (cheap, ask) else {
        return Ok(ruled);
    };
    let raw = {
        let _active = crate::live::ACTIVE.begin(&c.agent);
        crate::naming::ask_on(
            c.live.as_deref(),
            c.program,
            c.account,
            c.args,
            &ask.prompt,
            wait,
        )
        .await
    };
    let Some(raw) = raw else {
        return Ok(ruled);
    };
    let s = store.lock().unwrap();
    match s.mem_dream_model(by, at, ruled.id, &ask, &c.label, &raw) {
        Ok(d) if d.id != 0 => Ok(d),
        Ok(_) => Ok(ruled),
        Err(why) => {
            eprintln!("dream: {why}");
            Ok(ruled)
        }
    }
}

impl Live {
    /// The cheap model of an agent this person uses: one with an account first, else any installed one.
    pub(crate) fn cheap(&self) -> Option<Cheap> {
        let installed: Vec<_> = self.run_agents();
        let used: Vec<String> = self
            .api()
            .and_then(|a| a.accounts_list().ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| !p.accounts.is_empty())
            .map(|p| p.provider)
            .filter(|p| installed.contains(p))
            .collect();
        let models = Api::list_models();
        let listed = |agent: &str| -> Vec<String> {
            models
                .provider(agent)
                .map(|p| p.models.iter().map(|m| m.id.clone()).collect())
                .unwrap_or_default()
        };
        let pick = |from: &[String]| sequence_core::naming::cheap_model(from, &listed);
        let (agent, model, effort) = pick(&used).or_else(|| pick(&installed))?;
        let row = sequence_core::providers::registry().provider(&agent)?;
        Some(Cheap {
            live: Some(self.me.upgrade()?),
            label: row.model_label(&model),
            args: row.args(&model, effort),
            program: self.program_for(&agent)?,
            account: self.account_for(0, &agent),
            agent,
        })
    }

    /// Dream now for `by`, one dream at a time, and tell the Memory page it ran.
    pub async fn dream_now(&self, by: &str) -> R<Dream> {
        let _one = Running::take().ok_or("A dream is already running.")?;
        let at = crate::routines::now_ms();
        let d = dream(&self.store, by, at, self.cheap(), DREAM_WAIT).await?;
        self.store.lock().unwrap().mem_dream_ran(at)?;
        self.events.emit(
            sequence_core::memapi::EVENT,
            serde_json::json!({ "dream": d.id }),
        );
        Ok(d)
    }
}

pub(crate) const IDLE_BUDGET: usize = 24_000;

pub(crate) fn idle_percent() -> u8 {
    std::env::var("SEQUENCE_IDLE_COMPACT_PERCENT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(75)
}

/// The pump and settlement have drained and the run has released its slot.
/// Only the database path crosses into the worker, never the foreground lock.
pub(crate) fn compact_after_turn(store: &Mutex<Store>, thread_id: i64) {
    let Some(path) = store.lock().ok().and_then(|s| s.db_path()) else {
        return;
    };
    let percent = idle_percent();
    tokio::task::spawn_blocking(move || {
        if let Err(err) =
            Store::compact_idle_file(std::path::Path::new(&path), thread_id, IDLE_BUDGET, percent)
        {
            eprintln!("idle compaction: {err}");
        }
    });
}

/// One check of the schedule at `at`: the dream that was due, dreamed now. `None` while a turn runs, while dreams
/// are off (Settings, Routines) or before the next one is due.
pub async fn due(live: &Live, at: i64) -> R<Option<Dream>> {
    if crate::live::ACTIVE.any() || !live.store.lock().unwrap().mem_dream_claim(at)? {
        return Ok(None);
    }
    live.dream_now(ME).await.map(Some)
}

/// Dream when one is due (on and daily until the person says otherwise), checked two minutes after the app starts
/// and every ten minutes from then.
pub fn start(live: Arc<Live>) {
    crate::rt::spawn(async move {
        tokio::time::sleep(START_AFTER).await;
        let mut every = tokio::time::interval(CHECK_EVERY);
        loop {
            every.tick().await;
            if let Err(why) = due(&live, crate::routines::now_ms()).await {
                eprintln!("dream: {why}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::memlayers::{Layer, MemOpts, Place, Who};

    const DAY: i64 = 86_400_000;

    #[tokio::test]
    async fn brain_v2_settled_thread_prepares_a_brief_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("idle.db");
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("idle", "claude", None).unwrap();
        s.add_message(t, "user", "text", "review build").unwrap();
        s.add_message(t, "agent", "text", "reviewed").unwrap();
        s.set_status(t, "done").unwrap();
        s.set_kv(&format!("thread.context.{t}"), "100/100").unwrap();
        let store = Mutex::new(s);
        compact_after_turn(&store, t);
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(brief) = store.lock().unwrap().cached_history(t, 24_000).unwrap() {
                    assert!(brief.contains("review build"));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        drop(store);
        let s = Store::open(&path).unwrap();
        assert!(s.cached_history(t, 24_000).unwrap().is_some());
        s.discard_thread(t).unwrap();
        assert!(s.cached_history(t, 24_000).unwrap().is_none());
    }

    fn fake_claude() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    }

    fn cheap(program: PathBuf) -> Option<Cheap> {
        Some(Cheap {
            live: None,
            agent: "claude".into(),
            label: "Haiku 5.5".into(),
            program,
            account: AccountEnv {
                provider: "claude".into(),
                ..AccountEnv::default()
            },
            args: vec![],
        })
    }

    fn notes(s: &Store) -> Vec<String> {
        let v = sequence_core::memapi::call(s, "memory_notes", &serde_json::json!({ "by": "ann" }))
            .unwrap();
        v.as_array()
            .unwrap()
            .iter()
            .map(|n| n["text"].as_str().unwrap().to_string())
            .collect()
    }

    /// The fake Claude answers a dream the way a careful model would: notes with the same words in another order are
    /// the same, a run's note that says "one-off" is done. The dream forgets those and only those, names the model,
    /// and is undone whole.
    #[tokio::test]
    async fn a_dream_asks_a_cheap_model_and_forgets_what_it_names() {
        let store = Mutex::new(Store::memory_db().unwrap());
        {
            let s = store.lock().unwrap();
            let ann = Who::Person("ann".into());
            let typed = MemOpts::default();
            let run = MemOpts {
                source: "run:r1".into(),
                ..MemOpts::default()
            };
            for (text, o) in [
                ("Deploys go out on Friday from the release branch", &typed),
                ("From the release branch, deploys go out on Friday", &typed),
                ("One-off: renamed the login test for ticket 12", &run),
                ("Ann drinks tea", &typed),
                ("The staging database is reset every night", &run),
                ("Reviews need two approvals", &typed),
                ("The office is closed on Mondays", &typed),
                ("Invoices are sent on the first of the month", &typed),
            ] {
                s.mem_remember(&ann, &Place::default(), Layer::Person, text, o)
                    .unwrap();
            }
        }
        let d = dream(
            &store,
            "ann",
            1_800_000_000_000,
            cheap(fake_claude()),
            DREAM_WAIT,
        )
        .await
        .unwrap();
        assert_eq!(
            (d.same_meaning, d.finished, d.model.as_deref()),
            (1, 1, Some("Haiku 5.5")),
            "{d:?}"
        );
        let left = notes(&store.lock().unwrap());
        assert_eq!(left.len(), 6, "{left:?}");
        assert!(left.contains(&"Deploys go out on Friday from the release branch".to_string()));
        assert!(!left.iter().any(|t| t.starts_with("One-off")), "{left:?}");
        let s = store.lock().unwrap();
        s.mem_dream_undo("ann", d.id).unwrap();
        assert_eq!(notes(&s).len(), 8);
    }

    /// The schedule's own check (a routine the person can see and turn off easily): a due dream runs once,
    /// is not due again until its day is out, and with the switch off no dream runs however long it has been.
    #[tokio::test]
    async fn the_scheduled_check_dreams_when_due_and_never_while_off() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let live = Live::new_in(
            store.clone(),
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto).0,
            Arc::new(sequence_core::runs::RunRegistry::default()),
            dir.path().join("approvals.sock"),
            dir.path().join("no-seqd"),
            Arc::new(crate::NoEvents),
            dir.path().join("data"),
            dir.path().join("home"),
            Box::new(Vec::new),
        );
        let me = Who::Person(ME.into());
        for text in ["Deploys on Friday", "Deploys on Friday.", "Ann drinks tea"] {
            store
                .lock()
                .unwrap()
                .mem_remember(
                    &me,
                    &Place::default(),
                    Layer::Person,
                    text,
                    &MemOpts::default(),
                )
                .unwrap();
        }
        let dreams = || store.lock().unwrap().mem_dreams(ME, 10).unwrap().len();
        let now = crate::routines::now_ms();
        let first = due(&live, now)
            .await
            .unwrap()
            .expect("the first dream is due at once");
        assert_eq!(
            (first.duplicates, first.model),
            (1, None),
            "no agent: the rules alone"
        );
        assert_eq!(dreams(), 1);
        assert!(
            due(&live, now + 60_000).await.unwrap().is_none(),
            "not again the same day"
        );

        store
            .lock()
            .unwrap()
            .mem_dream_set(Some(false), None)
            .unwrap();
        assert!(
            due(&live, now + 30 * DAY).await.unwrap().is_none(),
            "off: never due"
        );
        assert_eq!(dreams(), 1, "and nothing ran");

        store
            .lock()
            .unwrap()
            .mem_dream_set(Some(true), None)
            .unwrap();
        assert!(
            due(&live, now + 30 * DAY).await.unwrap().is_some(),
            "on again: due"
        );
    }

    /// Dream now pressed twice: the second is refused while the first runs, and allowed once it is over.
    #[test]
    fn one_dream_runs_at_a_time() {
        let first = Running::take().expect("nothing runs yet");
        assert!(Running::take().is_none());
        drop(first);
        assert!(Running::take().is_some());
    }

    /// No cheap model connected, or one that cannot start: the rules still run and nothing else is forgotten.
    #[tokio::test]
    async fn a_dream_without_a_model_is_the_rules_alone() {
        let store = Mutex::new(Store::memory_db().unwrap());
        {
            let s = store.lock().unwrap();
            let ann = Who::Person("ann".into());
            for text in [
                "Ann drinks tea",
                "Ann drinks tea.",
                "Tea is what Ann drinks",
            ] {
                s.mem_remember(
                    &ann,
                    &Place::default(),
                    Layer::Person,
                    text,
                    &MemOpts::default(),
                )
                .unwrap();
            }
        }
        let none = dream(&store, "ann", 1_800_000_000_000, None, DREAM_WAIT)
            .await
            .unwrap();
        assert_eq!(
            (none.duplicates, none.same_meaning, none.model),
            (1, 0, None)
        );
        let dead = dream(
            &store,
            "ann",
            1_800_000_000_001,
            cheap(PathBuf::from("no-such-claude")),
            DREAM_WAIT,
        )
        .await
        .unwrap();
        assert_eq!((dead.id, dead.same_meaning), (0, 0));
        assert_eq!(notes(&store.lock().unwrap()).len(), 2);
    }
}
