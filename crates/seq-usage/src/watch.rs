//! notify-based tailing. Each change event re-ingests just that file from its byte offset, and the logs written lately
//! are looked at every second besides, so an event that comes late or never costs about a second.
use crate::{LogRoot, Usage};
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// Blocking loop: watch the roots and ingest on change. `on_ingest(count)` fires after each batch
/// with new rows. Returns when `stop` receives a message (or its sender is dropped) or the watcher fails.
pub fn tail(
    usage: &Usage,
    roots: &[LogRoot],
    stop: mpsc::Receiver<()>,
    on_ingest: impl FnMut(usize),
) -> notify::Result<()> {
    tail_counted(
        usage,
        roots,
        stop,
        on_ingest,
        &std::sync::atomic::AtomicUsize::new(0),
        true,
        LOOKS,
    )
}

/// The tail's own looks at the logs written lately: FSEvents under load delivers late (15 to 20 s seen) or drops an
/// event, so a log that changed `recent`ly is checked `every` so often (a stat; read only when it changed), and so is
/// its folder for a new log. What stayed unchanged for `recent` drops out: a tail whose logs went quiet waits on events
/// alone and does not wake.
#[derive(Clone, Copy)]
struct Looks {
    every: Duration,
    recent: Duration,
}

const LOOKS: Looks = Looks {
    every: Duration::from_secs(1),
    recent: Duration::from_secs(300),
};

/// A log or folder the tail looks at: its root, how it looked last (`None`: not looked at yet) and when it last changed.
struct Mark<T> {
    root: usize,
    last: Option<T>,
    changed: Instant,
}

/// The logs written lately and the folders they are in.
#[derive(Default)]
struct Recent {
    files: HashMap<PathBuf, Mark<(u64, SystemTime)>>,
    dirs: HashMap<PathBuf, Mark<SystemTime>>,
}

fn file_stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn dir_stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Modified within `recent` of now (a time ahead of the clock counts too).
fn lately(t: SystemTime, recent: Duration) -> bool {
    t.elapsed().map_or(true, |a| a < recent)
}

impl Recent {
    /// The logs under `roots` written within `recent`, taken before the first scan so a write no event reports shows.
    fn seed(roots: &[LogRoot], recent: Duration) -> Recent {
        let mut out = Recent::default();
        for (i, r) in roots.iter().enumerate() {
            let mut files = Vec::new();
            for dir in r.dirs() {
                crate::jsonl_files(&dir, &mut files);
            }
            for f in files {
                if std::fs::metadata(&f)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| lately(t, recent))
                {
                    out.note(i, &f);
                }
            }
        }
        out
    }

    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.dirs.is_empty()
    }

    /// Looks at `file` from now on, and at its folder. Called before the file is read, so a write after it shows.
    fn note(&mut self, root: usize, file: &Path) {
        let now = Instant::now();
        let last = file_stamp(file);
        self.files.insert(
            file.to_path_buf(),
            Mark {
                root,
                last,
                changed: now,
            },
        );
        if let Some(dir) = file.parent() {
            self.dirs
                .entry(dir.to_path_buf())
                .or_insert(Mark {
                    root,
                    last: None,
                    changed: now,
                })
                .changed = now;
        }
    }

    /// One look: a folder that changed is listed for logs written within `recent` it did not know, then every log that
    /// changed is read. Returns the rows added.
    fn look(&mut self, usage: &Usage, roots: &[LogRoot], recent: Duration) -> usize {
        let now = Instant::now();
        let mut born = Vec::new();
        for (dir, m) in &mut self.dirs {
            let stamp = dir_stamp(dir);
            if stamp.is_none() || stamp == m.last {
                continue;
            }
            m.last = stamp;
            m.changed = now;
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "jsonl")
                    && !self.files.contains_key(&p)
                    && e.metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| lately(t, recent))
                {
                    born.push((m.root, p));
                }
            }
        }
        for (root, p) in born {
            self.files.insert(
                p,
                Mark {
                    root,
                    last: None,
                    changed: now,
                },
            );
        }
        let mut n = 0;
        for (file, m) in &mut self.files {
            let stamp = file_stamp(file);
            if stamp.is_none() || stamp == m.last {
                continue;
            }
            m.last = stamp;
            m.changed = now;
            n += usage.ingest_file(&roots[m.root], file).unwrap_or(0);
        }
        self.files
            .retain(|_, m| now.duration_since(m.changed) < recent);
        self.dirs
            .retain(|_, m| now.duration_since(m.changed) < recent);
        n
    }
}

