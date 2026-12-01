//! `.sequence/WORKSPACE.md` in a session worktree (the workspace contract's W4 file): the
//! where-you-are card, the checkout's repo commands and a pointer to `.sequence/map.md`, plus the
//! marked section in the worktree's AGENTS.md that points at the file. Written where a worktree is
//! made ([`crate::worktree::create`]) and refreshed where the card is rebuilt
//! ([`crate::whereami::where_you_are`]); a call whose card changes nothing touches nothing.
//!
//! Both writes stay out of `git status`: `/.sequence/` goes into the repository's `info/exclude`
//! (through the worktree gitdir's `commondir`, the file every checkout shares), and the written
//! AGENTS.md section is only written when AGENTS.md is not tracked: a tracked one is never touched
//! (no index bit, no edit), so the person's later edits stay visible to git and `finish`, `merge`
//! and `stash` behave as usual, and the agent finds the pointer through the file itself. An
//! untracked AGENTS.md is hidden per checkout with a `core.excludesFile` in the worktree's own
//! gitdir; that needs `extensions.worktreeConfig=true` in the repository's shared `.git/config`
//! (a setting git ignores for checkouts that do not use it), the one repo-config write this module
//! makes. A worktree Sequence only oriented is therefore still clean for `finish`, `merge` and
//! `remove`, and removal takes the file and the section with it.
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The generated folder the file lives in.
pub const FOLDER: &str = ".sequence";
/// The file's name inside [`FOLDER`].
pub const FILE: &str = "WORKSPACE.md";
/// The AGENTS.md markers the pointer section sits between.
pub const MARK_BEGIN: &str = "<!-- sequence:begin -->";
pub const MARK_END: &str = "<!-- sequence:end -->";
/// The checkout's command list, the same file the `repo` tool's `commands` serves.
const COMMANDS: &str = "docs/commands.json";
/// The repomap's main output.
const MAP: &str = ".sequence/map.md";
const QUICK: Duration = Duration::from_secs(30);
const OUT_MAX: usize = 8 * 1024 * 1024;

/// Sync `<root>/.sequence/WORKSPACE.md` and the marked AGENTS.md section to `card`. `true` when the
/// file was (re)written.
pub fn sync(root: &Path, card: &str) -> Result<bool, String> {
    exclude(root)?;
    let card = fit_card(card);
    let doc = document(root, card);
    let file = root.join(FOLDER).join(FILE);
    let mut wrote = false;
    if std::fs::read_to_string(&file).ok().as_deref() != Some(doc.as_str()) {
        let dir = file.parent().unwrap_or(root);
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
        std::fs::write(&file, doc)
            .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
        wrote = true;
    }
    if agents_section(root)? {
        hide_agents(root)?;
    }
    Ok(wrote)
}

/// `card` cut to at most [`crate::whereami::CARD_MAX`] bytes on a character boundary: the card the
/// agent reads once never outgrows its contract, whatever a caller passes.
fn fit_card(card: &str) -> &str {
    let mut end = card.len().min(crate::whereami::CARD_MAX);
    while !card.is_char_boundary(end) {
        end -= 1;
    }
    &card[..end]
}

/// The file for a worktree `create` just made or returned: a first card from what the call knows;
/// the first turn's where-you-are block refines it. Best effort — a markdown file never blocks a
/// worktree.
pub(crate) fn created(wt: &crate::worktree::Worktree) {
    let card = crate::whereami::render(&crate::whereami::Card {
        workspace: wt
            .repo
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        place: format!("worktree {}", wt.path.display()),
        me: wt.thread_id.clone(),
        ..Default::default()
    });
    let _ = sync(&wt.path, &card);
}

/// `dir` inside a session worktree (a linked checkout: its `.git` is a file; a plain checkout's is a
/// folder): refresh its file with `card`. A plain checkout or a folder that is gone is skipped.
/// Best effort — the block never fails a turn for the file.
pub(crate) fn sync_in(dir: &Path, card: &str) {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return;
    }
    if let Some(root) = dir.ancestors().find(|d| d.join(".git").is_file()) {
        let _ = sync(root, card);
    }
}

