use nova_data::sequence_core::crash;
use std::time::{Duration, SystemTime};

pub fn install() {
    crash::install(env!("CARGO_PKG_VERSION"));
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
