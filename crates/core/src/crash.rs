//! Where a crash is written down, and the line a run that crashed ends with. One panic is one record in the crash file,
//! written by the panic hook and naming the unit of work it happened in (a run, through [`within`]); the boundary
//! around each run (seq-shell `supervise`) ends that run with [`RUN_STOPPED`].
use std::cell::RefCell;
use std::ffi::OsString;
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// The line a run ends with when Nova itself panicked in it.
pub const RUN_STOPPED: &str =
    "Nova hit an internal error and stopped this run; the app and your other runs kept going.";

/// The crash folder: `NOVA_CRASH_DIR`, else a throwaway profile's own `crash` folder, else the app's log folder.
pub fn dir() -> Option<PathBuf> {
    dir_in(&|k| std::env::var_os(k))
}

fn dir_in(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |k: &str| var(k).filter(|v| !v.is_empty());
    if let Some(d) = set("NOVA_CRASH_DIR") {
        return Some(d.into());
    }
    if let Some(profile) = set("SEQUENCE_DEBUG_PROFILE") {
        return Some(PathBuf::from(profile).join("crash"));
    }
    let base = set("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("Nova").join("logs"))
}

thread_local! {
    /// The unit of work this thread is polling, named in the record of a panic inside it.
    static UNIT: RefCell<Option<Arc<str>>> = const { RefCell::new(None) };
}

/// `fut`, with `unit` named in the crash record of a panic while it is polled.
pub fn within<F: Future>(unit: String, fut: F) -> impl Future<Output = F::Output> {
    let unit: Arc<str> = unit.into();
    let mut fut = Box::pin(fut);
    std::future::poll_fn(move |cx| {
        let _named = Named(UNIT.with(|u| u.replace(Some(unit.clone()))));
        fut.as_mut().poll(cx)
    })
}

/// Puts back the unit named before, also when the poll panics.
struct Named(Option<Arc<str>>);

impl Drop for Named {
    fn drop(&mut self) {
        let before = self.0.take();
        let _ = UNIT.try_with(|u| *u.borrow_mut() = before);
    }
}

/// Writes each panic of this process to the crash file, as one record, before the hook that was there runs. A second
/// call changes nothing.
pub fn install(version: &'static str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            if let Some(dir) = dir() {
                append(&dir, &record(version, p));
            }
            before(p);
        }));
    });
}

fn record(version: &str, p: &std::panic::PanicHookInfo<'_>) -> String {
    let message = match p.payload().downcast_ref::<&str>() {
        Some(s) => (*s).to_string(),
        None => p
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default(),
    };
    let at = p
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_default();
    let unit = UNIT
        .try_with(|u| u.try_borrow().ok().and_then(|u| u.clone()))
        .ok()
        .flatten()
        .map(|u| format!("unit: {u}\n"))
        .unwrap_or_default();
    format!(
        "version: {version}\nthread: {}\n{unit}message: {message}\nlocation: {at}\nbacktrace:\n{}",
        std::thread::current().name().unwrap_or("<unnamed>"),
        std::backtrace::Backtrace::force_capture()
    )
}

/// Appends one record to `crash.log` in `dir`: a separator, the time, then `body`. Best effort: a crash is never made
/// worse by a log that cannot be written.
fn append(dir: &Path, body: &str) {
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("crash.log"))
    else {
        return;
    };
    let _ = write!(f, "---\nutc: {}\n{body}\n", utc_now());
}

fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway profile keeps its crashes inside itself; an explicit folder wins; empty values count as unset.
    #[test]
    fn the_crash_folder_is_the_profiles_own_when_a_profile_is_set() {
        let vars = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        type Vars = &'static [(&'static str, &'static str)];
        let cases: [(Vars, Option<PathBuf>); 5] = [
            (
                &[("SEQUENCE_DEBUG_PROFILE", "/p"), ("HOME", "/h")],
                Some(PathBuf::from("/p").join("crash")),
            ),
            (
                &[("NOVA_CRASH_DIR", "/c"), ("SEQUENCE_DEBUG_PROFILE", "/p")],
                Some(PathBuf::from("/c")),
            ),
            (
                &[
                    ("NOVA_CRASH_DIR", ""),
                    ("SEQUENCE_DEBUG_PROFILE", ""),
                    ("HOME", "/h"),
                ],
                Some(PathBuf::from("/h/.local/share").join("Nova").join("logs")),
            ),
            (
                &[("LOCALAPPDATA", "/l"), ("HOME", "/h")],
                Some(PathBuf::from("/l").join("Nova").join("logs")),
            ),
            (&[], None),
        ];
        for (pairs, want) in cases {
            assert_eq!(dir_in(&vars(pairs)), want, "{pairs:?}");
        }
    }

    /// One panic is one record, with its message, its backtrace and the unit it happened in; the unit is put back when
    /// that panic unwinds, so a later panic on the same thread is not named after it.
    #[test]
    fn a_panic_is_one_record_naming_its_unit() {
        let d = std::env::temp_dir().join(format!("nova-core-crash-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("NOVA_CRASH_DIR", &d);
        install("test");
        install("test");
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let inside = rt.block_on(async {
            tokio::spawn(within("run r-1 on thread 7 (claude)".into(), async {
                panic!("planted inside")
            }))
            .await
        });
        assert!(inside.unwrap_err().is_panic());
        let _ = std::panic::catch_unwind(|| panic!("planted outside"));
        let log = std::fs::read_to_string(d.join("crash.log")).unwrap();
        let with = |needle: &str| -> Vec<String> {
            log.split("---\n")
                .filter(|r| r.contains(needle))
                .map(String::from)
                .collect()
        };
        let inside = with("planted inside");
        assert_eq!(inside.len(), 1, "one record for one panic: {log}");
        assert!(inside[0].contains("\nunit: run r-1 on thread 7 (claude)\n"));
        assert!(inside[0].contains("backtrace:"));
        let outside = with("planted outside");
        assert_eq!(outside.len(), 1);
        assert!(!outside[0].contains("\nunit: "), "{}", outside[0]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_record_has_its_time_and_body() {
        let d = std::env::temp_dir().join(format!("nova-core-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        append(&d, "message: sample-msg");
        append(&d, "message: second");
        let s = std::fs::read_to_string(d.join("crash.log")).unwrap();
        assert_eq!(s.matches("---\n").count(), 2);
        assert!(s.contains("sample-msg") && s.contains("second"));
        assert!(s
            .lines()
            .any(|l| l.starts_with("utc: 20") && l.ends_with('Z')));
        let _ = std::fs::remove_dir_all(&d);
    }
}
