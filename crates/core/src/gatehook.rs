//! CI style gates on a local repository: a git `pre-push` hook (push) and `post-merge` hook (merge)
//! that run the project's configured quick commands, and the spool through which their results reach the store.
//!
//! Nothing here installs a hook by itself: [`hook_install`] needs `confirm = true`, never replaces a hook
//! it did not write, and [`hook_remove`] only deletes hooks that carry our marker line.
use crate::control::{Gate, GateRun, NewGateRun};
use crate::process::hide_console;
use crate::store::{now, Store};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// First lines of every hook we write; the test for "is this ours".
pub const MARKER: &str = "# sequence-gate-managed v1";
/// Hooks installed by the app after versioned sidecar execution was added.
pub const BOUNDED_MARKER: &str = "# sequence-gate-managed v2";
/// (hook file, gate event)
pub const HOOKS: [(&str, &str); 2] = [("pre-push", "push"), ("post-merge", "merge")];

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HookStatus {
    pub is_repo: bool,
    /// Every hook file is ours and present.
    pub installed: bool,
    /// Every managed hook uses the bounded v2 sidecar path.
    pub bounded: bool,
    /// Hook names that exist and are not ours; we never touch these.
    pub foreign: Vec<String>,
    pub hooks_dir: String,
    /// Files an install would write, relative to the repository, for the confirmation dialog.
    pub files: Vec<String>,
}

pub struct GitPaths {
    pub hooks_dir: PathBuf,
    pub common_dir: PathBuf,
    pub top: PathBuf,
}