/// The document: `card`, the checkout's commands when it lists any, and the map pointer.
fn document(root: &Path, card: &str) -> String {
    let mut s = String::from(card.trim_end());
    if let Ok(c) = std::fs::read_to_string(root.join(COMMANDS)) {
        if !c.trim().is_empty() {
            s.push_str("\n\n## Repo commands\n\n```json\n");
            s.push_str(c.trim_end());
            s.push_str("\n```");
        }
    }
    s.push_str(&format!(
        "\n\nRepo map: `{MAP}` lists this checkout's files with their defs and imports, \
         most-referenced first (`node scripts/repomap.mjs` rebuilds it).\n"
    ));
    s
}

/// What the marked section carries.
fn section() -> String {
    format!(
        "{MARK_BEGIN}\n`{FOLDER}/{FILE}` says where you are in this worktree and lists its repo \
         commands. Read it first; Sequence keeps it current.\n{MARK_END}"
    )
}

/// The marked section, (re)written between the markers in place; everything outside them is kept
/// byte for byte, and a file without markers gets the section appended. `true` when AGENTS.md
/// changed.
fn agents_section(root: &Path) -> Result<bool, String> {
    if tracked(root) {
        return Ok(false);
    }
    let path = root.join("AGENTS.md");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let section = section();
    let new = match old
        .find(MARK_BEGIN)
        .and_then(|b| old[b..].find(MARK_END).map(|e| (b, b + e + MARK_END.len())))
    {
        Some((b, e)) => format!("{}{}{}", &old[..b], section, &old[e..]),
        None => {
            let gap = if old.is_empty() {
                ""
            } else if old.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            format!("{old}{gap}{section}\n")
        }
    };
    if new == old {
        return Ok(false);
    }
    std::fs::write(&path, new).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(true)
}

/// `root`'s gitdir: `.git` when a folder, else the path its `gitdir:` line names (absolute or
/// against the worktree root). `None` outside a checkout.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let head = std::fs::read_to_string(&dot).ok()?;
    let gitdir = head.trim().strip_prefix("gitdir:")?.trim();
    Some(root.join(gitdir))
}

/// `git <args>` in `root`, which must succeed.
fn g(root: &Path, args: &[&str]) -> Result<(), String> {
    let out = crate::worktree::git_with(root, args, QUICK, &[], OUT_MAX)?;
    if !out.success() {
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("git {} failed: {said}", args.join(" ")));
    }
    Ok(())
}

/// Whether AGENTS.md is in the checkout's index.
fn tracked(root: &Path) -> bool {
    crate::worktree::git_with(
        root,
        &["ls-files", "--error-unmatch", "AGENTS.md"],
        QUICK,
        &[],
        OUT_MAX,
    )
    .map(|o| o.success())
    .unwrap_or(false)
}

/// The written, untracked AGENTS.md stays out of `git status`, `git diff` and `add -A` through this
/// checkout's own excludes: `extensions.worktreeConfig` plus `core.excludesFile` naming a file in
/// its gitdir (removed with the worktree), never the shared `info/exclude`, which would hide a root
/// AGENTS.md in every checkout of the repository.
fn hide_agents(root: &Path) -> Result<(), String> {
    let Some(gitdir) = git_dir(root) else {
        return Ok(());
    };
    let excl = gitdir.join("sequence-exclude");
    std::fs::write(&excl, "/AGENTS.md\n")
        .map_err(|e| format!("Could not write {}: {e}", excl.display()))?;
    g(root, &["config", "extensions.worktreeConfig", "true"])?;
    g(
        root,
        &[
            "config",
            "--worktree",
            "core.excludesFile",
            &excl.to_string_lossy(),
        ],
    )
}

/// `/.sequence/` once in the repository's `info/exclude`.
fn exclude(root: &Path) -> Result<(), String> {
    let Some(path) = exclude_path(root) else {
        return Ok(());
    };
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if text
        .lines()
        .any(|l| matches!(l.trim(), ".sequence" | ".sequence/" | "/.sequence/"))
    {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    }
    let mut s = text;
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s.push_str("/.sequence/\n");
    std::fs::write(&path, s).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// The `info/exclude` a checkout at `root` reads: `.git/info/exclude` in a plain checkout; through
/// the worktree gitdir's `commondir` in a linked one — the shared file.
fn exclude_path(root: &Path) -> Option<PathBuf> {
    let gitdir = git_dir(root)?;
    let common = std::fs::read_to_string(gitdir.join("commondir"))
        .map(|c| gitdir.join(c.trim()))
        .unwrap_or(gitdir);
    Some(common.join("info").join("exclude"))
}
