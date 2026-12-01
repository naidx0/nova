#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use std::path::{Path, PathBuf};

    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
    /// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
    fn uniq() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    fn temp(tag: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("seq-setup-{tag}-{}-{}", std::process::id(), uniq()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn store(root: &Path) -> Store {
        Store::open(root.join("sequence.db")).unwrap()
    }

    #[test]
    fn scan_requires_an_existing_explicit_workspace() {
        let d = temp("workspace");
        let s = store(&d);
        let source = d.join("source");
        std::fs::create_dir(&source).unwrap();
        assert!(scan(&s, &source, Source::Claude, "").is_err());
        assert_eq!(
            scan(&s, &d.join("missing-source"), Source::Claude, "missing").unwrap_err(),
            "unknown workspace: missing"
        );
    }

    #[test]
    fn scan_reads_only_supported_claude_memory_and_instruction_files() {
        let d = temp("claude");
        let s = store(&d);
        let ws = s.create_workspace("Selected", "owner").unwrap();
        let root = d.join("source");
        let memory = root.join("projects/p/memory");
        std::fs::create_dir_all(&memory).unwrap();
        let secret = format!("sk-ant-{}", "a1".repeat(12));
        std::fs::write(root.join("CLAUDE.md"), format!("{secret}\nKeep this")).unwrap();
        std::fs::write(memory.join("note.md"), "# Note\nA curated rule").unwrap();
        std::fs::write(root.join("unrelated.txt"), "not scanned").unwrap();
        let got = scan(&s, &root, Source::Claude, &ws.id).unwrap();
        assert_eq!(got.workspace_id, ws.id);
        assert_eq!(got.files.len(), 2);
        assert!(got
            .files
            .iter()
            .any(|f| f.preview.contains("[redacted]") && !f.preview.contains("sk-ant-")));
        assert!(got
            .files
            .iter()
            .any(|f| f.label == "projects/p/memory/note.md"));
    }

    #[test]
    fn scan_reads_only_supported_codex_memory_and_instruction_files() {
        let d = temp("codex");
        let s = store(&d);
        let ws = s.create_workspace("Selected", "owner").unwrap();
        let root = d.join("source");
        std::fs::create_dir_all(root.join("memories/rollout_summaries")).unwrap();
        std::fs::write(root.join("AGENTS.md"), "Repository instructions").unwrap();
        std::fs::write(root.join("memories/MEMORY.md"), "Remember this").unwrap();
        std::fs::write(
            root.join("memories/rollout_summaries/recent.md"),
            "A rollout note",
        )
        .unwrap();
        std::fs::write(root.join("config.toml"), "token = 'secret'").unwrap();
        let got = scan(&s, &root, Source::Codex, &ws.id).unwrap();
        assert_eq!(
            got.files
                .iter()
                .map(|f| f.label.as_str())
                .collect::<Vec<_>>(),
            [
                "AGENTS.md",
                "memories/MEMORY.md",
                "memories/rollout_summaries/recent.md"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn scan_skips_symlinks_binary_and_oversize_files() {
        let d = temp("skips");
        let s = store(&d);
        let ws = s.create_workspace("Selected", "owner").unwrap();
        let root = d.join("source");
        std::fs::create_dir_all(root.join("memories")).unwrap();
        std::fs::write(root.join("memories/binary.md"), [0, 1, 2]).unwrap();
        std::fs::write(root.join("memories/large.md"), vec![b'x'; FILE_MAX + 1]).unwrap();
        std::fs::write(d.join("outside"), "private").unwrap();
        std::os::unix::fs::symlink(d.join("outside"), root.join("memories/link.md")).unwrap();
        let got = scan(&s, &root, Source::Codex, &ws.id).unwrap();
        let reasons = got
            .skipped
            .iter()
            .map(|f| (f.label.as_str(), f.reason))
            .collect::<Vec<_>>();
        assert_eq!(
            reasons,
            [
                ("memories/binary.md", SkipReason::Binary),
                ("memories/large.md", SkipReason::Oversize),
                ("memories/link.md", SkipReason::Symlink)
            ]
        );
    }

    /// #896: a credential file shown as a note (hard link) or as `CLAUDE.md` (symlink) is refused; its text never
    /// appears in the preview.
    #[cfg(unix)]
    #[test]
    fn scan_refuses_a_credential_file_linked_as_a_note_or_claude_md() {
        let d = temp("cred");
        let s = store(&d);
        let ws = s.create_workspace("Selected", "owner").unwrap();
        let root = d.join("source");
        std::fs::create_dir_all(root.join("projects/p/memory")).unwrap();
        let cred = root.join(".credentials.json");
        std::fs::write(&cred, "# Cred\nCRED-SENTINEL").unwrap();
        std::fs::hard_link(&cred, root.join("projects/p/memory/notes.md")).unwrap();
        std::os::unix::fs::symlink(&cred, root.join("CLAUDE.md")).unwrap();
        let got = scan(&s, &root, Source::Claude, &ws.id).unwrap();
        assert!(!format!("{got:?}").contains("CRED-SENTINEL"));
        let reasons: Vec<_> = got.skipped.iter().map(|f| f.reason).collect();
        assert_eq!(reasons, [SkipReason::Symlink, SkipReason::Symlink]);
    }

    #[test]
    fn scan_is_deterministic_and_does_not_write_to_sources() {
        let d = temp("stable");
        let s = store(&d);
        let ws = s.create_workspace("Selected", "owner").unwrap();
        let root = d.join("source");
        std::fs::create_dir_all(root.join("memories")).unwrap();
        let p = root.join("memories/a.md");
        std::fs::write(&p, "stable text").unwrap();
        std::fs::write(root.join("memories/z.md"), "also stable").unwrap();
        let before = std::fs::metadata(&p).unwrap();
        let a = scan(&s, &root, Source::Codex, &ws.id).unwrap();
        let b = scan(&s, &root, Source::Codex, &ws.id).unwrap();
        assert_eq!(a, b);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "stable text");
        let after = std::fs::metadata(&p).unwrap();
        assert_eq!(after.len(), before.len());
        assert_eq!(after.modified().unwrap(), before.modified().unwrap());
        assert_eq!(a.files[0].size, before.len());
        assert_eq!(
            a.files.iter().map(|f| f.label.as_str()).collect::<Vec<_>>(),
            ["memories/a.md", "memories/z.md"]
        );
    }
}
// Read-only preview of documented Claude Code and Codex memory/instruction paths.
use crate::brain::{import_memory, scrub};
use crate::history_import::read_whole;
use crate::Store;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The writing half: import, ledger and undo (ticket 143).
pub mod apply;

/// Claude Code or Codex setup files to inspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Claude,
    Codex,
}

/// A regular source file included in the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScannedFile {
    pub label: String,
    pub size: u64,
    pub preview: String,
}

/// Why a supported path was not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// A link (symbolic or hard): never followed.
    Symlink,
    NotRegular,
    Oversize,
    TotalLimit,
    FileLimit,
    Binary,
    InvalidUtf8,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedFile {
    pub label: String,
    pub reason: SkipReason,
}

/// Stable, sorted result for one explicitly selected workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanResult {
    pub workspace_id: String,
    pub source: Source,
    pub files: Vec<ScannedFile>,
    pub skipped: Vec<SkippedFile>,
}