/// What the tail loop wakes for: a file event, or the stop.
enum Wake {
    Fs(notify::Result<notify::Event>),
    Stop,
}

/// [`tail`], counting each time its loop wakes in `wakes`. The loop sleeps until a file event or the stop arrives: it
/// polled the stop every 100 ms before, ten wakeups a second for the life of the app on a computer with any CLI
/// account (Nov 24 2026, the idle pass). The stop reaches the loop's one channel from a thread parked on `stop`. While
/// a log changed lately it also wakes for its own [`Looks`]. `hear` false drops every file event, as FSEvents can.
fn tail_counted(
    usage: &Usage,
    roots: &[LogRoot],
    stop: mpsc::Receiver<()>,
    mut on_ingest: impl FnMut(usize),
    wakes: &std::sync::atomic::AtomicUsize,
    hear: bool,
    looks: Looks,
) -> notify::Result<()> {
    let (tx, rx) = mpsc::channel();
    let fs_tx = tx.clone();
    let mut w = notify::recommended_watcher(move |ev| {
        if hear {
            let _ = fs_tx.send(Wake::Fs(ev));
        }
    })?;
    let mut watched = Vec::new();
    for r in roots {
        std::fs::create_dir_all(&r.dir).map_err(notify::Error::io)?;
        let dir = std::fs::canonicalize(&r.dir).map_err(notify::Error::io)?;
        w.watch(&dir, RecursiveMode::Recursive)?;
        watched.push(dir);
    }
    // Parked until the caller stops or drops its sender; it then wakes the loop once and ends.
    let _ = std::thread::Builder::new()
        .name("usage-tail-stop".into())
        .spawn(move || {
            let _ = stop.recv();
            let _ = tx.send(Wake::Stop);
        });
    let mut recent = Recent::seed(roots, looks.recent);
    for r in roots {
        if let Ok(n) = usage.scan(r) {
            if n > 0 {
                on_ingest(n);
            }
        }
    }
    let mut next = Instant::now() + looks.every;
    loop {
        let wake = if recent.is_empty() {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(next.saturating_duration_since(Instant::now()))
        };
        wakes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut n = 0;
        match wake {
            Ok(Wake::Fs(Ok(ev)))
                if matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) =>
            {
                for p in ev
                    .paths
                    .iter()
                    .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
                {
                    for (i, (r, dir)) in roots.iter().zip(&watched).enumerate() {
                        if let Ok(relative) = p.strip_prefix(dir) {
                            let file = r.dir.join(relative);
                            recent.note(i, &file);
                            n += usage.ingest_file(r, &file).unwrap_or(0);
                            break;
                        }
                    }
                }
            }
            Ok(Wake::Fs(Ok(_))) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Wake::Fs(Err(e))) => return Err(e),
            Ok(Wake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if Instant::now() >= next {
            n += recent.look(usage, roots, looks.recent);
            next = Instant::now() + looks.every;
        }
        if n > 0 {
            on_ingest(n);
        }
    }
}

