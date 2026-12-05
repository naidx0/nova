use nova_data::sequence_core::crash;
use std::time::{Duration, SystemTime};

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
        if let Some(dir) = crash::dir() {
            crash::append(&dir, &format!("version: {}\n{info}", env!("CARGO_PKG_VERSION")));
        }
        prev(p);
    }));
}

/// Tells the person where the last crash went when it was within a day.
pub fn note_recent() {
    let Some(path) = crash::dir().map(|d| d.join("crash.log")) else { return };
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
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nova-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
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
