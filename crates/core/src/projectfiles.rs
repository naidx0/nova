//! The project's own instruction files (AGENTS.md, CLAUDE.md and friends) for the Rules page.
//! Only the fixed names below can be read or written; any other path is refused.
use serde::Serialize;
use std::path::Path;

pub const RULE_FILES: [&str; 5] = [
    "AGENTS.md",
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    "GEMINI.md",
    ".sequence/rules.md",
];
const MAX_BYTES: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RuleFile {
    pub path: String,
    pub exists: bool,
    pub text: String,
    pub updated_at: Option<i64>,
    /// Over the size cap, or not a regular file (a device, a FIFO): shown as present, never read.
    #[serde(default)]
    pub too_large: bool,
}

fn read(project: &Path, rel: &str) -> RuleFile {
    let p = project.join(rel);
    let (text, too_large) = match crate::fsx::read_capped(&p, MAX_BYTES) {
        crate::fsx::Capped::Bytes(b) => (Some(String::from_utf8_lossy(&b).into_owned()), false),
        crate::fsx::Capped::TooLarge => (None, true),
        crate::fsx::Capped::Missing => (None, false),
    };
    let updated_at = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64);
    RuleFile {
        path: rel.into(),
        exists: text.is_some() || too_large,
        text: text.unwrap_or_default(),
        updated_at,
        too_large,
    }
}

/// Every known instruction file, existing or not, in a stable order.
pub fn rule_files(project: &Path) -> Vec<RuleFile> {
    RULE_FILES.iter().map(|r| read(project, r)).collect()
}

/// The file a path really names: symbolic links are followed (a dangling one too, so the write creates its
/// target), with a cap so a link loop ends.
fn through_links(path: &Path) -> std::path::PathBuf {
    let mut p = path.to_path_buf();
    for _ in 0..16 {
        let is_link = std::fs::symlink_metadata(&p)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if !is_link {
            break;
        }
        let Ok(l) = std::fs::read_link(&p) else { break };
        p = if l.is_absolute() {
            l
        } else {
            p.parent().map(|d| d.join(&l)).unwrap_or(l)
        };
    }
    p
}

/// The path with `.` and `..` resolved by reading it (no filesystem access).
fn lexical(p: &Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Write one of the known files (creating it and its folder). The write goes to a temporary file first, so a
/// failed write cannot leave half a rules file.
pub fn save_rule_file(project: &Path, rel: &str, text: &str) -> Result<RuleFile, String> {
    if !RULE_FILES.contains(&rel) {
        return Err(format!("{rel} is not a rules file Sequence edits"));
    }
    if !project.is_dir() {
        return Err("The project folder does not exist".into());
    }
    if text.len() > MAX_BYTES {
        return Err("That file is too large".into());
    }
    // A rules file that links to another one (CLAUDE.md -> AGENTS.md) is written where it points: the temp file
    // goes next to the real file and replaces that, so the link stays a link.
    let root = std::fs::canonicalize(project).map_err(|e| e.to_string())?;
    let target = lexical(&through_links(&root.join(rel)));
    // The link's text is not canonical (on Windows it lacks the `\\?\` prefix `root` has, and may use a short or
    // differently cased name), so compare its folder in canonical form.
    let target = match (
        target.parent().and_then(|d| std::fs::canonicalize(d).ok()),
        target.file_name(),
    ) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => target,
    };
    // A link may point at another file of the project, never out of it.
    if !target.starts_with(&root) {
        return Err(format!(
            "{rel} links outside the project, so it was not written"
        ));
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = target.with_extension("sequence-tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| format!("Could not save {rel}: {e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Could not save {rel}: {e}")
    })?;
    Ok(read(project, rel))
}
