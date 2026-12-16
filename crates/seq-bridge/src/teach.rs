//! Explicit exports from the Browser recorder. The renderer never supplies a skill path.
use crate::teach_fs::Directory;
use seq_shell::{e, Api, R};
use sequence_core::{history_import, projectfiles::RuleFile, runfolder, skills, sync::Mutex};
use serde_json::{json, Value};
use std::{fs, io::ErrorKind};

static EXPORT: Mutex<()> = Mutex::new(());

fn document(p: &Value) -> R<&str> {
    p["text"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.contains('\0') && s.len() as u64 <= skills::MAX_READ)
        .ok_or("Enter instructions up to 64 KiB".into())
}

fn valid_slug(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !matches!(s, "con" | "prn" | "aux" | "nul")
        && !matches!(
            s.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

pub fn skill(p: &Value) -> R<Value> {
    let slug = p["dir"]
        .as_str()
        .filter(|s| valid_slug(s))
        .ok_or("Invalid skill slug")?;
    if p["scope"] != "user" || !p["project"].is_null() || !p["thread"].is_null() {
        return Err("Choose a personal skill".into());
    }
    let text = document(p)?;
    let (name, description) = skills::parse_skill_md(text);
    if name.as_deref() != Some(slug) || description.trim().is_empty() {
        return Err("Skill frontmatter must name the skill and describe when to use it".into());
    }
    let _guard = EXPORT.lock().map_err(e)?;
    let home_dir = skills::home_dir().ok_or("No home folder")?;
    let home = Directory::open(&fs::canonicalize(&home_dir).map_err(e)?)?;
    let claude = home.child(".claude", false)?;
    let paused = claude.path().join("skills-off");
    match fs::symlink_metadata(&paused) {
        Ok(_) => {
            let paused = Directory::open(&paused)?;
            match paused.path().join(slug).symlink_metadata() {
                Ok(_) => return Err("A skill with that name already exists".into()),
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(e(err)),
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(e(err)),
    }
    let base = claude.child("skills", false)?;
    let dir = base.child(slug, true)?;
    let result = dir.write("SKILL.md", text, true);
    drop(dir);
    if let Err(err) = result {
        base.remove_empty_child(slug);
        return Err(err);
    }
    Ok(Value::Null)
}

const AGENTS: &str = "AGENTS.md";

pub fn append_rule(api: &Api, p: &Value) -> R<Value> {
    if p["path"] != AGENTS
        || (!p["thread"].is_null() && (p["thread"].as_str().is_none() || !p["project"].is_null()))
    {
        return Err("Choose the project's AGENTS.md".into());
    }
    let text = document(p)?;
    let _guard = EXPORT.lock().map_err(e)?;
    let folder = super::files::folder(api, p)?;
    let root = Directory::open(&fs::canonicalize(&folder).map_err(e)?)?;
    runfolder::check(root.path())?;
    let path = root.path().join(AGENTS);
    let existing = if root.file_metadata(AGENTS)?.is_some() {
        String::from_utf8(history_import::read_selected(&path, 1_000_000)?).map_err(e)?
    } else {
        String::new()
    };
    let block = text.trim_end();
    let already_saved = existing.match_indices(block).any(|(at, _)| {
        (at == 0 || existing.as_bytes()[at - 1] == b'\n')
            && matches!(
                existing.as_bytes().get(at + block.len()),
                None | Some(b'\n')
            )
    });
    let text = if already_saved {
        existing
    } else {
        let mut updated = existing;
        if !updated.is_empty() {
            if !updated.ends_with('\n') {
                updated.push('\n');
            }
            if !updated.ends_with("\n\n") {
                updated.push('\n');
            }
        }
        updated.push_str(block);
        updated.push('\n');
        if updated.len() > 1_000_000 {
            return Err("That file is too large".into());
        }
        root.write(AGENTS, &updated, false)?;
        updated
    };
    let updated_at = fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|t| t.as_millis() as i64);
    Ok(json!(RuleFile {
        path: AGENTS.into(),
        exists: true,
        text,
        updated_at,
        too_large: false
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn skill_slug_rejects_path_components_and_windows_devices() {
        for input in [
            "..", "../a", "a/b", "a\\b", "A", "a\n", "com1", "nul", "---",
        ] {
            assert!(!valid_slug(input), "{input:?}");
        }
        assert!(valid_slug("check-order-2"));
    }

    #[test]
    fn exclusive_write_keeps_the_previous_document() {
        let dir = tempfile::tempdir().unwrap();
        let root = Directory::open(&dir.path().canonicalize().unwrap()).unwrap();
        let path = root.path().join("SKILL.md");
        root.write("SKILL.md", "first", true).unwrap();
        assert!(root.write("SKILL.md", "second", true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn teach_writes_reject_linked_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Directory::open(&tmp.path().canonicalize().unwrap()).unwrap();
        let outside = root.path().join("original");
        fs::write(&outside, "keep").unwrap();
        for (name, exclusive) in [(AGENTS, false), ("SKILL.md", true)] {
            let link = root.path().join(name);
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(root.write(name, "replace", exclusive).is_err());
            assert!(link.symlink_metadata().unwrap().is_symlink());
        }
        assert_eq!(fs::read_to_string(outside).unwrap(), "keep");
    }

    #[test]
    fn teach_exports_to_the_active_worktree() {
        use sequence_core::{
            approval::{ApprovalHub, Mode},
            store::Store,
        };
        use std::sync::Arc;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let project = root.join("project");
        let worktree = root.join("worktree");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&worktree).unwrap();
        let store = Store::memory_db().unwrap();
        let id = store
            .create_thread("Review orders", "claude", None)
            .unwrap();
        let project = project.to_str().unwrap();
        let folder = worktree.to_str().unwrap();
        store.set_thread_project(id, Some(project)).unwrap();
        store
            .set_thread_worktree(id, Some((folder, project)))
            .unwrap();
        let api = Api {
            store: Arc::new(Mutex::new(store)),
            trace_db_path: None,
            hub: ApprovalHub::new(Mode::Ask).0,
            socket: Default::default(),
            runs: Arc::default(),
            events: Arc::new(seq_shell::NoEvents),
            live: Default::default(),
        };
        append_rule(
            &api,
            &json!({ "thread": id.to_string(), "path": AGENTS, "text": "Check orders." }),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(worktree.join(AGENTS)).unwrap(),
            "Check orders.\n"
        );
        assert!(!Path::new(project).join(AGENTS).exists());
    }
}
