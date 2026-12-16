//! Explicit exports from the Browser recorder. The renderer never supplies a skill path.
use seq_shell::{e, Api, R};
use sequence_core::{history_import, projectfiles::RuleFile, skills, sync::Mutex};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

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

fn plain(path: &Path) -> R<()> {
    if path.canonicalize().map_err(e)? != path {
        return Err("Linked export paths are not supported".into());
    }
    Ok(())
}

fn directory(path: &Path) -> R<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::AlreadyExists && path.is_dir() => plain(path),
        Err(err) => Err(e(err)),
    }
}

fn write(path: &Path, text: &str, exclusive: bool) -> R<()> {
    let temp = path.with_file_name(format!(".nova-teach-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(e)?;
    let result = file.write_all(text.as_bytes()).and_then(|()| {
        if let (false, Ok(meta)) = (exclusive, fs::metadata(path)) {
            file.set_permissions(meta.permissions())?;
        }
        Ok(())
    });
    drop(file);
    let result = result.and_then(|()| {
        if exclusive {
            fs::hard_link(&temp, path)
        } else {
            fs::rename(&temp, path)
        }
    });
    let _ = fs::remove_file(&temp);
    result.map_err(e)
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
    let home = skills::home_dir()
        .ok_or("No home folder")?
        .canonicalize()
        .map_err(e)?;
    let claude = home.join(".claude");
    directory(&claude)?;
    let paused = claude.join("skills-off");
    match fs::symlink_metadata(&paused) {
        Ok(_) => {
            plain(&paused)?;
            if paused.join(slug).symlink_metadata().is_ok() {
                return Err("A skill with that name already exists".into());
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(e(err)),
    }
    let base = claude.join("skills");
    directory(&base)?;
    let dir = base.join(slug);
    fs::create_dir(&dir).map_err(|err| {
        if err.kind() == ErrorKind::AlreadyExists {
            "A skill with that name already exists".into()
        } else {
            e(err)
        }
    })?;
    if let Err(err) = write(&dir.join("SKILL.md"), text, true) {
        let _ = fs::remove_dir(&dir);
        return Err(err);
    }
    Ok(Value::Null)
}

const AGENTS: &str = "AGENTS.md";

pub fn append_rule(api: &Api, p: &Value) -> R<Value> {
    if p["path"] != AGENTS || !p["thread"].is_null() {
        return Err("Choose the project's AGENTS.md".into());
    }
    let text = document(p)?;
    let root = super::files::folder(api, p)?.canonicalize().map_err(e)?;
    let _guard = EXPORT.lock().map_err(e)?;
    let path = root.join(AGENTS);
    let existing = match fs::symlink_metadata(&path) {
        Ok(_) => {
            plain(&path)?;
            String::from_utf8(history_import::read_whole(&root, &path, 1_000_000)?).map_err(e)?
        }
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(err) => return Err(e(err)),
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
        write(&path, &updated, false)?;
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
        let path = dir.path().join("SKILL.md");
        write(&path, "first", true).unwrap();
        assert!(write(&path, "second", true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
