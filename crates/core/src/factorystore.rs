//! Which database the software factory's tickets live in (ticket 93, docs/research/nightly/2026-10-31/council-factory.md).
//! The orchestrator files and moves every ticket in a store of its own; the app reads that store by a setting instead of
//! copying it into the person's, so nothing of the person's is ever opened by an outside agent and a rollback is clearing
//! the setting. The setting is one small file, `factory.json`, in the data folder (`$SEQUENCE_DATA`, else `~/.sequence`)
//! beside the app's other settings files; it is not in any table. With no setting the factory is the default store, as
//! before.
//!
//! The functions take the settings file's path so tests and `seqd --data` choose their own folder.
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The settings file's name in the data folder.
pub const FILE: &str = "factory.json";

#[derive(Serialize, Deserialize)]
struct Saved {
    path: String,
}

/// The settings file for a data folder.
pub fn setting_path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// The saved factory store, `None` when nothing is set. A file that cannot be read or does not hold a path is an error
/// that names the way out: reading it as "unset" would send a person's step to the default store, which the setting
/// exists to prevent.
pub fn load(setting: &Path) -> Result<Option<PathBuf>, String> {
    let text = match std::fs::read_to_string(setting) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(broken(setting, &e.to_string())),
    };
    let saved: Saved =
        crate::json_from_str(&text).map_err(|e| broken(setting, &format!("not valid: {e}")))?;
    if saved.path.trim().is_empty() {
        return Err(broken(setting, "it holds no path"));
    }
    Ok(Some(PathBuf::from(saved.path)))
}

fn broken(setting: &Path, why: &str) -> String {
    format!(
        "The factory setting {} cannot be used ({why}). Run `seqd factory use <path>` to set it again, or `seqd factory use --clear` to remove it.",
        setting.display()
    )
}

/// Check that `store` is a Sequence store the app can read, without opening it the way the app does: the database is
/// opened read-only and never migrated, and a path that does not exist is not created.
pub fn check(store: &Path) -> Result<(), String> {
    if store.as_os_str().is_empty() {
        return Err("A factory store needs a path; no path was given.".into());
    }
    if !store.exists() {
        return Err(format!(
            "The factory store {} does not exist.",
            store.display()
        ));
    }
    if !store.is_file() {
        return Err(format!(
            "{} is not a file; give the sequence.db of the factory.",
            store.display()
        ));
    }
    std::fs::File::open(store)
        .map_err(|e| format!("The factory store {} cannot be read: {e}.", store.display()))?;
    let not_store = || format!("{} is not a Sequence store.", store.display());
    let conn = Connection::open_with_flags(store, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| not_store())?;
    let has_threads: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='threads')",
            [],
            |r| r.get(0),
        )
        .map_err(|_| not_store())?;
    if has_threads {
        Ok(())
    } else {
        Err(not_store())
    }
}

/// Check `store` and save it as the factory store. Returns the absolute path that was saved. Nothing is written when the
/// check fails.
pub fn save(setting: &Path, store: &Path) -> Result<PathBuf, String> {
    check(store)?;
    let abs = std::path::absolute(store).map_err(|e| e.to_string())?;
    let body = crate::json_to_string_pretty(&Saved {
        path: abs.to_string_lossy().into_owned(),
    })
    .map_err(|e| e.to_string())?;
    if let Some(dir) = setting.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = setting.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, setting).map_err(|e| e.to_string())?;
    Ok(abs)
}

/// Remove the setting (a broken one too). `true` when there was one.
pub fn clear(setting: &Path) -> Result<bool, String> {
    match std::fs::remove_file(setting) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "The factory setting {} was not removed: {e}.",
            setting.display()
        )),
    }
}