#[cfg(test)]
mod idle_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// At rest the tail loop does not wake: no file changes, no wakeups, until the stop. It polled every 100 ms before,
    /// so a second at rest counted about ten. Counted by the loop itself, so machine load cannot pass or fail it.
    #[test]
    fn the_tail_sleeps_at_rest_and_wakes_once_to_stop() {
        let root = std::env::temp_dir().join(format!("seq-usage-idle-{}", std::process::id()));
        std::fs::create_dir_all(root.join("projects")).unwrap();
        let usage = Usage::open(root.join("u.db"), jiff::tz::TimeZone::UTC).unwrap();
        let roots = vec![LogRoot::claude("a", &root)];
        let wakes = Arc::new(AtomicUsize::new(0));
        let (stop_tx, stop_rx) = mpsc::channel();
        let (w, r) = (wakes.clone(), roots.clone());
        let h =
            std::thread::spawn(move || tail_counted(&usage, &r, stop_rx, |_| {}, &w, true, LOOKS));
        // wait: the time at rest is what is measured; no event marks it, since the point is that none comes.
        std::thread::sleep(Duration::from_millis(1200));
        let at_rest = wakes.load(Ordering::Relaxed);
        stop_tx.send(()).unwrap();
        h.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&root);
        // FSEvents may deliver one late event for the folders made above; a timer loop counts ten or more.
        assert!(
            at_rest <= 2,
            "the tail loop woke {at_rest} times in 1.2 s with no file change"
        );
        assert!(
            wakes.load(Ordering::Relaxed) > at_rest,
            "the stop woke the loop"
        );
    }

    /// A file event that comes late or never costs about a second: the tail looks at the logs written lately itself.
    /// Deaf here, so only those looks can see a line added to a log, or a new log beside it.
    #[test]
    fn a_write_no_file_event_reports_is_ingested_by_the_tails_own_look() {
        let root = std::env::temp_dir().join(format!("seq-usage-deaf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let logs = root.join("projects").join("p");
        std::fs::create_dir_all(&logs).unwrap();
        let line = |id: u32| {
            format!(
                "{}\n",
                r#"{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"rID","message":{"id":"mID","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":0}}}"#
                    .replace("ID", &id.to_string())
            )
        };
        let old = logs.join("old.jsonl");
        std::fs::write(&old, line(1)).unwrap();
        let usage = Usage::open(root.join("u.db"), jiff::tz::TimeZone::UTC).unwrap();
        let roots = vec![LogRoot::claude("a", &root)];
        let (got_tx, got) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let h = std::thread::spawn(move || {
            let wakes = AtomicUsize::new(0);
            tail_counted(
                &usage,
                &roots,
                stop_rx,
                |n| got_tx.send(n).unwrap(),
                &wakes,
                false,
                LOOKS,
            )
        });
        let wait = Duration::from_secs(3);
        assert_eq!(
            got.recv_timeout(Duration::from_secs(60)),
            Ok(1),
            "the scan at start"
        );
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&old).unwrap();
        f.write_all(line(2).as_bytes()).unwrap();
        assert_eq!(got.recv_timeout(wait), Ok(1), "a line added to the log");
        std::fs::write(logs.join("new.jsonl"), line(3)).unwrap();
        assert_eq!(got.recv_timeout(wait), Ok(1), "a new log beside it");
        stop_tx.send(()).unwrap();
        h.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The tail's own looks stop once its logs stop changing: after `recent` with no write it waits on events alone.
    #[test]
    fn the_tails_own_looks_stop_once_its_logs_go_quiet() {
        let root = std::env::temp_dir().join(format!("seq-usage-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let logs = root.join("projects").join("p");
        std::fs::create_dir_all(&logs).unwrap();
        let log = logs.join("a.jsonl");
        std::fs::write(&log, "").unwrap();
        let usage = Usage::open(root.join("u.db"), jiff::tz::TimeZone::UTC).unwrap();
        let roots = vec![LogRoot::claude("a", &root)];
        let wakes = Arc::new(AtomicUsize::new(0));
        let (stop_tx, stop_rx) = mpsc::channel();
        let (w, r) = (wakes.clone(), roots.clone());
        let looks = Looks {
            every: Duration::from_millis(20),
            recent: Duration::from_millis(200),
        };
        let h =
            std::thread::spawn(move || tail_counted(&usage, &r, stop_rx, |_| {}, &w, false, looks));
        // The log is written until the tail has looked at it a few times, however long the tail takes to start.
        let deadline = Instant::now() + Duration::from_secs(60);
        while wakes.load(Ordering::Relaxed) < 3 {
            assert!(
                Instant::now() < deadline,
                "the tail never looked at its log"
            );
            let f = std::fs::File::options().write(true).open(&log).unwrap();
            f.set_modified(SystemTime::now()).unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        loop {
            let before = wakes.load(Ordering::Relaxed);
            // wait: the time at rest is what is measured; no event marks it, since the point is that none comes.
            std::thread::sleep(Duration::from_millis(500));
            if wakes.load(Ordering::Relaxed) == before {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the tail kept waking with its logs quiet"
            );
        }
        stop_tx.send(()).unwrap();
        h.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dropping the stop sender ends the tail too, as `recv_timeout`'s disconnect did.
    #[test]
    fn a_dropped_stop_sender_ends_the_tail() {
        let root = std::env::temp_dir().join(format!("seq-usage-drop-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let usage = Usage::open(root.join("u.db"), jiff::tz::TimeZone::UTC).unwrap();
        let roots = vec![LogRoot::claude("a", &root)];
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || done_tx.send(tail(&usage, &roots, stop_rx, |_| {}).is_ok()));
        drop(stop_tx);
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(10)), Ok(true));
        let _ = std::fs::remove_dir_all(&root);
    }
}
