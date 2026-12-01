//! Shared storage for managed provider runtimes: immutable versions, staged verification,
//! atomic activation, and repair of damaged installs. Nothing here contacts the network.
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const RECORD_MAX_BYTES: u64 = 8 * 1024;
pub const RELEASE_RECORD: &str = ".install-complete.json";
pub const STAGING_STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct ManagedExecutable {
    pub executable_path: PathBuf,
    pub source: ManagedSource,
    pub version: Option<String>,
    pub managed_version_directory: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedSource {
    Override,
    Managed,
    Path,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inspection {
    Valid(ManagedExecutable),
    Incomplete,
    Changed,
    InvalidRecord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallPhase {
    Idle,
    Downloading,
    Extracting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub phase: InstallPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub message: Option<String>,
}

impl InstallProgress {
    pub fn new(phase: InstallPhase) -> Self {
        Self {
            phase,
            downloaded_bytes: 0,
            total_bytes: None,
            message: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutableRecord {
    pub name: String,
    pub bytes: u64,
}

pub fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Require `path` to be a real directory, creating it when absent. A symlink is never followed.
pub fn ensure_real_directory(path: &Path) -> Result<(), String> {
    if is_symlink(path) {
        return Err(format!("{} is a symlink", path.display()));
    }
    if path.exists() && !path.is_dir() {
        return Err(format!("{} is not a directory", path.display()));
    }
    std::fs::create_dir_all(path)
        .map_err(|e| format!("could not create {}: {e}", path.display()))?;
    if is_symlink(path) || !path.is_dir() {
        return Err(format!("{} is not a real directory", path.display()));
    }
    Ok(())
}

/// Read a small JSON record, refusing symlinks, non-files, oversized files and malformed JSON.
pub fn read_record<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Result<T, String> {
    if is_symlink(path) {
        return Err(format!("the {what} record is a symlink"));
    }
    let md =
        std::fs::metadata(path).map_err(|e| format!("could not read the {what} record: {e}"))?;
    if !md.is_file() || md.len() > RECORD_MAX_BYTES {
        return Err(format!("the {what} record is invalid"));
    }
    let bytes =
        std::fs::read(path).map_err(|e| format!("could not read the {what} record: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("the {what} record is invalid: {e}"))
}

/// Write a new file without replacing an existing one. Unix mode is applied before close.
pub fn write_new_file(
    path: &Path,
    bytes: &[u8],
    #[cfg_attr(not(unix), allow(unused_variables))] unix_mode: Option<u32>,
) -> Result<(), String> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(mode) = unix_mode {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    let mut f = o
        .open(path)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("could not write {}: {e}", path.display()))
}

static TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// Create a unique temporary directory inside `parent` whose name starts with `prefix`.
pub fn temp_dir(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    ensure_real_directory(parent)?;
    for _ in 0..100 {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = parent.join(format!(
            "{prefix}{}-{}",
            std::process::id(),
            nanos + id as u128
        ));
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("could not create a staging directory: {e}")),
        }
    }
    Err("could not create a staging directory".into())
}

fn retryable_windows_error(e: &std::io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

fn retry_windows<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let start = std::time::Instant::now();
    loop {
        match f() {
            Err(e) if retryable_windows_error(&e) && start.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(250));
            }
            r => return r,
        }
    }
}

/// Remove a tree, retrying the file-handle sharing errors Windows can raise briefly.
pub fn remove_tree_windows_retry(path: &Path) -> Result<(), String> {
    match retry_windows(|| std::fs::remove_dir_all(path)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not remove {}: {e}", path.display())),
    }
}

pub fn rename_windows_retry(from: &Path, to: &Path) -> Result<(), String> {
    retry_windows(|| std::fs::rename(from, to))
        .map_err(|e| format!("could not move {} to {}: {e}", from.display(), to.display()))
}

/// Atomically publish an active-pointer JSON file beside the managed releases.
pub fn activate_pointer(
    managed_directory: &Path,
    active_path: &Path,
    contents: &str,
) -> Result<(), String> {
    let temp = temp_dir(managed_directory, "active.json.")?;
    let result = (|| {
        let pointer = temp.join("contents.tmp");
        write_new_file(&pointer, contents.as_bytes(), Some(0o600))?;
        rename_windows_retry(&pointer, active_path)
    })();
    let _ = remove_tree_windows_retry(&temp);
    result
}

/// The cross-process lock beside a managed runtime. Dropping it releases the lock.
pub struct ManagedLock(std::fs::File);

impl Drop for ManagedLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn lock_managed(managed_directory: &Path, exclusive: bool) -> Result<ManagedLock, String> {
    ensure_real_directory(managed_directory)?;
    let path = managed_directory.join(".managed.lock");
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("could not open the managed install lock: {e}"))?;
    if exclusive {
        f.lock_exclusive()
    } else {
        f.lock_shared()
    }
    .map_err(|e| format!("could not take the managed install lock: {e}"))?;
    Ok(ManagedLock(f))
}

/// Remove stale installer staging directories. Fresh ones belong to an install that may still run.
pub fn prune_stale_staging(versions: &Path, now: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(versions) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(".install-") {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= STAGING_STALE_AFTER);
        if stale {
            let _ = remove_tree_windows_retry(&entry.path());
        }
    }
}

/// Whether a record path is a regular small file. `None` means missing or unreadable.
pub fn inspect_record_file(path: &Path) -> Option<bool> {
    if is_symlink(path) {
        return Some(false);
    }
    let md = std::fs::metadata(path).ok()?;
    Some(md.is_file() && md.len() <= RECORD_MAX_BYTES)
}

pub fn executable_has_exec_bit(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("could not chmod {}: {e}", path.display()))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

pub(crate) fn tar_command() -> String {
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir")) {
            let p = PathBuf::from(root).join("System32").join("tar.exe");
            if p.is_file() {
                return p.to_string_lossy().into_owned();
            }
        }
        r"C:\Windows\System32\tar.exe".into()
    }
    #[cfg(not(windows))]
    {
        "tar".into()
    }
}