pub fn git_paths(project: &Path) -> Result<GitPaths, String> {
    let mut c = Command::new("git");
    hide_console(&mut c);
    c.arg("-C").arg(project).args([
        "rev-parse",
        "--git-path",
        "hooks",
        "--git-common-dir",
        // The way up from the project to the top, not `--show-toplevel`: git names the top by its real path (symlinks
        // resolved, a short Windows name long), so it came in another form than the folders it gives relative to the
        // project, and no folder was found inside another.
        "--show-cdup",
    ]);
    let out = crate::process::run_bounded(c, std::time::Duration::from_secs(10), 64 * 1024)
        .map_err(|e| format!("git is not available: {e}"))?;
    if out.timed_out {
        return Err("git took too long to answer".into());
    }
    if !out.success() {
        return Err("This folder is not a git repository".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 3 {
        return Err("git gave an unexpected answer".into());
    }
    Ok(GitPaths {
        hooks_dir: in_project_form(project, lines[0])?,
        common_dir: in_project_form(project, lines[1])?,
        top: in_project_form(project, lines[2])?,
    })
}

/// One folder git named, in the form the project was given: a relative answer is joined to it, its `..` taken off by
/// name. The OS takes a `..` after following a link, which taking it off by name does not, so the folder is kept only
/// when it is the one git means (the answer joined as given, for the OS to resolve). A Windows drive-relative path
/// (`D:x`) is refused too.
fn in_project_form(project: &Path, answer: &str) -> Result<PathBuf, String> {
    let joined = project.join(answer);
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
                if matches!(
                    out.components().next_back(),
                    Some(std::path::Component::Normal(_))
                ) =>
            {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    let drive_relative = matches!(
        out.components().next(),
        Some(std::path::Component::Prefix(_))
    ) && !out.is_absolute();
    if !drive_relative && real(&out).is_some() && real(&out) == real(&joined) {
        Ok(out)
    } else {
        Err(format!(
            "git named a folder for {} that the app cannot place; open the repository by its own path",
            project.display()
        ))
    }
}

/// A path with every link resolved: its deepest existing folder made canonical, then the rest as written (a hooks
/// folder need not exist yet).
fn real(p: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(mut r) = std::fs::canonicalize(at) {
            r.extend(rest.iter().rev());
            return Some(r);
        }
        rest.push(at.file_name()?.to_owned());
        at = at.parent()?;
    }
}

/// The shell script for one hook. LF line endings only: git runs hooks with its own sh.
pub fn hook_script(event: &str) -> String {
    let body = r#"#!/bin/sh
@MARKER@
# Written by @PRODUCT@. It runs the gates you set up for this repository and records each result.
# Remove it from the app (Control plane, Gates) or by deleting this file.
EVENT="@EVENT@"
COMMON=$(git rev-parse --git-common-dir 2>/dev/null) || exit 0
DIR="$COMMON/sequence-gates"
CFG="$DIR/gates.tsv"
[ -f "$CFG" ] || exit 0
mkdir -p "$DIR/runs"
TOP=$(git rev-parse --show-toplevel 2>/dev/null) || exit 0
TAB=$(printf '\t')
FAILED=0
run_gates() {
  BR="$1"; SHA="$2"
  while IFS="$TAB" read -r ID EV GLOB SECS BLOCK NAME CMD; do
    [ "$EV" = "$EVENT" ] || continue
    case "$BR" in $GLOB) ;; *) continue ;; esac
    START=$(date +%s)
    LOG="$DIR/runs/$$-$ID.log"
    if command -v timeout >/dev/null 2>&1; then
      (cd "$TOP" && timeout "$SECS" sh -c "$CMD") </dev/null >"$LOG" 2>&1
    else
      (cd "$TOP" && sh -c "$CMD") </dev/null >"$LOG" 2>&1
    fi
    CODE=$?
    END=$(date +%s)
    REC="$DIR/runs/$START-$$-$ID"
    {
      echo "gate=$ID"; echo "event=$EVENT"; echo "branch=$BR"; echo "sha=$SHA"; echo "exit=$CODE"
      echo "secs=$((END - START))"; echo "timeout=$SECS"; echo "block=$BLOCK"
      echo "--"
      tail -n 60 "$LOG" | tail -c 4000
    } >"$REC.tmp"
    mv "$REC.tmp" "$REC.rec"
    if [ "$CODE" -ne 0 ]; then
      echo "Sequence gate \"$NAME\" failed (exit $CODE) on $BR" >&2
      tail -n 15 "$LOG" >&2
      if [ "$EVENT" = push ] && [ "$BLOCK" = 1 ]; then FAILED=1; fi
    fi
    rm -f "$LOG"
  done < "$CFG"
}

if [ "$EVENT" = push ]; then
  while read -r LREF LSHA RREF RSHA; do
    case "$RREF" in refs/heads/*) ;; *) continue ;; esac
    case "$LSHA" in *[!0]*) ;; *) continue ;; esac
    run_gates "${RREF#refs/heads/}" "$LSHA"
  done
else
  BRANCH=$(git symbolic-ref --short -q HEAD) || exit 0
  run_gates "$BRANCH" "$(git rev-parse HEAD)"
fi
exit $FAILED
"#;
    body.replace("@MARKER@", MARKER)
        .replace("@PRODUCT@", crate::brand::PRODUCT)
        .replace("@EVENT@", event)
}

/// Bounded hook variant that delegates gate execution to the sibling `seqd` binary. Older v1 hooks remain
/// self-contained and are still recognized by [`hook_status`] and [`hook_remove`].
pub fn hook_script_bounded(event: &str, seqd: &Path) -> Result<String, String> {
    if !HOOKS.iter().any(|(_, known)| *known == event) {
        return Err("Unknown gate hook event".into());
    }
    let seqd = seqd
        .to_str()
        .ok_or_else(|| "The seqd path is not valid text".to_string())?
        .to_string();
    if !Path::new(&seqd).is_absolute() {
        return Err("The seqd helper path must be absolute".into());
    }
    #[cfg(windows)]
    // Git hooks run under POSIX sh on Windows, which accepts drive paths with forward slashes.
    let seqd = seqd.replace('\\', "/");
    if seqd.chars().any(char::is_control) {
        return Err("The seqd path contains a control character".into());
    }
    Ok(format!(
        r#"#!/bin/sh
{marker}
# Written by {product}. Bounded gate execution is delegated to the bundled helper.
EVENT="{event}"
SEQD={seqd}
TOP=$(git rev-parse --show-toplevel 2>/dev/null) || exit 1
run_event() {{
  BR="$1"; SHA="$2"
  "$SEQD" gate-hook --project "$TOP" --event "$EVENT" --branch "$BR" --sha "$SHA"
  CODE=$?
  if [ "$CODE" -ne 0 ] && [ "$EVENT" = push ]; then exit "$CODE"; fi
}}
if [ "$EVENT" = push ]; then
  while read -r LREF LSHA RREF RSHA; do
    case "$RREF" in refs/heads/*) ;; *) continue ;; esac
    case "$LSHA" in *[!0]*) ;; *) continue ;; esac
    run_event "${{RREF#refs/heads/}}" "$LSHA"
  done
else
  BRANCH=$(git symbolic-ref --short -q HEAD) || exit 1
  SHA=$(git rev-parse HEAD) || exit 1
  run_event "$BRANCH" "$SHA"
fi
exit 0
"#,
        marker = BOUNDED_MARKER,
        product = crate::brand::PRODUCT,
        event = event,
        seqd = sh_quote(&seqd),
    ))
}

fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// `gates.tsv`: id, event, branch glob, timeout, blocking, name, command, tab separated, enabled gates only.
pub fn config_tsv(gates: &[Gate]) -> String {
    let mut s = String::new();
    for g in gates.iter().filter(|g| g.enabled) {
        let name: String = g
            .name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            g.id,
            g.event,
            g.branch,
            g.timeout_secs,
            u8::from(g.blocking),
            name,
            g.command
        ));
    }
    s
}

fn hook_version(path: &Path) -> Option<u8> {
    let bytes = read_gate_file(path, HOOK_FILE_MAX).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    if text
        .lines()
        .take(3)
        .any(|line| line.trim() == BOUNDED_MARKER)
    {
        Some(2)
    } else if text.lines().take(3).any(|line| line.trim() == MARKER) {
        Some(1)
    } else {
        None
    }
}

const HOOK_FILE_MAX: usize = 32 * 1024;

fn is_ours(path: &Path) -> bool {
    hook_version(path).is_some()
}

pub fn hook_status(project: &Path) -> HookStatus {
    let Ok(p) = git_paths(project) else {
        return HookStatus {
            is_repo: false,
            installed: false,
            bounded: false,
            foreign: vec![],
            hooks_dir: String::new(),
            files: vec![],
        };
    };
    let mut foreign = vec![];
    let mut ours = 0;
    let mut bounded = 0;
    for (name, _) in HOOKS {
        let f = p.hooks_dir.join(name);
        match std::fs::symlink_metadata(&f) {
            Ok(_) => {
                if is_ours(&f) {
                    ours += 1;
                    if hook_version(&f) == Some(2) {
                        bounded += 1;
                    }
                } else {
                    foreign.push(name.to_string());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                foreign.push(name.to_string());
            }
        }
    }
    // git reports the top folder with symlinks resolved (/private/var), the hooks folder may not be.
    let shown = std::fs::canonicalize(&p.hooks_dir).unwrap_or_else(|_| p.hooks_dir.clone());
    HookStatus {
        is_repo: true,
        installed: ours == HOOKS.len(),
        bounded: bounded == HOOKS.len(),
        foreign,
        hooks_dir: p.hooks_dir.to_string_lossy().into_owned(),
        files: HOOKS
            .iter()
            .map(|(n, _)| {
                format!(
                    "{}/{n}",
                    shown
                        .strip_prefix(&p.top)
                        .or_else(|_| p.hooks_dir.strip_prefix(&p.top))
                        .unwrap_or(&p.hooks_dir)
                        .to_string_lossy()
                        .replace('\\', "/")
                )
            })
            .collect(),
    }
}

/// Write `text` with LF endings by replacing `path` with a fresh temporary file: a link at `path` is replaced, never
/// written through. The folder must already have passed [`refuse_links_windows`].
#[cfg(not(unix))]
fn write_lf(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::Ordering;
    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let bytes = text.replace("\r\n", "\n").into_bytes();
    let dir = path
        .parent()
        .ok_or_else(|| format!("Could not write {}: no folder", path.display()))?;
    for _ in 0..16 {
        let temp = dir.join(format!(
            ".gate-{}-{}.tmp",
            std::process::id(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not write {}: {e}", path.display())),
        };
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(format!("Could not write {}: {e}", path.display()));
        }
        drop(file);
        if let Err(e) = std::fs::rename(&temp, path) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("Could not write {}: {e}", path.display()));
        }
        return Ok(());
    }
    Err(format!(
        "Could not write {}: no free temporary name",
        path.display()
    ))
}

/// Refuse `path` when it, or any folder between `root` and it, is a symbolic link or junction (a reparse point), so
/// gate files are never written or removed outside the repository's own Git folder.
#[cfg(windows)]
fn refuse_links_windows(root: &Path, path: &Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    let rel = path
        .strip_prefix(root)
        .map_err(|_| "The gate folder is outside the Git folder".to_string())?;
    let mut at = root.to_path_buf();
    let check = |p: &Path| -> Result<(), String> {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => Err(format!(
                "{} is a link or junction; Sequence will not write gate files through it",
                p.display()
            )),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not inspect {}: {e}", p.display())),
        }
    };
    check(&at)?;
    for part in rel.components() {
        at.push(part);
        check(&at)?;
    }
    Ok(())
}

#[cfg(all(not(unix), not(windows)))]
fn refuse_links_windows(_root: &Path, _path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn open_gate_dir_unix(path: &Path, create: bool) -> Result<std::fs::File, String> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    if !path.is_absolute() {
        return Err("The gate folder path must be absolute".into());
    }
    let fd = unsafe {
        libc::open(
            c"/".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(format!(
            "Could not open gate folder: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut dir = unsafe { std::fs::File::from_raw_fd(fd) };
    for part in path.components() {
        let std::path::Component::Normal(part) = part else {
            continue;
        };
        let name = CString::new(part.as_bytes())
            .map_err(|_| "The gate folder path contains a zero byte".to_string())?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW;
        let mut child = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
        if child < 0
            && create
            && std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound
        {
            if unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) } != 0
                && std::io::Error::last_os_error().kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(format!(
                    "Could not create gate folder: {}",
                    std::io::Error::last_os_error()
                ));
            }
            child = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
        }
        if child < 0 {
            return Err(format!(
                "Could not safely open gate folder: {}",
                std::io::Error::last_os_error()
            ));
        }
        dir = unsafe { std::fs::File::from_raw_fd(child) };
    }
    Ok(dir)
}

#[cfg(unix)]
fn write_gate_file_at_unix(
    dir: &std::fs::File,
    name: &str,
    text: &str,
    mode: u32,
) -> Result<(), String> {
    use std::ffi::CString;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::sync::atomic::Ordering;
    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = CString::new(name).map_err(|_| "The gate file name is invalid".to_string())?;
    let data = text.replace("\r\n", "\n");
    for _ in 0..16 {
        let temp = CString::new(format!(
            ".gate-{}-{}.tmp",
            std::process::id(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ))
        .unwrap();
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                temp.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                0o600,
            )
        };
        if fd < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists {
                continue;
            }
            return Err(format!(
                "Could not create gate configuration: {}",
                std::io::Error::last_os_error()
            ));
        }
        if unsafe { libc::fchmod(fd, mode as libc::mode_t) } != 0 {
            let error = std::io::Error::last_os_error();
            unsafe {
                libc::close(fd);
                libc::unlinkat(dir.as_raw_fd(), temp.as_ptr(), 0);
            }
            return Err(format!("Could not set gate file permissions: {error}"));
        }
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        if let Err(error) = file
            .write_all(data.as_bytes())
            .and_then(|_| file.sync_all())
        {
            drop(file);
            unsafe {
                libc::unlinkat(dir.as_raw_fd(), temp.as_ptr(), 0);
            }
            return Err(format!("Could not write gate configuration: {error}"));
        }
        drop(file);
        if unsafe {
            libc::renameat(
                dir.as_raw_fd(),
                temp.as_ptr(),
                dir.as_raw_fd(),
                name.as_ptr(),
            )
        } != 0
        {
            unsafe {
                libc::unlinkat(dir.as_raw_fd(), temp.as_ptr(), 0);
            }
            return Err(format!(
                "Could not install gate configuration: {}",
                std::io::Error::last_os_error()
            ));
        }
        dir.sync_all()
            .map_err(|e| format!("Could not sync gate folder: {e}"))?;
        return Ok(());
    }
    Err("Could not allocate a temporary gate configuration file".into())
}

#[cfg(unix)]
fn rename_gate_file_at_unix(
    common: &Path,
    subdir: &str,
    from: &str,
    to: &str,
) -> Result<(), String> {
    use std::ffi::CString;
    use std::os::fd::AsRawFd;
    let dir = open_gate_dir_unix(&common.join(subdir), false)?;
    let from = CString::new(from).map_err(|_| "The gate result file name is invalid")?;
    let to = CString::new(to).map_err(|_| "The gate result file name is invalid")?;
    // linkat is atomic and fails if the claim name already exists; unlike renameat it cannot overwrite
    // an unresolved claim left by an earlier process with a reused PID/counter.
    if unsafe {
        libc::linkat(
            dir.as_raw_fd(),
            from.as_ptr(),
            dir.as_raw_fd(),
            to.as_ptr(),
            0,
        )
    } != 0
    {
        return Err(format!(
            "Could not claim gate result: {}",
            std::io::Error::last_os_error()
        ));
    }
    if unsafe { libc::unlinkat(dir.as_raw_fd(), from.as_ptr(), 0) } != 0 {
        let error = std::io::Error::last_os_error();
        if unsafe { libc::unlinkat(dir.as_raw_fd(), to.as_ptr(), 0) } != 0 {
            return Err(format!(
                "Gate result claim is incomplete and needs review: {error}"
            ));
        }
        return Err(format!("Could not finish gate result claim: {error}"));
    }
    dir.sync_all()
        .map_err(|e| format!("Could not sync gate result claim: {e}"))?;
    Ok(())
}

#[cfg(unix)]
fn unlink_file_at_dir_unix(dir_path: &Path, name: &str) -> Result<(), String> {
    use std::ffi::CString;
    use std::os::fd::AsRawFd;
    let dir = open_gate_dir_unix(dir_path, false)?;
    let name = CString::new(name).map_err(|_| "The gate result file name is invalid")?;
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(format!(
            "Could not remove gate result: {}",
            std::io::Error::last_os_error()
        ));
    }
    dir.sync_all()
        .map_err(|e| format!("Could not sync gate result removal: {e}"))?;
    Ok(())
}

#[cfg(unix)]
fn unlink_gate_file_at_unix(common: &Path, subdir: &str, name: &str) -> Result<(), String> {
    unlink_file_at_dir_unix(&common.join(subdir), name)
}

/// Install both hooks and write the gate list. `confirm` must be true: the caller asks the user first.
pub fn hook_install(project: &Path, gates: &[Gate], confirm: bool) -> Result<HookStatus, String> {
    install(project, gates, confirm, None)
}

/// Install v2 hooks that execute through the absolute bundled `seqd` path. The helper must exist now; the generated
/// hook then fails closed if that path is later removed or relocated.
pub fn hook_install_bounded(
    project: &Path,
    gates: &[Gate],
    confirm: bool,
    seqd: &Path,
) -> Result<HookStatus, String> {
    {
        if !seqd.is_file() {
            return Err(format!(
                "The bundled seqd helper is missing at {}",
                seqd.display()
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if std::fs::metadata(seqd)
                .map_err(|e| format!("Could not inspect the seqd helper: {e}"))?
                .permissions()
                .mode()
                & 0o111
                == 0
            {
                return Err("The bundled seqd helper is not executable".into());
            }
        }
        install(project, gates, confirm, Some(seqd))
    }
}

fn install(
    project: &Path,
    gates: &[Gate],
    confirm: bool,
    seqd: Option<&Path>,
) -> Result<HookStatus, String> {
    if !confirm {
        return Err("Installing git hooks needs the user's confirmation".into());
    }
    let p = git_paths(project)?;
    let st = hook_status(project);
    if !st.foreign.is_empty() {
        return Err(format!(
            "This repository already has its own {} hook. Sequence will not replace it.",
            st.foreign.join(" and ")
        ));
    }
    #[cfg(unix)]
    {
        let common = std::fs::canonicalize(&p.common_dir)
            .map_err(|e| format!("Could not resolve Git common folder: {e}"))?;
        open_gate_dir_unix(&common.join("sequence-gates/runs"), true)?;
    }
    #[cfg(not(unix))]
    {
        let runs = p.common_dir.join("sequence-gates").join("runs");
        refuse_links_windows(&p.common_dir, &runs)?;
        std::fs::create_dir_all(&runs).map_err(|e| e.to_string())?;
        refuse_links_windows(&p.common_dir, &runs)?;
        refuse_links_windows(&p.top, &p.hooks_dir)?;
    }
    std::fs::create_dir_all(&p.hooks_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let hooks_dir = {
        let canonical = std::fs::canonicalize(&p.hooks_dir)
            .map_err(|e| format!("Could not resolve Git hooks folder: {e}"))?;
        open_gate_dir_unix(&canonical, false)?
    };
    for (name, event) in HOOKS {
        let script = match seqd {
            Some(path) => hook_script_bounded(event, path)?,
            None => hook_script(event),
        };
        #[cfg(unix)]
        {
            write_gate_file_at_unix(&hooks_dir, name, &script, 0o755)?;
        }
        #[cfg(not(unix))]
        {
            write_lf(&p.hooks_dir.join(name), &script)?;
        }
    }
    sync_config(project, gates)?;
    Ok(hook_status(project))
}

/// Rewrite the gate list the hooks read. A no-op until the hooks are installed.
pub fn sync_config(project: &Path, gates: &[Gate]) -> Result<(), String> {
    let p = git_paths(project)?;
    #[cfg(not(unix))]
    let dir = p.common_dir.join("sequence-gates");
    #[cfg(unix)]
    {
        let common = std::fs::canonicalize(&p.common_dir)
            .map_err(|e| format!("Could not resolve Git common folder: {e}"))?;
        let dir = match open_gate_dir_unix(&common.join("sequence-gates"), false) {
            Ok(dir) => dir,
            Err(error) if error.contains("No such file or directory") => return Ok(()),
            Err(error) => return Err(error),
        };
        write_gate_file_at_unix(&dir, "gates.tsv", &config_tsv(gates), 0o600)
    }
    #[cfg(not(unix))]
    {
        refuse_links_windows(&p.common_dir, &dir)?;
        if !dir.exists() {
            return Ok(());
        }
        write_lf(&dir.join("gates.tsv"), &config_tsv(gates))
    }
}

/// Delete the hooks we wrote (never anything else) and the gate list.
pub fn hook_remove(project: &Path) -> Result<HookStatus, String> {
    let p = git_paths(project)?;
    for (name, _) in HOOKS {
        let f = p.hooks_dir.join(name);
        if is_ours(&f) {
            #[cfg(unix)]
            {
                let hooks_dir = std::fs::canonicalize(&p.hooks_dir)
                    .map_err(|e| format!("Could not resolve Git hooks folder: {e}"))?;
                unlink_file_at_dir_unix(&hooks_dir, name)?;
            }
            #[cfg(not(unix))]
            {
                refuse_links_windows(&p.top, &p.hooks_dir)?;
                std::fs::remove_file(&f).map_err(|e| e.to_string())?;
            }
        }
    }
    #[cfg(unix)]
    {
        let common = std::fs::canonicalize(&p.common_dir);
        if let Ok(common) = common {
            let _ = unlink_gate_file_at_unix(&common, "sequence-gates", "gates.tsv");
        }
    }
    #[cfg(not(unix))]
    {
        let dir = p.common_dir.join("sequence-gates");
        if refuse_links_windows(&p.common_dir, &dir).is_ok() {
            let _ = std::fs::remove_file(dir.join("gates.tsv"));
        }
    }
    Ok(hook_status(project))
}

fn parse_record(text: &str) -> Option<NewGateRun> {
    let (head, out) = text.split_once("\n--\n").unwrap_or((text, ""));
    let get = |k: &str| {
        head.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string))
    };
    let event = get("event")?;
    if get("version").as_deref() == Some("2") {
        let outcome = get("outcome")?;
        if !matches!(outcome.as_str(), "pass" | "fail" | "timeout" | "error") {
            return None;
        }
        let exit_code = get("exit").and_then(|s| {
            let s = s.trim();
            (!s.is_empty() && s != "none")
                .then(|| s.parse().ok())
                .flatten()
        });
        let blocked = match get("blocked")?.as_str() {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let duration_ms = get("ms")?.trim().parse().ok()?;
        return Some(NewGateRun {
            gate_id: get("gate")?,
            event,
            branch: get("branch")?,
            sha: get("sha").unwrap_or_default(),
            exit_code,
            outcome,
            blocked,
            duration_ms,
            output: out.trim_end().to_string(),
            source: "hook".into(),
            at: 0,
        });
    }
    let code: i32 = get("exit")?.trim().parse().ok()?;
    let secs: i64 = get("secs").and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let blocking = get("block").as_deref() == Some("1") && event == "push";
    let outcome = match code {
        0 => "pass",
        124 => "timeout",
        _ => "fail",
    };
    Some(NewGateRun {
        gate_id: get("gate")?,
        event,
        branch: get("branch")?,
        sha: get("sha").unwrap_or_default(),
        exit_code: Some(code),
        outcome: outcome.into(),
        blocked: code != 0 && blocking,
        duration_ms: secs * 1000,
        output: out.trim_end().to_string(),
        source: "hook".into(),
        at: 0,
    })
}

const GATE_CONFIG_MAX: usize = 1024 * 1024;
const GATE_RECORD_MAX: usize = 16 * 1024;
static HOOK_RECORD_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const GATE_INGEST_BATCH_MAX: usize = 100;
const GATE_INGEST_SCAN_MAX: usize = 4096;
const GATE_INGEST_CURSOR_MAX: usize = 16;
struct IngestCursor {
    entries: crate::sync::Mutex<Option<std::fs::ReadDir>>,
    ingest: crate::sync::Mutex<()>,
    pending_claim: crate::sync::Mutex<Option<std::ffi::OsString>>,
}
type GateIngestCursorMap = std::collections::HashMap<PathBuf, (std::sync::Arc<IngestCursor>, u64)>;
type GateIngestCursorStore = crate::sync::Mutex<GateIngestCursorMap>;
static GATE_INGEST_CURSORS: std::sync::OnceLock<GateIngestCursorStore> = std::sync::OnceLock::new();
static GATE_INGEST_CURSOR_TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Open a gate config or spool result without following a final symlink, reject anything that is not a regular file,
/// and stop after max + 1 bytes. On Unix, nonblocking open also makes a swapped FIFO harmless.
fn read_gate_file(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let resolved = resolve_gate_file(path, None)?;
    read_resolved_gate_file(&resolved, max)
}

fn read_gate_file_beneath(path: &Path, root: &Path, max: usize) -> Result<Vec<u8>, String> {
    let resolved = resolve_gate_file(path, Some(root))?;
    read_resolved_gate_file(&resolved, max)
}

fn resolve_gate_file(path: &Path, root: Option<&Path>) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .ok_or_else(|| "The gate path does not name a file".to_string())?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let canonical_parent =
        std::fs::canonicalize(parent).map_err(|e| format!("Could not resolve gate folder: {e}"))?;
    if let Some(root) = root {
        let root = std::fs::canonicalize(root)
            .map_err(|e| format!("Could not resolve Git common folder: {e}"))?;
        if !canonical_parent.starts_with(root) {
            return Err("The gate file is outside the Git common folder".into());
        }
    }
    Ok(canonical_parent.join(name))
}

fn read_resolved_gate_file(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;

    #[cfg(unix)]
    let file = open_gate_file_unix(path)?;

    #[cfg(windows)]
    let file = open_gate_file_windows(path)?;

    #[cfg(not(any(unix, windows)))]
    let file = std::fs::File::open(path).map_err(|e| format!("Could not open gate file: {e}"))?;

    if !file
        .metadata()
        .map_err(|e| format!("Could not inspect gate file: {e}"))?
        .is_file()
    {
        return Err("The gate path is not a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read gate file: {e}"))?;
    if bytes.len() > max {
        return Err("The gate file exceeds its size limit".into());
    }
    Ok(bytes)
}

#[cfg(unix)]
fn open_gate_file_unix(path: &Path) -> Result<std::fs::File, String> {
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;

    let name = path
        .file_name()
        .ok_or_else(|| "The gate path does not name a file".to_string())?;
    let canonical_parent = path
        .parent()
        .ok_or_else(|| "The gate path does not name a file".to_string())?;
    let mut dir = {
        let fd = unsafe {
            libc::open(
                c"/".as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!(
                "Could not open gate root: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `open` returned a new owned descriptor, transferred to File exactly once.
        unsafe { std::fs::File::from_raw_fd(fd) }
    };
    let parts: Vec<_> = canonical_parent
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            std::path::Component::RootDir => None,
            _ => None,
        })
        .collect();
    for part in parts.iter() {
        let name = CString::new(part.as_bytes())
            .map_err(|_| "The gate file path contains a zero byte".to_string())?;
        let flags = libc::O_RDONLY
            | libc::O_DIRECTORY
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | libc::O_NONBLOCK;
        let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(format!(
                "Could not open gate file: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `openat` returned a new owned descriptor, transferred to File exactly once.
        let opened = unsafe { std::fs::File::from_raw_fd(fd) };
        dir = opened;
    }
    let name = CString::new(name.as_bytes())
        .map_err(|_| "The gate file path contains a zero byte".to_string())?;
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(format!(
            "Could not open gate file: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: `openat` returned a new owned descriptor, transferred to File exactly once.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

#[cfg(windows)]
fn open_gate_file_windows(path: &Path) -> Result<std::fs::File, String> {
    use std::os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    };
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    let expected = path.to_path_buf();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| format!("Could not open gate file: {e}"))?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("Could not inspect gate file: {e}"))?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("The gate file is a reparse point".into());
    }
    // Compare the final handle path with the canonical path resolved before opening. If a parent reparse point moved
    // between those operations, the opened file resolves elsewhere and is refused.
    let handle_path = final_path_windows(file.as_raw_handle())?;
    let expected = normalize_windows_path(expected);
    let handle_path = normalize_windows_path(handle_path);
    if !expected.eq_ignore_ascii_case(&handle_path) {
        return Err("The gate file path changed while it was opened".into());
    }
    Ok(file)
}

/// Open `path` (an absolute, already canonical path) for reading on Windows and check the handle actually opened: not a
/// reparse point itself, and its final path is `path`, so a link or junction swapped in after the path was checked
/// is refused. The app's rooted previews read their files through this too.
#[cfg(windows)]
pub fn open_checked_windows(path: &Path) -> Result<std::fs::File, String> {
    open_gate_file_windows(path)
}

#[cfg(windows)]
fn final_path_windows(handle: std::os::windows::io::RawHandle) -> Result<PathBuf, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(
            file: *mut std::ffi::c_void,
            path: *mut u16,
            length: u32,
            flags: u32,
        ) -> u32;
    }
    let needed = unsafe { GetFinalPathNameByHandleW(handle, std::ptr::null_mut(), 0, 0) };
    if needed == 0 || needed > 32_768 {
        return Err("Could not resolve the opened gate file".into());
    }
    let mut buffer = vec![0u16; needed as usize + 1];
    let written =
        unsafe { GetFinalPathNameByHandleW(handle, buffer.as_mut_ptr(), buffer.len() as u32, 0) };
    if written == 0 || written as usize >= buffer.len() {
        return Err("Could not resolve the opened gate file".into());
    }
    buffer.truncate(written as usize);
    Ok(PathBuf::from(OsString::from_wide(&buffer)))
}

#[cfg(windows)]
fn normalize_windows_path(path: PathBuf) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix("\\\\?\\")
        .unwrap_or(text.as_ref())
        .replace('/', "\\")
}

fn configured_gate(project: &Path, id: &str, event: &str) -> Result<(GitPaths, Gate), String> {
    let (paths, gates) = configured_gates(project, event)?;
    let gate = gates
        .into_iter()
        .find(|gate| gate.id == id)
        .ok_or_else(|| "The saved gate is no longer enabled".to_string())?;
    Ok((paths, gate))
}

fn configured_gates(project: &Path, event: &str) -> Result<(GitPaths, Vec<Gate>), String> {
    let paths = git_paths(project)?;
    let config = paths.common_dir.join("sequence-gates").join("gates.tsv");
    let bytes = read_gate_file_beneath(&config, &paths.common_dir, GATE_CONFIG_MAX)
        .map_err(|e| format!("The saved gate configuration is unavailable: {e}"))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| "The saved gate configuration is not UTF-8".to_string())?;
    let mut found = Vec::new();
    let mut ids = std::collections::HashSet::new();
    if text.lines().count() > 2048 {
        return Err("The saved gate configuration has too many entries".into());
    }
    for line in text.lines() {
        let fields: Vec<&str> = line.splitn(7, '\t').collect();
        if fields.len() != 7 {
            return Err("The saved gate configuration has an invalid row".into());
        }
        let blocking = match fields[4] {
            "0" => false,
            "1" => true,
            _ => return Err("The saved gate blocking flag is invalid".into()),
        };
        let gate = Gate {
            id: fields[0].into(),
            event: fields[1].into(),
            branch: fields[2].into(),
            timeout_secs: fields[3]
                .parse()
                .map_err(|_| "The saved gate timeout is invalid".to_string())?,
            blocking,
            name: fields[5].into(),
            command: fields[6].into(),
            enabled: true,
            run_on_settle: false,
        }
        .validated()?;
        if !ids.insert(gate.id.clone()) {
            return Err("The saved gate id appears more than once".into());
        }
        if gate.event == event {
            found.push(gate);
        }
    }
    Ok((paths, found))
}

fn write_hook_record(paths: &GitPaths, run: &NewGateRun) -> Result<(), String> {
    #[cfg(not(unix))]
    use std::io::Write;
    #[cfg(not(unix))]
    use std::sync::atomic::Ordering;
    #[cfg(unix)]
    {
        write_hook_record_unix(paths, run)
    }
    #[cfg(not(unix))]
    {
        let dir = paths.common_dir.join("sequence-gates").join("runs");
        refuse_links_windows(&paths.common_dir, &dir)?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not create gate result folder: {e}"))?;
        refuse_links_windows(&paths.common_dir, &dir)?;
        let data = format!(
            "version=2\ngate={}\nevent={}\nbranch={}\nsha={}\nexit={}\noutcome={}\nblocked={}\nms={}\n--\n{}\n",
            run.gate_id,
            run.event,
            run.branch,
            run.sha,
            run.exit_code
                .map_or_else(|| "none".into(), |c| c.to_string()),
            run.outcome,
            u8::from(run.blocked),
            run.duration_ms,
            run.output.trim_end(),
        );
        for _ in 0..16 {
            let seq = HOOK_RECORD_SEQ.fetch_add(1, Ordering::Relaxed);
            let stem = format!("{}-{}-{seq}-{}", now(), std::process::id(), run.gate_id);
            let tmp = dir.join(format!("{stem}.tmp"));
            let record = dir.join(format!("{stem}.rec"));
            let mut file = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
            {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Could not create gate result: {e}")),
            };
            if let Err(e) = file
                .write_all(data.as_bytes())
                .and_then(|_| file.sync_all())
            {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("Could not save gate result: {e}"));
            }
            drop(file);
            if let Err(e) = std::fs::rename(&tmp, &record) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("Could not finish gate result: {e}"));
            }
            return Ok(());
        }
        Err("Could not allocate a unique gate result file".into())
    }
}

#[cfg(unix)]
fn write_hook_record_unix(paths: &GitPaths, run: &NewGateRun) -> Result<(), String> {
    use std::ffi::CString;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::sync::atomic::Ordering;

    let common = std::fs::canonicalize(&paths.common_dir)
        .map_err(|e| format!("Could not resolve Git common folder: {e}"))?;
    let gate_dir = open_gate_dir_unix(&common.join("sequence-gates/runs"), true)?;
    let data = format!(
        "version=2\ngate={}\nevent={}\nbranch={}\nsha={}\nexit={}\noutcome={}\nblocked={}\nms={}\n--\n{}\n",
        run.gate_id,
        run.event,
        run.branch,
        run.sha,
        run.exit_code
            .map_or_else(|| "none".into(), |c| c.to_string()),
        run.outcome,
        u8::from(run.blocked),
        run.duration_ms,
        run.output.trim_end(),
    );
    for _ in 0..16 {
        let seq = HOOK_RECORD_SEQ.fetch_add(1, Ordering::Relaxed);
        let stem = format!("{}-{}-{seq}-{}", now(), std::process::id(), run.gate_id);
        let tmp_name = CString::new(format!("{stem}.tmp")).unwrap();
        let rec_name = CString::new(format!("{stem}.rec")).unwrap();
        let fd = unsafe {
            libc::openat(
                gate_dir.as_raw_fd(),
                tmp_name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                0o600,
            )
        };
        if fd < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists {
                continue;
            }
            return Err(format!(
                "Could not create gate result: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        if let Err(e) = file
            .write_all(data.as_bytes())
            .and_then(|_| file.sync_all())
        {
            drop(file);
            unsafe {
                libc::unlinkat(gate_dir.as_raw_fd(), tmp_name.as_ptr(), 0);
            }
            return Err(format!("Could not save gate result: {e}"));
        }
        drop(file);
        if unsafe {
            libc::renameat(
                gate_dir.as_raw_fd(),
                tmp_name.as_ptr(),
                gate_dir.as_raw_fd(),
                rec_name.as_ptr(),
            )
        } != 0
        {
            unsafe {
                libc::unlinkat(gate_dir.as_raw_fd(), tmp_name.as_ptr(), 0);
            }
            return Err(format!(
                "Could not finish gate result: {}",
                std::io::Error::last_os_error()
            ));
        }
        gate_dir
            .sync_all()
            .map_err(|e| format!("Could not sync gate result folder: {e}"))?;
        return Ok(());
    }
    Err("Could not allocate a unique gate result file".into())
}

/// Execute one configured gate from a generated v2 hook and write its bounded result to the hook spool.
pub fn run_hook_gate(
    project: &Path,
    id: &str,
    event: &str,
    branch: &str,
    sha: &str,
) -> Result<NewGateRun, String> {
    {
        if branch.chars().any(char::is_control) || sha.chars().any(char::is_control) {
            return Err("The hook branch or commit id contains a control character".into());
        }
        let (paths, gate) = configured_gate(project, id, event)?;
        let mut run = run_gate(&paths.top, &gate, branch)?;
        run.sha = sha.into();
        run.source = "hook".into();
        run.blocked = run.outcome != "pass" && run.event == "push" && gate.blocking;
        write_hook_record(&paths, &run)?;
        Ok(run)
    }
}

/// Execute all configured gates for a hook event. The generated v2 shell never reads or iterates the config file;
/// this helper opens it once through the bounded, no-follow reader and performs matching here.
pub fn run_hook_event(
    project: &Path,
    event: &str,
    branch: &str,
    sha: &str,
) -> Result<(bool, String), String> {
    {
        if !matches!(event, "push" | "merge") {
            return Err("Unknown gate hook event".into());
        }
        if branch.chars().any(char::is_control) || sha.chars().any(char::is_control) {
            return Err("The hook branch or commit id contains a control character".into());
        }
        let (paths, gates) = configured_gates(project, event)?;
        let mut blocked = false;
        let mut output = String::new();
        for gate in gates {
            if !gate_branch_matches(&gate.branch, branch)? {
                continue;
            }
            let mut run = run_gate(&paths.top, &gate, branch)?;
            run.sha = sha.into();
            run.source = "hook".into();
            run.blocked = run.outcome != "pass" && event == "push" && gate.blocking;
            blocked |= run.blocked;
            if run.outcome != "pass" {
                let detail = format!("Gate {} failed on {}: {}\n", gate.name, branch, run.output);
                let room = 4000usize.saturating_sub(output.chars().count());
                output.extend(detail.chars().take(room));
            }
            write_hook_record(&paths, &run)?;
        }
        Ok((blocked, output))
    }
}

/// `fnmatch(pattern, branch, 0)` where libc has none: `*` (also across `/`), `?`, `[...]` with ranges and `!`/`^`
/// negation, and `\` escapes. A malformed bracket matches itself literally, as fnmatch does.
#[cfg(not(unix))]
pub(crate) fn gate_branch_matches(pattern: &str, branch: &str) -> Result<bool, String> {
    if pattern.contains('\0') {
        return Err("The saved gate branch pattern is invalid".into());
    }
    if branch.contains('\0') {
        return Err("The hook branch is invalid".into());
    }
    fn class(p: &[char], c: char) -> Option<(bool, usize)> {
        // p[0] == '['; returns (matched, length of the bracket expression)
        let mut i = 1;
        let negate = matches!(p.get(i), Some('!') | Some('^'));
        if negate {
            i += 1;
        }
        let mut hit = false;
        let mut first = true;
        while i < p.len() {
            if p[i] == ']' && !first {
                return Some((hit != negate, i + 1));
            }
            first = false;
            let mut lo = p[i];
            if lo == '\\' && i + 1 < p.len() {
                i += 1;
                lo = p[i];
            }
            if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
                let mut hi = p[i + 2];
                let mut step = 3;
                if hi == '\\' && i + 3 < p.len() {
                    hi = p[i + 3];
                    step = 4;
                }
                hit |= lo <= c && c <= hi;
                i += step;
            } else {
                hit |= lo == c;
                i += 1;
            }
        }
        None
    }
    fn go(p: &[char], s: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|k| go(&p[1..], &s[k..])),
            Some('?') => !s.is_empty() && go(&p[1..], &s[1..]),
            Some('[') => match (s.first(), class(p, *s.first().unwrap_or(&'\0'))) {
                (Some(_), Some((true, n))) => go(&p[n..], &s[1..]),
                (Some(_), Some((false, _))) | (None, _) => false,
                (Some(c), None) => *c == '[' && go(&p[1..], &s[1..]),
            },
            Some('\\') if p.len() > 1 => s.first() == Some(&p[1]) && go(&p[2..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = branch.chars().collect();
    Ok(go(&p, &s))
}

#[cfg(all(test, not(unix)))]
mod branch_match_tests {
    use super::gate_branch_matches as m;

    #[test]
    fn branch_patterns_match_like_fnmatch_without_flags() {
        for (pattern, branch, want) in [
            ("main", "main", true),
            ("main", "mainline", false),
            ("*", "feature/x", true),
            ("release/*", "release/1.2", true),
            ("release/*", "release", false),
            ("v?.?", "v1.2", true),
            ("v?.?", "v1.23", false),
            ("feat-[a-c]*", "feat-b-thing", true),
            ("feat-[!a-c]*", "feat-b-thing", false),
            ("feat-[^a-c]*", "feat-z", true),
            ("[]]x", "]x", true),
            ("a\\*b", "a*b", true),
            ("a\\*b", "axb", false),
            ("[oops", "[oops", true),
        ] {
            assert_eq!(m(pattern, branch).unwrap(), want, "{pattern} vs {branch}");
        }
    }
}

#[cfg(unix)]
pub(crate) fn gate_branch_matches(pattern: &str, branch: &str) -> Result<bool, String> {
    use std::ffi::CString;
    let pattern = CString::new(pattern).map_err(|_| "The saved gate branch pattern is invalid")?;
    let branch = CString::new(branch).map_err(|_| "The hook branch is invalid")?;
    Ok(unsafe { libc::fnmatch(pattern.as_ptr(), branch.as_ptr(), 0) } == 0)
}

fn get_ingest_cursor(dir: &Path) -> Result<std::sync::Arc<IngestCursor>, String> {
    let cursors = GATE_INGEST_CURSORS.get_or_init(|| crate::sync::Mutex::new(Default::default()));
    let key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let tick = GATE_INGEST_CURSOR_TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    {
        let mut map = cursors.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cursor, last_used)) = map.get_mut(&key) {
            *last_used = tick;
            return Ok(cursor.clone());
        }
    }
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("Could not list gate results: {e}"))?;
    let new_cursor = std::sync::Arc::new(IngestCursor {
        entries: crate::sync::Mutex::new(Some(entries)),
        ingest: crate::sync::Mutex::new(()),
        pending_claim: crate::sync::Mutex::new(None),
    });
    let mut map = cursors.lock().unwrap_or_else(|e| e.into_inner());
    let cursor = map
        .entry(key.clone())
        .or_insert_with(|| (new_cursor, tick))
        .0
        .clone();
    if let Some((_, last_used)) = map.get_mut(&key) {
        *last_used = tick;
    }
    while map.len() > GATE_INGEST_CURSOR_MAX {
        let oldest = map
            .iter()
            .filter(|(path, _)| **path != key)
            .filter(|(_, (cursor, _))| std::sync::Arc::strong_count(cursor) == 1)
            .min_by_key(|(_, (_, last_used))| *last_used)
            .map(|(path, _)| path.clone());
        let Some(oldest) = oldest else {
            map.remove(&key);
            return Err("Too many gate result folders are being ingested concurrently".into());
        };
        map.remove(&oldest);
    }
    Ok(cursor)
}

fn next_record_batch(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let cursor = get_ingest_cursor(dir)?;
    let mut selected = Vec::with_capacity(GATE_INGEST_BATCH_MAX);
    let mut scanned = 0;
    {
        let mut entries = cursor.entries.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = cursor
            .pending_claim
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(name) = pending.as_ref() {
            if dir.join(name).symlink_metadata().is_ok() {
                return Err("An unfinished gate-result claim needs review: it may have been stored before the app stopped. Inspect the matching gate history; restore the .processing file to .rec only if it is not already recorded, or remove it if it is. The app will not replay it automatically.".into());
            }
            *pending = None;
            *entries = None;
        }
        if entries.is_none() {
            let Ok(reopened) = std::fs::read_dir(dir) else {
                return Ok(selected);
            };
            *entries = Some(reopened);
        }
        let iterator = entries.as_mut().expect("directory iterator was reopened");
        let mut exhausted = false;
        while scanned < GATE_INGEST_SCAN_MAX && selected.len() < GATE_INGEST_BATCH_MAX {
            let Some(entry) = iterator.next() else {
                exhausted = true;
                break;
            };
            scanned += 1;
            let Ok(entry) = entry else { continue };
            if entry.file_name().to_string_lossy().ends_with(".processing") {
                *pending = Some(entry.file_name());
                return Err("An unfinished gate-result claim needs review: it may have been stored before the app stopped. Inspect that .processing file and the gate history, then restore it to .rec only if it is not already recorded.".into());
            }
            if entry.path().extension().is_some_and(|x| x == "rec") {
                selected.push(entry.path());
            }
        }
        if exhausted {
            *entries = None;
        }
    }
    Ok(selected)
}

/// Move the hooks' result files into the store; returns how many were recorded. Files that cannot
/// be read as a record are left alone.
pub fn ingest(store: &Store, project_key: &str, project: &Path) -> Result<usize, String> {
    let p = git_paths(project)?;
    let common = std::fs::canonicalize(&p.common_dir)
        .map_err(|e| format!("Could not resolve Git common folder: {e}"))?;
    let dir = p.common_dir.join("sequence-gates").join("runs");
    let lock_cursor = match get_ingest_cursor(&dir) {
        Ok(cursor) => cursor,
        Err(_) if !dir.exists() => return Ok(0),
        Err(error) => return Err(error),
    };
    let _ingest_guard = lock_cursor.ingest.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(not(unix))]
    refuse_links_windows(&p.common_dir, &dir)?;
    let mut files = next_record_batch(&dir)?;
    files.sort();
    let mut n = 0;
    for f in files {
        let original_name = f
            .file_name()
            .ok_or_else(|| "A gate result path has no file name".to_string())?;
        let original_name = original_name
            .to_str()
            .ok_or_else(|| "A gate result file name is not valid text".to_string())?;
        let claim_name = format!(
            ".gate-ingest-{}-{}.processing",
            std::process::id(),
            HOOK_RECORD_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        #[cfg(unix)]
        if let Err(error) =
            rename_gate_file_at_unix(&common, "sequence-gates/runs", original_name, &claim_name)
        {
            *lock_cursor
                .pending_claim
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(claim_name.into());
            return Err(error);
        }
        #[cfg(not(unix))]
        {
            // The record is claimed by its path; links in the result folder were refused above.
            let _ = original_name;
            let claimed = f.with_file_name(&claim_name);
            std::fs::hard_link(&f, &claimed)
                .map_err(|e| format!("Could not claim gate result: {e}"))?;
            if let Err(error) = std::fs::remove_file(&f) {
                let _ = std::fs::remove_file(&claimed);
                return Err(format!("Could not finish gate result claim: {error}"));
            }
        }
        let claimed = f.with_file_name(&claim_name);
        let restore = || {
            #[cfg(unix)]
            let _ = rename_gate_file_at_unix(
                &common,
                "sequence-gates/runs",
                &claim_name,
                original_name,
            );
            #[cfg(not(unix))]
            let _ = std::fs::rename(&claimed, &f);
        };
        let at = std::fs::metadata(&claimed)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or_else(now);
        let Some(mut run) = read_gate_file_beneath(&claimed, &common, GATE_RECORD_MAX)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|t| parse_record(&t))
        else {
            restore();
            continue;
        };
        run.at = at;
        if let Err(error) = store.gate_record_run(project_key, &run) {
            restore();
            return Err(error);
        }
        #[cfg(unix)]
        let removed = unlink_gate_file_at_unix(&common, "sequence-gates/runs", &claim_name);
        #[cfg(not(unix))]
        let removed = std::fs::remove_file(&claimed).map_err(|e| e.to_string());
        if let Err(error) = removed {
            *lock_cursor
                .pending_claim
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(claim_name.into());
            return Err(format!(
                "Gate result was stored, but spool cleanup could not be durably confirmed; inspect gate history before retrying. The app will not replay this claim automatically: {error}"
            ));
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
fn tail_text(path: &Path) -> String {
    // Four bytes a character plus a partial first character is enough for the 4,000-character cap.
    let t = String::from_utf8_lossy(&crate::fsx::read_tail(path, 4000 * 4 + 3)).into_owned();
    tail_text_string(&t)
}

/// Run one gate's command now in the project folder (the "Run now" button) and record it.
/// Runs through the same shell as the hook: `sh -c`, and on Windows git's own `sh.exe` (started by git itself, as a
/// one-off `!` alias, so the shell and its PATH are the ones a hook gets; `cmd` reads POSIX commands differently, so
/// one gate would pass on push and fail here). A timeout kills the command and its children.
pub fn run_gate_now(
    store: &Store,
    project_key: &str,
    dir: &Path,
    gate: &Gate,
    branch: &str,
) -> Result<GateRun, String> {
    let run = run_gate(dir, gate, branch)?;
    let id = store.gate_record_run(project_key, &run)?;
    store
        .gate_runs(project_key, 1)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "run was not stored".into())
}

/// Run one gate's command and return the result without storing it, so a caller can run a slow command
/// without holding the store.
pub fn run_gate(dir: &Path, gate: &Gate, branch: &str) -> Result<NewGateRun, String> {
    let g = gate.validated()?;
    const OUTPUT_MAX: usize = 64 * 1024;
    let mut cmd;
    #[cfg(windows)]
    {
        cmd = Command::new("git");
        cmd.arg("-c")
            .arg(format!("alias.sequence-gate=!{}", g.command))
            .arg("sequence-gate");
    }
    #[cfg(not(windows))]
    {
        cmd = Command::new("sh");
        cmd.arg("-c").arg(&g.command);
    }
    let t0 = Instant::now();
    let at = now();
    hide_console(&mut cmd);
    cmd.current_dir(dir);
    let bounded =
        crate::process::run_bounded(cmd, Duration::from_secs(g.timeout_secs as u64), OUTPUT_MAX);
    let (code, outcome, output) = match bounded {
        Err(e) => (None, "error", format!("Could not start: {e}")),
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            if !out.stderr.is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&String::from_utf8_lossy(&out.stderr));
            }
            let status = if out.timed_out {
                "timeout"
            } else if out.truncated {
                "fail"
            } else if out.success() {
                "pass"
            } else {
                "fail"
            };
            if out.timed_out {
                text.push_str(&format!("\nStopped after {} seconds.", g.timeout_secs));
            } else if out.truncated {
                text.push_str(&format!(
                    "\nStopped after output exceeded {OUTPUT_MAX} bytes."
                ));
            }
            (out.code, status, text)
        }
    };
    let output = tail_text_string(&output);
    let sha = {
        let mut c = Command::new("git");
        hide_console(&mut c);
        c.arg("-C").arg(dir).args(["rev-parse", "HEAD"]);
        crate::process::run_bounded(c, Duration::from_secs(10), 4096)
            .ok()
            .filter(|o| o.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    Ok(NewGateRun {
        gate_id: g.id.clone(),
        event: g.event.clone(),
        branch: branch.to_string(),
        sha,
        exit_code: code,
        outcome: outcome.into(),
        blocked: false,
        duration_ms: t0.elapsed().as_millis() as i64,
        output,
        source: "manual".into(),
        at,
    })
}

/// Runs a separately opted-in gate at run settlement. The stored gate keeps its push/merge trigger;
/// only this result is labeled `settle`, so existing hook behavior and history remain distinct.
pub fn run_settle_check(dir: &Path, gate: &Gate) -> Result<NewGateRun, String> {
    let mut run = run_gate(dir, gate, "settle")?;
    run.event = "settle".into();
    run.source = "settle".into();
    run.blocked = false;
    Ok(run)
}

fn tail_text_string(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(60);
    let s = lines[start..].join("\n");
    let chars: Vec<char> = s.chars().collect();
    chars[chars.len().saturating_sub(4000)..].iter().collect()
}

#[cfg(test)]
mod tail_tests {
    use super::*;

    /// The folders git names are in the form the project was given, so one is found inside another. git resolves the
    /// top folder to its real path: through a symlinked folder (macOS's /var), or on Windows a short 8.3 name
    /// (C:\Users\RUNNER~1), it named the top folder in another form than the hooks folder it gave relative to the
    /// project, and every gate install refused with "The gate folder is outside the Git folder".
    #[cfg(unix)]
    #[test]
    fn git_paths_are_in_the_form_the_project_was_given() {
        let base = std::env::temp_dir().join(format!("seq-gate-form-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("real");
        std::fs::create_dir_all(real.join("repo/sub")).unwrap();
        std::os::unix::fs::symlink(&real, base.join("alias")).unwrap();
        let git = |args: &[&str]| {
            let mut c = Command::new("git");
            hide_console(&mut c);
            c.arg("-C").arg(real.join("repo")).args(args);
            assert!(c.output().unwrap().status.success())
        };
        git(&["init", "-q"]);
        let repo = base.join("alias/repo");
        for project in [repo.clone(), repo.join("sub")] {
            let p = git_paths(&project).unwrap();
            assert_eq!(p.top, repo, "the top folder, from {}", project.display());
            assert_eq!(
                p.hooks_dir,
                repo.join(".git/hooks"),
                "the hooks folder, from {}",
                project.display()
            );
            assert_eq!(
                p.common_dir,
                repo.join(".git"),
                "the common folder, from {}",
                project.display()
            );
            assert!(
                p.hooks_dir.strip_prefix(&p.top).is_ok()
                    && p.hooks_dir.strip_prefix(&p.common_dir).is_ok()
            );
        }
        // Control: the alias is another form of the same folder (git itself reads it as the real one).
        assert_ne!(std::fs::canonicalize(&repo).unwrap(), repo);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Windows: an answer that names no absolute folder (drive-relative `Z:foo`) is refused; a project given in the
    /// verbatim `\\?\` form names the folders git means, or refuses.
    #[cfg(windows)]
    #[test]
    fn git_paths_refuse_a_drive_relative_answer_and_place_a_verbatim_project() {
        let base = std::env::temp_dir().join(format!("seq-gate-verbatim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("repo")).unwrap();
        assert!(
            in_project_form(&base, "Z:foo").is_err(),
            "a drive-relative answer"
        );
        // Control: a relative answer is placed under the project.
        assert_eq!(
            in_project_form(&base, "repo/.git").unwrap(),
            base.join("repo").join(".git")
        );
        let mut c = Command::new("git");
        hide_console(&mut c);
        c.arg("-C").arg(base.join("repo")).args(["init", "-q"]);
        assert!(c.output().unwrap().status.success());
        let project = std::fs::canonicalize(base.join("repo")).unwrap();
        assert!(
            project.to_string_lossy().starts_with(r"\\?\"),
            "a verbatim project: {}",
            project.display()
        );
        if let Ok(p) = git_paths(&project) {
            assert_eq!(
                real(&p.top),
                Some(project.clone()),
                "the top folder: {}",
                p.top.display()
            );
            assert_eq!(
                real(&p.common_dir),
                Some(project.join(".git")),
                "{}",
                p.common_dir.display()
            );
            assert_eq!(
                real(&p.hooks_dir),
                Some(project.join(".git").join("hooks")),
                "{}",
                p.hooks_dir.display()
            );
        }
        let _ = std::fs::remove_dir_all(base);
    }

    /// The OS takes `..` after following a link, so `a/link/../repo` with `link` pointing at `x/inner` is `x/repo`.
    /// Taking the `..` off by name gave `a/repo`; with a repository there, status, install, sync and remove all acted
    /// on that other one. git_paths names only the folders git means, or refuses.
    #[cfg(unix)]
    #[test]
    fn git_paths_never_name_a_folder_by_a_dotdot_the_os_takes_after_a_link() {
        let base = std::env::temp_dir().join(format!("seq-gate-dotdot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["a", "x/inner", "x/repo", "a/repo"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::os::unix::fs::symlink(base.join("x/inner"), base.join("a/link")).unwrap();
        for repo in ["x/repo", "a/repo"] {
            let mut c = Command::new("git");
            hide_console(&mut c);
            c.arg("-C").arg(base.join(repo)).args(["init", "-q"]);
            assert!(c.output().unwrap().status.success());
        }
        let real = std::fs::canonicalize(base.join("x/repo")).unwrap();
        let decoy_hooks = base.join("a/repo/.git/hooks");
        let hooks_before: Vec<_> = std::fs::read_dir(&decoy_hooks)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        let project = base.join("a/link/../repo");
        // Control: the OS reads the project as the real repository, not the decoy.
        assert_eq!(std::fs::canonicalize(&project).unwrap(), real);
        if let Ok(p) = git_paths(&project) {
            for (what, got, want) in [
                ("top", &p.top, real.clone()),
                ("common", &p.common_dir, real.join(".git")),
                ("hooks", &p.hooks_dir, real.join(".git/hooks")),
            ] {
                assert_eq!(
                    std::fs::canonicalize(got).ok(),
                    Some(want),
                    "the {what} folder: {}",
                    got.display()
                );
            }
        }
        let _ = hook_install(&project, &[], true);
        let _ = hook_remove(&project);
        let hooks_after: Vec<_> = std::fs::read_dir(&decoy_hooks)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(
            hooks_after, hooks_before,
            "the decoy's hooks are never touched"
        );
        assert!(
            !base.join("a/repo/.git/sequence-gates").exists(),
            "nor its gate folder"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn gate_file_reader_rejects_final_symlinks_and_fifos_without_waiting() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("seq-gate-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        std::fs::write(&target, "not a gate record").unwrap();
        let link = dir.join("link.rec");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(read_gate_file(&link, GATE_RECORD_MAX).is_err());

        let fifo = dir.join("fifo.rec");
        let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
        let start = Instant::now();
        assert!(read_gate_file(&fifo, GATE_RECORD_MAX).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn gate_file_reader_rejects_parent_symlinks_that_escape_the_git_common_folder() {
        let base = std::env::temp_dir().join(format!("seq-gate-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo.git");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("gates.tsv"), "outside data").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("sequence-gates")).unwrap();
        assert!(read_gate_file_beneath(
            &root.join("sequence-gates/gates.tsv"),
            &root,
            GATE_CONFIG_MAX,
        )
        .is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn gate_file_reader_caps_oversized_config_before_parsing() {
        let dir = scratch("oversized-config");
        let path = dir.join("gates.tsv");
        std::fs::write(&path, vec![b'x'; GATE_CONFIG_MAX + 1]).unwrap();
        assert!(read_gate_file_beneath(&path, &dir, GATE_CONFIG_MAX)
            .unwrap_err()
            .contains("size limit"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn hook_ownership_probe_is_bounded_nonblocking_and_rejects_symlinks() {
        use std::os::unix::ffi::OsStrExt;
        let dir = scratch("hook-probe");
        let target = dir.join("target");
        std::fs::write(
            &target,
            format!("#!/bin/sh\n{MARKER}\n{}\n", "x".repeat(HOOK_FILE_MAX)),
        )
        .unwrap();
        assert_eq!(
            hook_version(&target),
            None,
            "oversized hook files are not parsed"
        );
        let link = dir.join("pre-push");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            hook_version(&link),
            None,
            "a marker-bearing symlink is foreign"
        );

        let fifo = dir.join("post-merge");
        let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
        let started = Instant::now();
        assert_eq!(hook_version(&fifo), None);
        assert!(started.elapsed() < Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn hook_result_writer_refuses_a_symlinked_spool_parent() {
        let base = scratch("spool-parent-symlink");
        let common = base.join("repo.git");
        let outside = base.join("outside");
        std::fs::create_dir_all(&common).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, common.join("sequence-gates")).unwrap();
        let run = NewGateRun {
            gate_id: "fixture".into(),
            event: "push".into(),
            branch: "main".into(),
            sha: "abc".into(),
            exit_code: Some(1),
            outcome: "fail".into(),
            blocked: true,
            duration_ms: 1,
            output: "fake failure".into(),
            source: "hook".into(),
            at: 1,
        };
        let paths = GitPaths {
            hooks_dir: common.join("hooks"),
            common_dir: common,
            top: base.join("work"),
        };
        assert!(write_hook_record(&paths, &run).is_err());
        assert_eq!(std::fs::read_dir(outside).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn hook_claim_never_overwrites_an_unresolved_processing_file() {
        let base = scratch("claim-collision");
        let common = base.join("repo.git");
        let runs = common.join("sequence-gates/runs");
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::write(runs.join("result.rec"), b"new result").unwrap();
        std::fs::write(runs.join("old.processing"), b"unresolved claim").unwrap();
        assert!(rename_gate_file_at_unix(
            &common,
            "sequence-gates/runs",
            "result.rec",
            "old.processing",
        )
        .is_err());
        assert_eq!(
            std::fs::read(runs.join("result.rec")).unwrap(),
            b"new result"
        );
        assert_eq!(
            std::fs::read(runs.join("old.processing")).unwrap(),
            b"unresolved claim"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn hook_ingest_iterator_reaches_records_past_four_thousand_entries() {
        let dir = scratch("large-ingest-directory");
        let total = 4205usize;
        for i in 0..total {
            std::fs::write(dir.join(format!("{i:05}.rec")), b"x").unwrap();
        }
        let mut found = std::collections::HashSet::new();
        while found.len() < total {
            let batch = next_record_batch(&dir).unwrap();
            assert!(
                !batch.is_empty(),
                "the persistent iterator must keep advancing"
            );
            for path in batch {
                found.insert(path.file_name().unwrap().to_os_string());
            }
        }
        assert_eq!(found.len(), total);
        let key = std::fs::canonicalize(&dir).unwrap();
        GATE_INGEST_CURSORS
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .remove(&key);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn hook_ingest_cursor_map_is_capped_and_reopens_evicted_directories() {
        let root = scratch("cursor-eviction");
        let mut dirs = Vec::new();
        for i in 0..(GATE_INGEST_CURSOR_MAX + 1) {
            let dir = root.join(format!("{i:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("one.rec"), b"x").unwrap();
            dirs.push(dir);
        }
        for dir in &dirs {
            let _ = next_record_batch(dir).unwrap();
        }
        let map = GATE_INGEST_CURSORS.get().unwrap().lock().unwrap();
        assert!(map.len() <= GATE_INGEST_CURSOR_MAX);
        drop(map);
        let reopened = next_record_batch(&dirs[0]).unwrap();
        assert_eq!(
            reopened.len(),
            1,
            "an evicted cursor restarts from the directory beginning"
        );
        if let Some(map) = GATE_INGEST_CURSORS.get() {
            let mut map = map.lock().unwrap();
            for dir in &dirs {
                if let Ok(key) = std::fs::canonicalize(dir) {
                    map.remove(&key);
                }
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_batches_from_one_spool_do_not_overlap() {
        let dir = scratch("concurrent-batches");
        for i in 0..205 {
            std::fs::write(dir.join(format!("{i:04}.rec")), b"x").unwrap();
        }
        let a_dir = dir.clone();
        let b_dir = dir.clone();
        let a = std::thread::spawn(move || next_record_batch(&a_dir).unwrap());
        let b = std::thread::spawn(move || next_record_batch(&b_dir).unwrap());
        let a: std::collections::HashSet<_> = a
            .join()
            .unwrap()
            .into_iter()
            .map(|path| path.file_name().unwrap().to_os_string())
            .collect();
        let b: std::collections::HashSet<_> = b
            .join()
            .unwrap()
            .into_iter()
            .map(|path| path.file_name().unwrap().to_os_string())
            .collect();
        assert!(a.is_disjoint(&b));
        assert_eq!(a.len() + b.len(), 200);
        if let Some(map) = GATE_INGEST_CURSORS.get() {
            if let Ok(key) = std::fs::canonicalize(&dir) {
                map.lock().unwrap().remove(&key);
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-gate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn fake_gate(command: String, timeout_secs: u32) -> Gate {
        Gate {
            id: "fake".into(),
            name: "Fake check".into(),
            event: "push".into(),
            branch: "*".into(),
            command,
            timeout_secs,
            blocking: true,
            enabled: true,
            run_on_settle: false,
        }
    }

    #[cfg(unix)]
    fn executable(path: &Path, text: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn manual_gate_pass_fail_and_capped_output_are_truthful() {
        let dir = scratch("bounded-results");
        // Each fake ends on its own (exit, or the output cap stops it), so the run's end is the process exiting, not a
        // clock. The timeout is only a hang guard: a 2 to 3 s bound read "timeout" for a passing fake under load (922).
        const HANG_GUARD_SECS: u32 = 600;
        let ok = dir.join("fake-pass");
        executable(&ok, "#!/bin/sh\nprintf 'fake check passed\\n'\nexit 0\n");
        let pass = run_gate(
            &dir,
            &fake_gate(ok.display().to_string(), HANG_GUARD_SECS),
            "main",
        )
        .unwrap();
        assert_eq!(pass.outcome, "pass");
        assert_eq!(pass.exit_code, Some(0));
        assert!(pass.output.contains("fake check passed"));

        let fail = dir.join("fake-fail");
        executable(
            &fail,
            "#!/bin/sh\nprintf 'fake check failed\\n' >&2\nexit 7\n",
        );
        let failed = run_gate(
            &dir,
            &fake_gate(fail.display().to_string(), HANG_GUARD_SECS),
            "main",
        )
        .unwrap();
        assert_eq!(failed.outcome, "fail");
        assert_eq!(failed.exit_code, Some(7));
        assert!(failed.output.contains("fake check failed"));

        let loud = dir.join("fake-loud");
        executable(
            &loud,
            "#!/bin/sh\ni=0; while [ $i -lt 1000 ]; do printf '%100s\\n' x; i=$((i+1)); done\n",
        );
        let capped = run_gate(
            &dir,
            &fake_gate(loud.display().to_string(), HANG_GUARD_SECS),
            "main",
        )
        .unwrap();
        assert_eq!(capped.outcome, "fail");
        assert!(capped.output.contains("output exceeded 65536 bytes"));
        assert!(capped.output.len() <= 4100);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn settle_check_uses_bounded_runner_and_is_labeled_separately_from_push_merge() {
        let dir = scratch("settle-check");
        let gate = fake_gate("printf 'settle passed'".into(), 2);
        let run = run_settle_check(&dir, &gate).unwrap();
        assert_eq!(run.outcome, "pass");
        assert_eq!(run.event, "settle");
        assert_eq!(run.source, "settle");
        assert!(!run.blocked);
        assert!(run.output.contains("settle passed"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn manual_gate_timeout_kills_the_fake_command_process_tree() {
        let dir = scratch("bounded-timeout");
        let pid_file = dir.join("child.pid");
        let script = dir.join("fake-parent");
        executable(
            &script,
            &format!(
                "#!/bin/sh\nsleep 30 &\necho $! > '{}'\nwait\n",
                pid_file.display()
            ),
        );
        // The 1 s timeout starts at spawn; on a loaded machine it can kill the fake parent before it has forked its
        // child and written the pid file (ticket 857). Such a run still has to time out, but it proves nothing about
        // the descendant, so run again until one timed-out run started the child.
        let mut attempts = 0;
        let pid: u32 = loop {
            attempts += 1;
            let started = std::time::Instant::now();
            let run = run_gate(&dir, &fake_gate(script.display().to_string(), 1), "main").unwrap();
            assert_eq!(run.outcome, "timeout");
            assert!(run.exit_code.is_none());
            assert!(run.output.contains("Stopped after 1 seconds."));
            // wait: well under the fake child's 30 s sleep, so the run did not wait for it, with room for a busy machine.
            assert!(started.elapsed() < Duration::from_secs(20));
            // An empty file (killed between creating it and the echo) or an unreadable one is another retry.
            let read = std::fs::read_to_string(&pid_file).ok();
            if let Some(pid) = read.and_then(|text| text.trim().parse().ok()) {
                break pid;
            }
            assert!(
                attempts < 20,
                "the fake parent never started its child in {attempts} runs"
            );
        };
        // A killed process may briefly remain as a zombie while init reaps it; `ps` (not /proc) also works on macOS.
        let alive = || {
            let mut ps = std::process::Command::new("ps");
            ps.args(["-o", "stat=", "-p", &pid.to_string()]);
            hide_console(&mut ps);
            let ps = ps.output().unwrap();
            let stat = String::from_utf8_lossy(&ps.stdout);
            !stat.trim().is_empty() && !stat.trim().starts_with('Z')
        };
        // wait: until the killed child is gone (or a zombie); 10 s only bounds a real survivor on a loaded machine.
        let gone_by = std::time::Instant::now() + Duration::from_secs(10);
        while alive() && std::time::Instant::now() < gone_by {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(!alive(), "fake descendant {pid} survived timeout");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_tail_of_a_50_mb_log_is_read_without_reading_the_log() {
        let f = std::env::temp_dir().join(format!("seq-tail-{}.log", std::process::id()));
        let line = "x".repeat(99) + "\n";
        let mut text = line.repeat(500_000);
        text.push_str("the last line\n");
        std::fs::write(&f, &text).unwrap();
        let t = std::time::Instant::now();
        let out = tail_text(&f);
        assert!(
            t.elapsed() < std::time::Duration::from_millis(50),
            "{:?}",
            t.elapsed()
        );
        assert!(out.ends_with("the last line"));
        assert!(out.chars().count() <= 4000);
        let _ = std::fs::remove_file(&f);
    }
}
