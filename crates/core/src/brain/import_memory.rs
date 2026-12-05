//! Memory files: each project's `memory/*.md` (notes the agent kept from the person's corrections) and the user
//! `CLAUDE.md`. They are the person's curated rules, stored by heading. A changed file replaces its chunks; an unchanged
//! one is not read. What was kept from a file that is refused now is dropped (#902).
use super::store::{path_key, NewChunk, Source};
use super::{mtime_ms, scrub, split, Author, BrainStore, ImportReport};
use crate::history_import::Never;
use crate::setup_import::is_link;
use rusqlite::{params, Result};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const KIND: &str = "claude_memory";
/// The largest memory file read; a bigger one is not a note.
pub const FILE_MAX: usize = 1024 * 1024;

/// A markdown file cut at its headings: (first line number, text). A front matter block is a section of its own.
pub fn sections(text: &str) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = vec![];
    let mut cur: Vec<&str> = vec![];
    let mut start = 1i64;
    let mut in_front = false;
    let flush = |start: i64, cur: &mut Vec<&str>, out: &mut Vec<(i64, String)>| {
        let body = cur.join("\n");
        if !body.trim().is_empty() {
            out.push((start, body.trim().to_string()));
        }
        cur.clear();
    };
    for (i, line) in text.lines().enumerate() {
        let n = i as i64 + 1;
        if n == 1 && line.trim_end() == "---" {
            in_front = true;
            cur.push(line);
            continue;
        }
        if in_front {
            cur.push(line);
            if line.trim_end() == "---" {
                in_front = false;
                flush(start, &mut cur, &mut out);
                start = n + 1;
            }
            continue;
        }
        if line.starts_with('#') && !cur.is_empty() {
            flush(start, &mut cur, &mut out);
            start = n;
        }
        if cur.is_empty() {
            start = n;
        }
        cur.push(line);
    }
    flush(start, &mut cur, &mut out);
    out
}

/// Import one memory file: none of it when its size and time are unchanged, all of it again when they changed.
pub fn import_file(
    store: &mut BrainStore,
    never: &Never,
    path: &Path,
    cite: &str,
    report: &mut ImportReport,
) -> Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        report.skip("unreadable_file");
        return Ok(());
    };
    let key = path_key(path);
    let (size, mtime) = (meta.len() as i64, mtime_ms(&meta));
    let old = store.source(&key)?;
    if old
        .as_ref()
        .is_some_and(|s| s.size == size && s.mtime == mtime)
    {
        report.unchanged += 1;
        return Ok(());
    }
    // Only the hardened open (#896): no link, one name, never a credential file.
    let bytes = match never.read_whole(path, FILE_MAX as u64) {
        Ok(b) => b,
        Err(why) => return refuse(store, old, why, report),
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut head = String::new();
    for b in Sha256::digest(&bytes).iter().take(16) {
        head.push_str(&format!("{b:02x}"));
    }
    // A project's notes take the project its transcripts named; the user file is everyone's ('').
    let project = match path.parent() {
        Some(mem) if mem.file_name().is_some_and(|n| n == "memory") => {
            let dir = mem.parent().unwrap_or(mem);
            store.project_of_dir(&path_key(dir))?.unwrap_or_else(|| {
                format!(
                    "claude-dir:{}",
                    dir.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                )
            })
        }
        _ => String::new(),
    };
    let tx = store.begin()?;
    let mut src = old.clone().unwrap_or(Source {
        kind: KIND.into(),
        path: key,
        ..Default::default()
    });
    if old.is_some() {
        report.rewritten += 1;
        report.chunks_removed += store.drop_chunks(src.id)?;
    }
    src.cite = cite.to_string();
    src.project = project.clone();
    src.size = size;
    src.mtime = mtime;
    src.offset = bytes.len() as i64;
    src.line = text.lines().count() as i64;
    src.head = head;
    src.id = store.put_source(&src)?;
    report.lines += src.line as u64;
    report.bytes += bytes.len() as u64;
    let session = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for (line, body) in sections(&text) {
        let (clean, redactions) = scrub(&body);
        for (i, part) in split(&clean).iter().enumerate() {
            let r = if i == 0 { redactions } else { 0 };
            store.add_chunk(
                src.id,
                &NewChunk {
                    session: &session,
                    line,
                    part: i as i64,
                    ts: mtime,
                    project: &project,
                    author: Author::Curated,
                    signal: "memory_file",
                    text: part,
                    redactions: r,
                },
            )?;
            report.added(Author::Curated, r);
        }
    }
    tx.commit()
}

