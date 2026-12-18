//! The renderer selects sessions, never files to open. Always rediscover under the CLI homes.
use seq_shell::{e, Api, R};
use seq_usage::{sources::SessionMeta, LogRoot};
use sequence_core::{
    envapi::real,
    history_import,
    setup_import::{
        apply::{home_var, source_root},
        Source,
    },
    sync::Mutex,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

const PAGE: usize = 200;

#[derive(Serialize, Deserialize)]
pub struct Item {
    key: String,
    file: String,
    path: String,
    resolved: String,
    at: u64,
    #[serde(default)]
    sensitive: bool,
}

struct Catalog {
    roots: [(Source, LogRoot); 2],
    seen: HashSet<String>,
    folders: Folders,
}

// One snapshot per list or import. Import always starts with an empty cache.
struct Folders {
    sensitive: HashSet<PathBuf>,
    worktrees: PathBuf,
    resolved: HashMap<PathBuf, Option<PathBuf>>,
}

fn catalog(api: &Api) -> R<Catalog> {
    let live = api.live.get().ok_or("No local home")?;
    let home = &live.home;
    let root = |source| {
        let custom = std::env::var_os(home_var(source))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && (!cfg!(debug_assertions) || p.starts_with(home)));
        source_root(source, home, custom.as_deref())
    };
    let roots = [
        (Source::Claude, LogRoot::claude("", &root(Source::Claude))),
        (Source::Codex, LogRoot::codex("", &root(Source::Codex))),
    ];
    let mut sensitive = HashSet::new();
    for folder in [
        home.clone(),
        source_root(Source::Claude, home, None),
        source_root(Source::Codex, home, None),
        root(Source::Claude),
        root(Source::Codex),
    ] {
        if let Some(dir) = real(&folder) {
            sensitive.insert(dir);
        }
    }
    let worktrees = live.data.join(sequence_core::worktree::FOLDER);
    let mut seen = api.reads(|db| db.imported_keys().map_err(e))?;
    // Runs made before the session registry are still identified in Nova's usage ledger.
    let usage = live.data.join("usage.db");
    if usage.try_exists().map_err(e)? {
        let db = seq_usage::Usage::open_read_only(usage, jiff::tz::TimeZone::UTC).map_err(e)?;
        seen.extend(db.nova_sessions().map_err(e)?);
    }
    Ok(Catalog {
        roots,
        seen,
        folders: Folders {
            sensitive,
            worktrees: real(&worktrees).unwrap_or(worktrees),
            resolved: HashMap::new(),
        },
    })
}

fn read(
    folders: &mut Folders,
    never: &history_import::Never,
    source: Source,
    logs: &LogRoot,
    path: &Path,
    preview: bool,
    oversized: &mut usize,
) -> Option<(Item, history_import::Session, String)> {
    let mut meta = SessionMeta::default();
    let session = never
        .read_project_session(source, logs.dir.parent()?, path, preview, |row| {
            meta.observe(&logs.provider, row)
        })
        .inspect_err(|why| {
            if *why == "not_a_file_or_too_large"
                && path
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > history_import::FILE_MAX)
            {
                *oversized += 1;
            }
        })
        .ok()??;
    let folder = Path::new(&meta.cwd);
    if !folder.is_absolute()
        || meta.cwd.starts_with("//")
        || meta.cwd.starts_with(r"\\")
        || meta.cwd.chars().any(char::is_control)
    {
        return None;
    }
    let canonical = folders
        .resolved
        .entry(folder.to_owned())
        .or_insert_with(|| real(folder).filter(|p| p.is_dir()))
        .as_ref()?;
    if canonical.starts_with(&folders.worktrees) {
        return None;
    }
    let sensitive = canonical.parent().is_none() || folders.sensitive.contains(canonical);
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
        resolved: canonical.to_str()?.to_owned(),
        sensitive,
        at,
    };
    Some((item, session, meta.model))
}

pub fn list(api: &Api, p: Value) -> R<Value> {
    let mut catalog = catalog(api)?;
    let previous: Vec<String> = match p.get("seen") {
        Some(keys) => serde_json::from_value(keys.clone()).map_err(e)?,
        None => Vec::new(),
    };
    catalog.seen.extend(previous);
    let mut oversized = 0;
    let mut items = Vec::new();
    let mut more = false;
    for (source, logs) in &catalog.roots {
        let never = history_import::Never::under(logs.dir.parent().ok_or("Missing CLI home")?);
        let mut count = 0;
        for path in logs.transcripts() {
            if path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|file| catalog.seen.contains(&format!("{}:{file}", logs.provider)))
            {
                continue;
            }
            let Some((item, _, _)) = read(
                &mut catalog.folders,
                &never,
                *source,
                logs,
                &path,
                true,
                &mut oversized,
            ) else {
                continue;
            };
            if !catalog.seen.insert(item.key.clone()) {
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
    Ok(json!({"items":items,"more":more,"oversized":oversized}))
}

pub fn import(api: &Api, items: Vec<Item>) -> R<Value> {
    let _permit = exclusive()?;
    let mut catalog = catalog(api)?;
    let batch = sequence_core::ids::new_id().to_string();
    let mut selected: HashMap<_, _> = items
        .into_iter()
        .map(|i| ((i.key, i.resolved), (i.file, i.path, i.sensitive)))
        .collect();
    let total = selected.len();
    let names: HashSet<_> = selected.values().map(|(file, ..)| file.clone()).collect();
    let (mut added, mut skipped, mut newest) = (0, 0, None);
    let progress = |done: usize| {
        api.events
            .emit("history://progress", json!({"done":done,"total":total}))
    };
    progress(0);
    for (source, logs) in &catalog.roots {
        let never = history_import::Never::under(logs.dir.parent().ok_or("Missing CLI home")?);
        for path in logs.transcripts() {
            if !path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| names.contains(s))
            {
                continue;
            }
            let Some((item, mut session, model)) = read(
                &mut catalog.folders,
                &never,
                *source,
                logs,
                &path,
                false,
                &mut 0,
            ) else {
                continue;
            };
            let identity = (item.key, item.resolved);
            let Some((file, label, was_sensitive)) = selected.get(&identity) else {
                continue;
            };
            // A CLI home can move onto the same project after the person saw the picker.
            if item.file != *file || item.path != *label || (item.sensitive && !was_sensitive) {
                continue;
            }
            selected.remove(&identity);
            let (key, folder) = identity;
            let file_key = std::mem::replace(&mut session.key, key);
            if catalog.seen.contains(&session.key) || catalog.seen.contains(&file_key) {
                skipped += 1;
                progress(added + skipped);
                continue;
            }
            let id = api
                .store
                .lock()
                .map_err(e)?
                .import_project_session(
                    &logs.provider,
                    &session,
                    &file_key,
                    &folder,
                    &model,
                    Some(&batch),
                )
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
        json!({"batch":(added>0).then_some(batch),"added":added,"skipped":skipped,"failed":failed,"thread":newest.map(|(_,id)| id.to_string())}),
    )
}

// An undo cannot split an import that is still writing receipts.
fn exclusive() -> R<std::sync::MutexGuard<'static, ()>> {
    static IMPORT: Mutex<()> = Mutex::new(());
    IMPORT
        .try_lock()
        .map_err(|_| "An import is already in progress".into())
}

pub fn undo(api: &Api, batch: &str) -> R<Value> {
    let _permit = exclusive()?;
    let threads = api.store.lock().map_err(e)?.undo_import(batch).map_err(e)?;
    Ok(json!({"removed":threads.len(),"threads":threads}))
}