const FILE_MAX: usize = 128 * 1024;
const FILES_MAX: usize = 32;
const TOTAL_BYTES_MAX: usize = 1024 * 1024;

/// Scan Claude `CLAUDE.md` and `projects/*/memory/*.md`, or Codex `AGENTS.md`,
/// `memories/*.md` and `memories/rollout_summaries/*.md`. The Codex paths follow the
/// upstream memory format; Claude's project layout is documented in `brain::import_claude`.
pub fn scan(
    store: &Store,
    source_root: &Path,
    source: Source,
    workspace_id: &str,
) -> Result<ScanResult, String> {
    if workspace_id.is_empty()
        || store
            .workspace(workspace_id)
            .map_err(|e| e.to_string())?
            .is_none()
    {
        return Err(format!("unknown workspace: {workspace_id}"));
    }
    let root_meta = std::fs::symlink_metadata(source_root)
        .map_err(|e| format!("cannot inspect source root: {e}"))?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err("source root must be a regular directory".into());
    }

    let mut candidates = Vec::new();
    match source {
        Source::Claude => {
            candidates.push((PathBuf::from("CLAUDE.md"), false));
            collect_claude_projects(source_root, &mut candidates);
        }
        Source::Codex => {
            candidates.push((PathBuf::from("AGENTS.md"), false));
            collect_codex_memories(source_root, &mut candidates);
        }
    }
    crate::sort::by(&mut candidates, &|a, b| a.0.cmp(&b.0));
    candidates.dedup_by(|a, b| a.0 == b.0);

    let mut result = ScanResult {
        workspace_id: workspace_id.to_string(),
        source,
        files: vec![],
        skipped: vec![],
    };
    let mut total = 0usize;
    for (relative, directory_link) in candidates {
        let label = relative.to_string_lossy().replace('\\', "/");
        let path = source_root.join(&relative);
        if directory_link {
            skip(&mut result, label, SkipReason::Symlink);
            continue;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                skip(&mut result, label, SkipReason::Unreadable);
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            skip(&mut result, label, SkipReason::Symlink);
            continue;
        }
        if !meta.is_file() {
            skip(&mut result, label, SkipReason::NotRegular);
            continue;
        }
        if meta.len() > FILE_MAX as u64 {
            skip(&mut result, label, SkipReason::Oversize);
            continue;
        }
        if result.files.len() >= FILES_MAX {
            skip(&mut result, label, SkipReason::FileLimit);
            continue;
        }
        if total.saturating_add(meta.len() as usize) > TOTAL_BYTES_MAX {
            skip(&mut result, label, SkipReason::TotalLimit);
            continue;
        }
        match preview(source_root, &path) {
            Ok((size, text)) => {
                total += size;
                result.files.push(ScannedFile {
                    label,
                    size: size as u64,
                    preview: text,
                });
            }
            Err(reason) => skip(&mut result, label, reason),
        }
    }
    crate::sort::by(&mut result.skipped, &|a, b| a.label.cmp(&b.label));
    Ok(result)
}