/// A refused file: the reason is counted, and what an earlier import kept from it goes (#902). Its row is left with a
/// size no file has, so it is refused once and a readable file at that path is imported afresh.
fn refuse(
    store: &BrainStore,
    old: Option<Source>,
    why: &str,
    report: &mut ImportReport,
) -> Result<()> {
    report.skip(match why {
        "not_a_file_or_too_large" => "memory_too_large",
        why => why,
    });
    // A file that merely could not be opened this once (permission, too many open files, a slow volume) is not a
    // refusal: what was imported from it stays, and the next import that can open it decides.
    if why == "unreadable" {
        return Ok(());
    }
    let Some(old) = old.filter(|s| s.size >= 0) else {
        return Ok(());
    };
    let tx = store.begin()?;
    report.chunks_removed += store.drop_chunks(old.id)?;
    store.put_source(&Source { size: -1, ..old })?;
    tx.commit()
}

/// The purge every import ends with (#902): what an earlier import kept from a memory file under `root` that is
/// refused now goes. Refused is what the import refuses: the file's `memory` or project folder is a link, or the
/// hardened open ([`Never::open`]) will not open the file. Only files that still have chunks are looked at (opened,
/// never read), so a purged file is not looked at again; a file that is gone is left alone.
pub(crate) fn purge_refused(
    store: &BrainStore,
    root: &Path,
    never: &Never,
    report: &mut ImportReport,
) -> Result<()> {
    let under = format!("{}/", path_key(root).trim_end_matches('/'));
    let known: Result<Vec<String>> = {
        let mut s = store.conn.prepare(
            "SELECT path FROM brain_source s WHERE kind=?1 AND substr(path,1,length(?2))=?2
             AND EXISTS(SELECT 1 FROM brain_chunk c WHERE c.source_id=s.id)",
        )?;
        let rows = s.query_map(params![KIND, under], |r| r.get(0))?.collect();
        rows
    };
    for key in known? {
        let path = Path::new(&key);
        let mut folders = path.ancestors().skip(1).take(2).take_while(|d| *d != root);
        let why = if folders.any(is_link) {
            "link"
        } else if std::fs::symlink_metadata(path).is_err() {
            continue;
        } else if let Err(why) = never.open(path, FILE_MAX as u64) {
            why
        } else {
            continue;
        };
        refuse(store, store.source(&key)?, why, report)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_cut_at_its_headings_with_its_line_numbers() {
        let md = "---\nname: x\ndescription: tabs\n---\n# Title\nintro\n\n## One\nfirst\n## Two\nsecond\n";
        let s = sections(md);
        assert_eq!(
            s,
            vec![
                (1, "---\nname: x\ndescription: tabs\n---".to_string()),
                (5, "# Title\nintro".to_string()),
                (8, "## One\nfirst".to_string()),
                (10, "## Two\nsecond".to_string()),
            ]
        );
        assert_eq!(
            sections("no heading\nat all"),
            vec![(1, "no heading\nat all".into())]
        );
        assert!(sections("\n\n").is_empty());
    }

    /// A temp `.claude` (never the real one) with a fake `.credentials.json` whose text would be kept if it were read.
    fn claude_dir() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix("seq-brain-896-")
            .tempdir()
            .unwrap();
        let root = dir.path().join(".claude");
        let mem = root.join("projects/-Users-sam-app/memory");
        std::fs::create_dir_all(&mem).unwrap();
        std::fs::write(root.join(".credentials.json"), "# Cred\nCRED-SENTINEL\n").unwrap();
        (dir, root, mem)
    }

    fn import_all(root: &Path) -> (BrainStore, ImportReport) {
        let mut store = BrainStore::memory().unwrap();
        let r = crate::brain::import(&mut store, &root.join("projects")).unwrap();
        (store, r)
    }

    fn sentinel(store: &BrainStore) -> bool {
        let texts = store.texts().unwrap();
        texts.iter().any(|t| t.contains("CRED-SENTINEL"))
    }

    /// #896: a note hard-linked to the credential file is refused at the open; not a byte is read.
    #[cfg(unix)]
    #[test]
    fn a_note_hard_linked_to_a_credential_file_is_refused() {
        let (_dir, root, mem) = claude_dir();
        std::fs::hard_link(root.join(".credentials.json"), mem.join("notes.md")).unwrap();
        let (store, r) = import_all(&root);
        assert!(!sentinel(&store));
        assert_eq!((r.bytes, r.skipped.get("link")), (0, Some(&1)));
    }

    /// #896: the user `CLAUDE.md` as a symlink to the credential file is never followed.
    #[cfg(unix)]
    #[test]
    fn a_claude_md_symlinked_to_a_credential_file_is_refused() {
        let (_dir, root, _) = claude_dir();
        std::os::unix::fs::symlink(root.join(".credentials.json"), root.join("CLAUDE.md")).unwrap();
        let (store, r) = import_all(&root);
        assert!(!sentinel(&store));
        assert_eq!((r.bytes, r.skipped.get("link")), (0, Some(&1)));
    }

    /// #896: the note swapped between a plain file, a symlink and a hard link to the credential file while it is
    /// imported. The credential file is never read, whatever the timing.
    #[cfg(unix)]
    #[test]
    fn a_note_swapped_for_a_link_to_a_credential_file_is_never_read() {
        let (_dir, root, mem) = claude_dir();
        let at = mem.join("notes.md");
        std::fs::write(&at, "# Tabs\nuse tabs\n").unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let swap = {
            let (stop, at, mem) = (stop.clone(), at.clone(), mem.clone());
            let cred = root.join(".credentials.json");
            std::thread::spawn(move || {
                let plain = || std::fs::write(mem.join("plain"), "# Tabs\nuse tabs\n").unwrap();
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::os::unix::fs::symlink(&cred, mem.join("link")).unwrap();
                    std::fs::rename(mem.join("link"), &at).unwrap();
                    plain();
                    std::fs::rename(mem.join("plain"), &at).unwrap();
                    std::fs::hard_link(&cred, mem.join("link")).unwrap();
                    std::fs::rename(mem.join("link"), &at).unwrap();
                    plain();
                    std::fs::rename(mem.join("plain"), &at).unwrap();
                }
            })
        };
        let mut read_cred = 0;
        for _ in 0..1000 {
            let mut store = BrainStore::memory().unwrap();
            let mut r = ImportReport::default();
            import_file(&mut store, &Never::under(&root), &at, "notes.md", &mut r).unwrap();
            read_cred += usize::from(sentinel(&store));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        swap.join().unwrap();
        assert_eq!(read_cred, 0);
    }

    /// #896: `brain::import` hands both readers the agent's folder as `root`: a file that folder names as a credential
    /// file (here through a link to it) is refused, a note and a session alike.
    #[cfg(unix)]
    #[test]
    fn import_passes_the_agent_folder_as_root() {
        let (_dir, root, mem) = claude_dir();
        let session = mem.with_file_name("0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl");
        std::fs::write(mem.join("notes.md"), "# Tabs\nuse tabs\n").unwrap();
        std::fs::write(&session, "{}\n").unwrap();
        // Pinned (#902): one name beside the agent's folder and one in the other agent's folder there, which only
        // the agent's folder itself as root finds (not `projects` below it, not the folder above it).
        let home = root.parent().unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::os::unix::fs::symlink(mem.join("notes.md"), home.join("settings.json")).unwrap();
        std::os::unix::fs::symlink(&session, home.join(".codex/config.toml")).unwrap();
        let (_, r) = import_all(&root);
        assert_eq!((r.bytes, r.skipped.get("credential")), (0, Some(&2)));
    }

    fn import_into(store: &mut BrainStore, root: &Path) -> ImportReport {
        crate::brain::import(store, &root.join("projects")).unwrap()
    }

    /// Another file of the test's own (never a note of this project), for a note to be made a link to.
    #[cfg(unix)]
    fn other(root: &Path) -> std::path::PathBuf {
        let at = root.join("other.md");
        std::fs::write(&at, "# Other\nsomebody else's longer text\n").unwrap();
        at
    }

    /// #902: a note imported once, then replaced by a link to another file, is refused the next time and what was
    /// kept from it goes. A readable note put back with the same size and time is imported afresh.
    #[cfg(unix)]
    #[test]
    fn a_note_replaced_by_a_symlink_is_refused_and_its_old_chunks_go() {
        let (_dir, root, mem) = claude_dir();
        let at = mem.join("notes.md");
        std::fs::write(&at, "# Tabs\nuse tabs\n").unwrap();
        let stamp = std::fs::metadata(&at).unwrap().modified().unwrap();
        let mut store = BrainStore::memory().unwrap();
        let mut r = ImportReport::default();
        import_file(&mut store, &Never::under(&root), &at, "notes.md", &mut r).unwrap();
        assert_eq!(store.texts().unwrap(), ["# Tabs\nuse tabs"]);
        std::fs::remove_file(&at).unwrap();
        std::os::unix::fs::symlink(other(&root), &at).unwrap();
        let mut r = ImportReport::default();
        import_file(&mut store, &Never::under(&root), &at, "notes.md", &mut r).unwrap();
        assert_eq!(
            (r.skipped.get("link"), r.chunks_removed, r.bytes),
            (Some(&1), 1, 0)
        );
        assert_eq!(store.texts().unwrap(), Vec::<String>::new());
        std::fs::remove_file(&at).unwrap();
        std::fs::write(&at, "# Tabs\nuse tabs\n").unwrap();
        let file = std::fs::File::options().write(true).open(&at).unwrap();
        file.set_modified(stamp).unwrap();
        drop(file);
        let mut r = ImportReport::default();
        import_file(&mut store, &Never::under(&root), &at, "notes.md", &mut r).unwrap();
        assert_eq!(store.texts().unwrap(), ["# Tabs\nuse tabs"]);
    }

    /// #902: the same for a note made a second name of another file, through the whole import.
    #[cfg(unix)]
    #[test]
    fn a_note_made_a_hard_link_to_another_file_is_refused_and_its_old_chunks_go() {
        let (_dir, root, mem) = claude_dir();
        let at = mem.join("notes.md");
        std::fs::write(&at, "# Tabs\nuse tabs\n").unwrap();
        let mut store = BrainStore::memory().unwrap();
        import_into(&mut store, &root);
        assert_eq!(store.texts().unwrap().len(), 1);
        std::fs::remove_file(&at).unwrap();
        std::fs::hard_link(other(&root), &at).unwrap();
        let r = import_into(&mut store, &root);
        assert_eq!(
            (r.skipped.get("link"), r.chunks_removed, r.bytes),
            (Some(&1), 1, 0)
        );
        assert_eq!(store.texts().unwrap(), Vec::<String>::new());
    }

    /// #902: what an earlier import kept from a file the import refuses now is purged by the next import, though the
    /// file is not visited (a linked note is not listed) or reads as unchanged (a note given a second name). The
    /// readable note beside them keeps its chunk, and the import after that writes nothing.
    #[cfg(unix)]
    #[test]
    fn chunks_left_from_a_now_refused_file_are_purged_by_the_next_import() {
        let (_dir, root, mem) = claude_dir();
        let (linked, named) = (mem.join("linked.md"), mem.join("named.md"));
        std::fs::write(&linked, "# Linked\nleft over one\n").unwrap();
        std::fs::write(&named, "# Named\nleft over two\n").unwrap();
        std::fs::write(mem.join("kept.md"), "# Kept\nstays\n").unwrap();
        let mut store = BrainStore::memory().unwrap();
        import_into(&mut store, &root);
        assert_eq!(store.texts().unwrap().len(), 3);
        std::fs::remove_file(&linked).unwrap();
        std::os::unix::fs::symlink(other(&root), &linked).unwrap();
        std::fs::hard_link(&named, root.join("second-name.md")).unwrap();
        let r = import_into(&mut store, &root);
        assert_eq!(store.texts().unwrap(), ["# Kept\nstays"]);
        assert_eq!((r.chunks_removed, r.skipped.get("link")), (2, Some(&2)));
        let before = store.total_changes();
        let again = import_into(&mut store, &root);
        assert_eq!(
            (store.total_changes() - before, again.chunks_removed),
            (0, 0)
        );
        assert_eq!(store.texts().unwrap(), ["# Kept\nstays"]);
    }

    /// #902: notes kept from a `memory` folder that has since been made a link are purged too.
    #[cfg(unix)]
    #[test]
    fn chunks_from_a_memory_folder_that_became_a_link_are_purged() {
        let (_dir, root, mem) = claude_dir();
        std::fs::write(mem.join("notes.md"), "# Tabs\nuse tabs\n").unwrap();
        let mut store = BrainStore::memory().unwrap();
        import_into(&mut store, &root);
        assert_eq!(store.texts().unwrap().len(), 1);
        std::fs::rename(&mem, root.join("moved")).unwrap();
        std::os::unix::fs::symlink(root.join("moved"), &mem).unwrap();
        let r = import_into(&mut store, &root);
        assert_eq!((r.chunks_removed, r.chunks_added), (1, 0));
        assert_eq!(store.texts().unwrap(), Vec::<String>::new());
    }

    /// The control: a readable note's chunks are untouched by the next import, which writes nothing.
    #[test]
    fn a_readable_notes_chunks_are_untouched_by_the_next_import() {
        let (_dir, root, mem) = claude_dir();
        std::fs::write(mem.join("notes.md"), "# Tabs\nuse tabs\n").unwrap();
        std::fs::write(root.join("CLAUDE.md"), "# Tests\nfail first\n").unwrap();
        let mut store = BrainStore::memory().unwrap();
        import_into(&mut store, &root);
        let (texts, before) = (store.texts().unwrap(), store.total_changes());
        let r = import_into(&mut store, &root);
        assert_eq!((r.unchanged, r.chunks_removed, r.skipped.len()), (2, 0, 0));
        assert_eq!(store.total_changes(), before);
        assert_eq!(store.texts().unwrap(), texts);
    }

    /// A real note and a real `CLAUDE.md` still import.
    #[test]
    fn a_real_note_and_claude_md_still_import() {
        let (_dir, root, mem) = claude_dir();
        std::fs::write(mem.join("notes.md"), "# Tabs\nuse tabs\n").unwrap();
        std::fs::write(root.join("CLAUDE.md"), "# Tests\nfail first\n").unwrap();
        let (store, r) = import_all(&root);
        assert_eq!((r.files, r.chunks_added, r.skipped.len()), (2, 2, 0));
        assert_eq!(store.texts().unwrap().len(), 2);
        assert!(!sentinel(&store));
    }
}
