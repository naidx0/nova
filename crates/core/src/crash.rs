//! Where a crash is written down, and the line a run that crashed ends with. The app's panic hook and the boundary
//! around each run (seq-shell `supervise`) share both, so one crash is one file and one sentence in its thread.
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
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

/// Appends one record to `crash.log` in `dir`: a separator, the time, then `body`. Best effort: a crash is never made
/// worse by a log that cannot be written.
pub fn append(dir: &Path, body: &str) {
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
        let cases: [(&[(&str, &str)], Option<PathBuf>); 5] = [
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