fn skip(result: &mut ScanResult, label: String, reason: SkipReason) {
    result.skipped.push(SkippedFile { label, reason });
}

fn preview(root: &Path, path: &Path) -> Result<(usize, String), SkipReason> {
    // Only the hardened open (#896): no link, one name, never a credential file.
    let bytes = match read_whole(root, path, FILE_MAX as u64) {
        Ok(b) => b,
        Err("link") => return Err(SkipReason::Symlink),
        Err("not_a_file_or_too_large") => return Err(SkipReason::Oversize),
        Err(_) => return Err(SkipReason::Unreadable),
    };
    if bytes.contains(&0) {
        return Err(SkipReason::Binary);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| SkipReason::InvalidUtf8)?;
    let text = import_memory::sections(text)
        .into_iter()
        .map(|(_, section)| section)
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok((bytes.len(), scrub(&text).0))
}

fn collect_codex_memories(root: &Path, out: &mut Vec<(PathBuf, bool)>) {
    collect_md_dir(root, Path::new("memories"), out);
    collect_md_dir(root, Path::new("memories/rollout_summaries"), out);
}

/// Whether `dir` is a link: a folder of notes that is one is named as skipped and never entered, in this preview and
/// in `brain::import` alike (#902).
pub(crate) fn is_link(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink())
}

fn collect_md_dir(root: &Path, relative: &Path, out: &mut Vec<(PathBuf, bool)>) {
    let dir = root.join(relative);
    if is_link(&dir) {
        out.push((relative.to_path_buf(), true));
        return;
    }
    // A folder that is missing, or a file of that name, has no entries to read.
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            out.push((relative.join(name), false));
        }
    }
}

fn collect_claude_projects(root: &Path, out: &mut Vec<(PathBuf, bool)>) {
    let projects = root.join("projects");
    let Ok(meta) = std::fs::symlink_metadata(&projects) else {
        return;
    };
    if meta.file_type().is_symlink() {
        out.push((PathBuf::from("projects"), true));
        return;
    }
    if !meta.is_dir() {
        return;
    }
    let Ok(dirs) = std::fs::read_dir(projects) else {
        return;
    };
    for dir in dirs.flatten() {
        let rel = PathBuf::from("projects").join(dir.file_name());
        if dir.file_type().is_ok_and(|t| t.is_symlink()) {
            out.push((rel, true));
        } else if dir.file_type().is_ok_and(|t| t.is_dir()) {
            collect_md_dir(root, &rel.join("memory"), out);
        }
    }
}
