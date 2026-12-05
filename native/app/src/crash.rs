use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn log_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("NOVA_CRASH_DIR") {
        return Some(PathBuf::from(d));
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("Nova").join("logs"))
}

fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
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
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3_600, rem % 3_600 / 60, rem % 60)
}

fn write_report(dir: &Path, info: &str) {
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) else { return };
    let _ = write!(f, "---\nutc: {}\nversion: {}\n{info}\n", utc_now(), env!("CARGO_PKG_VERSION"));
}

pub fn install() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let thread = std::thread::current();
        let msg = match p.payload().downcast_ref::<&str>() {
            Some(s) => (*s).to_string(),
            None => p.payload().downcast_ref::<String>().cloned().unwrap_or_default(),
        };
        let at = p.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let info = format!(
            "thread: {}\nmessage: {msg}\nlocation: {at}\nbacktrace:\n{}",
            thread.name().unwrap_or("<unnamed>"),
            std::backtrace::Backtrace::force_capture()
        );
        if let Some(dir) = log_dir() {
            write_report(&dir, &info);
        }
        prev(p);
    }));
}

/// Tells the person where the last crash went when it was within a day.
pub fn note_recent() {
    let Some(path) = log_dir().map(|d| d.join("crash.log")) else { return };
    let recent = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < Duration::from_secs(24 * 3_600));
    if recent {
        eprintln!("crash report from the last 24 hours: {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nova-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn write_report_has_message_and_timestamp() {
        let d = tmp("report");
        write_report(&d, "message: sample-msg");
        let s = std::fs::read_to_string(d.join("crash.log")).unwrap();
        assert!(s.contains("sample-msg"));
        assert!(s.lines().any(|l| l.starts_with("utc: 20") && l.ends_with('Z')));
    }

    #[test]
    fn hook_writes_panic_report() {
        let d = tmp("hook");
        std::env::set_var("NOVA_CRASH_DIR", &d);
        install();
        let _ = std::panic::catch_unwind(|| panic!("boom-crash-1"));
        let s = std::fs::read_to_string(d.join("crash.log")).unwrap();
        assert!(s.contains("boom-crash-1"));
        assert!(s.contains("backtrace:"));
    }
}
