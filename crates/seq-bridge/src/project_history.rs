//! The renderer selects sessions, never files to open. Always rediscover under the CLI homes.
use seq_shell::{e, Api, R};
use seq_usage::{sources::SessionMeta, LogRoot};
use sequence_core::{
    history_import,
    setup_import::{
        apply::{home_var, source_root},
        Source,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const PAGE: usize = 200;

#[derive(Serialize, Deserialize)]
pub struct Item {
    key: String,
    file: String,
    path: String,
    at: u64,
}

fn roots(api: &Api) -> R<[(Source, LogRoot); 2]> {
    let home = &api.live.get().ok_or("No local home")?.home;
    let root = |source| {
        let custom = std::env::var_os(home_var(source))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && (!cfg!(debug_assertions) || p.starts_with(home)));
        source_root(source, home, custom.as_deref())
    };
    Ok([
        (Source::Claude, LogRoot::claude("", &root(Source::Claude))),
        (Source::Codex, LogRoot::codex("", &root(Source::Codex))),
    ])
}

fn read(
    source: Source,
    logs: &LogRoot,
    path: &Path,
    preview: bool,
) -> Option<(Item, history_import::Session, String)> {
    let mut meta = SessionMeta::default();
    let session =
        history_import::read_project_session(source, logs.dir.parent()?, path, preview, |row| {
            meta.observe(&logs.provider, row)
        })
        .ok()??;
    let folder = Path::new(&meta.cwd);
    if !folder.is_absolute()
        || meta.cwd.starts_with("//")
        || meta.cwd.starts_with(r"\\")
        || meta.cwd.chars().any(char::is_control)
        || !folder.is_dir()
    {
        return None;
    }
    let file = path.file_stem()?.to_str()?.to_owned();
    let id = if source == Source::Claude && meta.session.is_empty() {
        &file
    } else {
        &meta.session
    };
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let at = path
        .symlink_metadata()
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    let item = Item {
        key: format!("{}:{id}", logs.provider),
        file,
        path: meta.cwd,
        at,
    };
    Some((item, session, meta.model))
}

pub fn list(api: &Api, p: Value) -> R<Value> {
    let mut seen: HashSet<String> = match p.get("seen") {
        Some(keys) => serde_json::from_value(keys.clone()).map_err(e)?,
        None => HashSet::new(),
    };
    seen.extend(api.reads(|db| db.imported_keys().map_err(e))?);
    let mut items = Vec::new();
    let mut more = false;
    for (source, logs) in roots(api)? {
        let mut count = 0;
        for path in logs.transcripts() {
            if path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|file| seen.contains(&format!("{}:{file}", logs.provider)))
            {
                continue;
            }
            let Some((item, _, _)) = read(source, &logs, &path, true) else {
                continue;
            };
            if !seen.insert(item.key.clone()) {
                continue;
            }
            if count == PAGE {
                more = true;
                break;
            }
            items.push(item);
            count += 1;
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.at));
    Ok(json!({"items":items,"more":more}))
}

pub fn import(api: &Api, items: Vec<Item>) -> R<Value> {
    let total = items.len();
    let mut selected: HashSet<_> = items.into_iter().map(|i| (i.key, i.file, i.path)).collect();
    let names: HashSet<_> = selected.iter().map(|(_, file, _)| file.clone()).collect();
    let (mut added, mut skipped, mut newest) = (0, 0, None);
    let progress = |done: usize| {
        api.events
            .emit("history://progress", json!({"done":done,"total":total}))
    };
    progress(0);
    for (source, logs) in roots(api)? {
        for path in logs.transcripts() {
            if !path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| names.contains(s))
            {
                continue;
            }
            let Some((item, mut session, model)) = read(source, &logs, &path, false) else {
                continue;
            };
            if !selected.remove(&(item.key.clone(), item.file, item.path.clone())) {
                continue;
            }
            let file_key = std::mem::replace(&mut session.key, item.key);
            let id = api
                .store
                .lock()
                .map_err(e)?
                .import_project_session(&logs.provider, &session, &file_key, &item.path, &model)
                .map_err(e)?;
            if let Some(id) = id {
                added += 1;
                newest = newest.max(Some((item.at, id)));
            } else {
                skipped += 1;
            }
            progress(added + skipped);
        }
    }
    let failed = total - added - skipped;
    if failed > 0 {
        progress(total);
    }
    Ok(
        json!({"added":added,"skipped":skipped,"failed":failed,"thread":newest.map(|(_,id)| id.to_string())}),
    )
}
