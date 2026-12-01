//! Direct messages with a teammate (UI wave 2 slice 10, owner Oct 29): clicking a teammate opens a message thread with it,
//! with no New chat dialog. An AI teammate's DM is one store thread per teammate (`app_kv` `teammate.<id>.dm`, and
//! `dm.thread.<n>` back to the teammate), kept out of the chat list (`list_threads`). Every turn in it is that teammate's
//! own direct turn (`run_agent` with `teammate`, the wave 43 path), judged in Ask, and its harness server lists one tool,
//! `workspace`, which only reads ([`workspace_call`]): search (chats and files), control (what is running, what is idle),
//! usage, and the chats the teammate is in.
use crate::{Api, R};
use seq_mcp::WorkspaceArgs;
use sequence_core::store::Thread;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

/// Told to the teammate at the top of every DM turn, after its persona: what this place is and what it can do here.
pub const DM_NOTE: &str = "This is a direct message with the person. Answer about the workspace from the workspace tool: search, control, usage, chats (the person's chats, channels and group chats), read (one chat's messages and files, by chat_id) and file (a file in a chat's folder or one it made, by chat_id and path). When the work needs a folder no chat here works in, ask the person which folder, or offer to delegate a thread that clones the repo, rather than stopping. To remember something the person asks you to keep, call teammate_memory with action add (scope global), and action list to recall it. Use delegate with title, prompt and optional agent/model/effort when the person asks you to start coding work, then await its result. Nothing else here changes files or chats.";

fn dm_key(mate: &str) -> String {
    format!("teammate.{mate}.dm")
}

/// The teammate's direct message thread, when it has one.
pub fn dm_thread(s: &Store, mate: &str) -> Option<i64> {
    s.kv(&dm_key(mate)).ok().flatten()?.parse().ok()
}

/// The teammate whose direct message `thread` is, if it is one (core reads the same key: the thread tools take no
/// reaction in a DM).
pub fn teammate_of(s: &Store, thread: i64) -> Option<String> {
    s.dm_teammate(thread).ok().flatten()
}

/// The teammate's DM thread, made the first time it is opened (in `project`, so its turns have a folder to read from). One
/// made before a folder was known takes the first folder it is opened with.
pub fn open(s: &Store, mate: &Teammate, project: Option<&str>) -> Result<i64, String> {
    let known = s
        .kv(&dm_key(&mate.id))
        .map_err(e)?
        .and_then(|v| v.parse::<i64>().ok());
    if let Some(id) = known {
        // A DM made before this Pilot was is a removed Pilot's that kept its id (Max's store, Nov 22: "Devin Bo" made
        // at 19:32 opened thread 4 from 01:16 with 96 messages). Let it go: a plain thread no Pilot owns, kept with its
        // history, and this Pilot starts a fresh DM. New ids are cleaned on insert (Store::put_teammate); this settles
        // the stores made before that.
        let made = s.thread_created_at(id).map_err(e)?;
        if made.is_some_and(|t| t < mate.created_at) {
            s.delete_kv(&dm_key(&mate.id)).map_err(e)?;
            s.delete_kv(&sequence_core::teammates::dm_thread_key(id))
                .map_err(e)?;
        }
    }
    let known = s
        .kv(&dm_key(&mate.id))
        .map_err(e)?
        .and_then(|v| v.parse::<i64>().ok());
    if let Some(id) = known {
        if let Some(t) = s.thread(id).map_err(e)? {
            if t.project.is_none() && project.is_some() {
                s.set_thread_project(id, project).map_err(e)?;
            }
            return Ok(id);
        }
    }
    let id = s
        .create_thread_as(&mate.name, &mate.agent, None, "chat", project)
        .map_err(e)?;
    s.set_kv(&dm_key(&mate.id), &id.to_string()).map_err(e)?;
    s.set_kv(&sequence_core::teammates::dm_thread_key(id), &mate.id)
        .map_err(e)?;
    Ok(id)
}

/// The threads a chat list shows: every thread but the DMs (a DM is reached through its teammate's row).
pub fn without_dms(s: &Store, threads: Vec<Thread>) -> Vec<Thread> {
    threads
        .into_iter()
        .filter(|t| teammate_of(s, t.id).is_none())
        .collect()
}

impl Api {
    /// Open (or make) the direct message with an AI teammate. Returns `{ thread_id, teammate }`.
    pub fn teammate_dm(&self, teammate: String, project: Option<String>) -> R<Value> {
        let s = self.store.lock().unwrap();
        let t = s
            .teammate(&teammate.trim().to_lowercase())
            .map_err(e)?
            .ok_or("That teammate is gone.")?;
        if t.device.is_some() {
            return Err(format!(
                "{} runs on another computer, so it answers in a chat there, not in a direct message here.",
                t.name
            ));
        }
        let project = project.filter(|p| !p.trim().is_empty());
        let id = open(&s, &t, project.as_deref())?;
        Ok(json!({ "thread_id": id, "teammate": crate::teammates::view(&t) }))
    }
}

/// What a DM run reads from: whose DM it is and its folder (files are searched there).
#[derive(Debug, Clone)]
pub struct DmCtx {
    pub teammate: String,
    pub folder: Option<PathBuf>,
}

/// Most rows one answer carries (a model reads every byte of it).
const MAX_ROWS: usize = 20;
const DEFAULT_ROWS: usize = 8;
/// The file search reads at most this many directory entries, this deep, and never inside these folders.
const MAX_ENTRIES: usize = 5_000;
const MAX_DEPTH: usize = 8;
const SKIP_DIRS: [&str; 6] = ["node_modules", "target", "dist", "build", "out", "vendor"];
/// The recent threads whose messages a search or the chats list reads (titles and previews of all threads are read).
const SCAN_THREADS: usize = 60;

fn in_progress(status: &str) -> bool {
    matches!(status, "running" | "waiting" | "queued")
}

fn words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(String::from)
        .collect()
}

fn hits(text: &str, words: &[String]) -> usize {
    let t = text.to_lowercase();
    words.iter().filter(|w| t.contains(w.as_str())).count()
}

fn clip(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n {
        one
    } else {
        format!("{}...", one.chars().take(n).collect::<String>())
    }
}

fn folder_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

/// The chat as an answer names it: its id, title, status and the folder it works in (by name, never a path).
fn chat_view(t: &Thread) -> Value {
    let mut v = json!({ "chat_id": t.id, "title": t.title, "status": t.status, "agent": t.agent });
    if let Some(p) = &t.project {
        v["project"] = Value::from(folder_name(p));
    }
    if let Some(parent) = t.parent_id {
        v["parent"] = Value::from(parent);
    }
    v
}

/// Every thread but the DMs, newest first.
fn threads(store: &Mutex<Store>) -> Result<Vec<Thread>, String> {
    let s = store.lock().unwrap();
    let mut all = without_dms(&s, s.threads().map_err(e)?);
    all.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    Ok(all)
}

/// One `workspace` call of a DM run. It only reads: the store's threads and messages, the usage database and file names
/// under the DM's folder. The store is locked only while it is read, never during the file walk.
pub fn workspace_call(
    store: &Mutex<Store>,
    usage: Option<&Mutex<seq_usage::Usage>>,
    ctx: &DmCtx,
    a: &WorkspaceArgs,
    now: i64,
) -> Result<Value, String> {
    let limit = a
        .limit
        .map(|n| (n as usize).clamp(1, MAX_ROWS))
        .unwrap_or(DEFAULT_ROWS);
    match a.action.as_str() {
        "search" => search(store, ctx, a.query.as_deref().unwrap_or_default(), limit),
        "control" => control(store, limit),
        "usage" => usage_view(usage, now),
        "chats" => chats(store, ctx, limit),
        "read" => read(store, a),
        "file" => file(store, a),
        x => Err(format!(
            "workspace has no action {x:?}: use search, control, usage, chats, read or file"
        )),
    }
}

fn search(store: &Mutex<Store>, ctx: &DmCtx, query: &str, limit: usize) -> Result<Value, String> {
    let ws = words(query);
    if ws.is_empty() {
        return Err("workspace search needs query: the words to look for".into());
    }
    let all = threads(store)?;
    let mut found: Vec<(usize, Value)> = vec![];
    for (i, t) in all.iter().enumerate() {
        let head = format!("{} {}", t.title, t.preview.clone().unwrap_or_default());
        let mut score = hits(&head, &ws) * 2;
        let mut snippet = t.preview.clone();
        if i < SCAN_THREADS {
            let msgs = store
                .lock()
                .unwrap()
                .text_messages(t.id, 200)
                .unwrap_or_default();
            if let Some((n, m)) = msgs
                .iter()
                .rev()
                .map(|m| (hits(&m.body, &ws), m))
                .max_by_key(|(n, _)| *n)
            {
                if n > 0 {
                    score += n;
                    snippet = Some(m.body.clone());
                }
            }
        }
        if score > 0 {
            let mut v = chat_view(t);
            if let Some(s) = snippet {
                v["snippet"] = Value::from(clip(&s, 160));
            }
            found.push((score, v));
        }
    }
    found.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    let chats: Vec<Value> = found.into_iter().take(limit).map(|(_, v)| v).collect();
    let files = ctx
        .folder
        .as_deref()
        .map(|f| search_files(f, &ws, limit))
        .unwrap_or_default();
    Ok(json!({ "query": query, "chats": chats, "files": files }))
}

/// File names under `root` that hold the most of `ws`, as paths relative to it with forward slashes. Bounded: at most
/// [`MAX_ENTRIES`] entries and [`MAX_DEPTH`] levels; hidden folders and build output are skipped; nothing is opened.
fn search_files(root: &Path, ws: &[String], limit: usize) -> Vec<Value> {
    let mut seen = 0usize;
    let mut found: Vec<(usize, String)> = vec![];
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if depth < MAX_DEPTH && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or(name.clone());
            let n = hits(&rel, ws);
            if n > 0 {
                found.push((n, rel));
            }
        }
        if seen > MAX_ENTRIES {
            break;
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.len().cmp(&b.1.len())));
    found
        .into_iter()
        .take(limit)
        .map(|(_, p)| json!({ "path": p }))
        .collect()
}

fn control(store: &Mutex<Store>, limit: usize) -> Result<Value, String> {
    let all = threads(store)?;
    let (busy, idle): (Vec<&Thread>, Vec<&Thread>) =
        all.iter().partition(|t| in_progress(&t.status));
    let s = store.lock().unwrap();
    let running: Vec<Value> = busy
        .iter()
        .take(limit)
        .map(|t| {
            let mut v = chat_view(t);
            if let Some(m) = s.thread_teammate(t.id) {
                v["teammate"] = Value::from(m.name);
            }
            v
        })
        .collect();
    let recent_idle: Vec<Value> = idle
        .iter()
        .filter(|t| t.parent_id.is_none())
        .take(limit.min(5))
        .map(|t| chat_view(t))
        .collect();
    Ok(json!({
        "summary": format!("{} in progress, {} idle", busy.len(), idle.len()),
        "in_progress": busy.len(),
        "idle": idle.len(),
        "running": running,
        "recent_idle": recent_idle,
    }))
}

fn usage_view(usage: Option<&Mutex<seq_usage::Usage>>, now: i64) -> Result<Value, String> {
    let Some(u) = usage else {
        return Ok(json!({ "note": "No usage has been read on this computer yet." }));
    };
    let s = u.lock().unwrap().summary(7, now, None).map_err(e)?;
    let mut by: Vec<(String, u64)> = vec![];
    for r in &s.by_agent {
        match by.iter_mut().find(|(p, _)| *p == r.provider) {
            Some((_, n)) => *n += r.tokens,
            None => by.push((r.provider.clone(), r.tokens)),
        }
    }
    by.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let limits: Vec<Value> = s
        .limits
        .iter()
        .map(|l| {
            json!({
                "provider": l.provider,
                "window": l.window,
                "used_pct": l.used_pct.round(),
                "resets_at": l.resets_at,
                "freshness": l.freshness,
            })
        })
        .collect();
    Ok(json!({
        "days": 7,
        "tokens": s.total_tokens.value,
        "api_equivalent_usd": (s.api_equivalent_usd.value * 100.0).round() / 100.0,
        "by_provider": by.into_iter().map(|(p, n)| json!({ "provider": p, "tokens": n })).collect::<Vec<_>>(),
        "limits": limits,
    }))
}

/// What a chat is, in the words the sidebar uses: a channel (an orchestrator session), a group chat (more than one person),
/// a coding thread (it works in a folder) or a chat.
fn kind_word(s: &Store, t: &Thread) -> &'static str {
    let people = s
        .chat_members(&sequence_core::groupchat::chat_id_of(t.id))
        .unwrap_or_default()
        .iter()
        .filter(|m| m.kind == sequence_core::group::MemberKind::Person)
        .count();
    if t.kind == "project" {
        "channel"
    } else if people > 1 {
        "group chat"
    } else if t.project.is_some() {
        "coding thread"
    } else {
        "chat"
    }
}

/// The person's chats, newest first (Walk Dec 1: "its chats list came back empty" when the teammate was in none): every
/// top-level chat but the DMs, and the side threads the teammate is in, each with its kind, whether it is running, and
/// how the teammate is in it when it is.
fn chats(store: &Mutex<Store>, ctx: &DmCtx, limit: usize) -> Result<Value, String> {
    let all = threads(store)?;
    let tag = format!("\"tm:{}\"", ctx.teammate);
    let s = store.lock().unwrap();
    let mut rows: Vec<Value> = vec![];
    let (mut total, mut running) = (0usize, 0usize);
    for (i, t) in all.iter().enumerate() {
        let live = in_progress(&t.status);
        running += usize::from(live);
        let how = if s
            .thread_teammate(t.id)
            .is_some_and(|m| m.id == ctx.teammate)
        {
            Some("its own thread")
        } else if s
            .thread_teammates(t.id)
            .is_ok_and(|v| v.iter().any(|(_, m)| m.id == ctx.teammate))
        {
            Some("member")
        } else if i < SCAN_THREADS
            && s.messages(t.id, 0, 500)
                .unwrap_or_default()
                .iter()
                .any(|m| m.kind == "who" && m.body.contains(&tag))
        {
            Some("asked directly")
        } else {
            None
        };
        // A side thread is listed only when it is the teammate's own (or it is in it): the rest belong to their chat.
        if t.parent_id.is_some() && how.is_none() {
            continue;
        }
        total += 1;
        if rows.len() >= limit {
            continue;
        }
        let mut v = chat_view(t);
        v["kind"] = Value::from(kind_word(&s, t));
        v["running"] = Value::from(live);
        if let Some(how) = how {
            v["how"] = Value::from(how);
        }
        if let Some(p) = &t.preview {
            v["last"] = Value::from(clip(p, 160));
        }
        rows.push(v);
    }
    Ok(json!({
        "summary": format!("{total} chats, {running} running"),
        "total": total,
        "chats": rows,
        "running": running,
    }))
}

/// The chat `a.chat_id` names (never a DM: those are read in their own thread).
fn chat_of(s: &Store, a: &WorkspaceArgs, what: &str) -> Result<Thread, String> {
    let id = a
        .chat_id
        .ok_or_else(|| format!("workspace {what} needs chat_id: from chats or search"))?;
    let t = s
        .thread(id)
        .map_err(e)?
        .filter(|t| teammate_of(s, t.id).is_none())
        .ok_or_else(|| format!("there is no chat {id}"))?;
    Ok(t)
}

/// One chat's newest messages, its files (artifacts) and the folder it works in, so the teammate can answer from it.
fn read(store: &Mutex<Store>, a: &WorkspaceArgs) -> Result<Value, String> {
    let s = store.lock().unwrap();
    let t = chat_of(&s, a, "read")?;
    let mut v = sequence_core::mychats::call(
        &s,
        None,
        &sequence_core::mychats::Ask {
            scope: None,
            action: "read".into(),
            query: None,
            chat_id: Some(t.id),
            limit: a.limit,
        },
    )?;
    v["kind"] = Value::from(kind_word(&s, &t));
    let files: Vec<Value> = s
        .artifacts_meta(t.id)
        .map_err(e)?
        .into_iter()
        .map(|m| json!({ "title": m.title, "path": m.path, "kind": m.kind }))
        .collect();
    v["files"] = Value::from(files);
    if t.project.is_some() {
        v["note"] =
            Value::from("Read a file in this chat's folder with action file, chat_id and path.");
    }
    Ok(v)
}

/// Most bytes `file` returns.
const MAX_FILE: usize = 100_000;

/// A file of one chat: an artifact it made (by key, path or title), else a file under the chat's folder. A path that
/// leaves the folder (absolute, `..`, or a link out of it) is refused.
fn file(store: &Mutex<Store>, a: &WorkspaceArgs) -> Result<Value, String> {
    let want = a
        .path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or("workspace file needs path: a file in the chat's folder, or a file the chat made")?;
    let (t, made) = {
        let s = store.lock().unwrap();
        let t = chat_of(&s, a, "file")?;
        let made = s.artifacts(t.id).map_err(e)?;
        (t, made)
    };
    let source = format!("chat {} \"{}\"", t.id, clip(&t.title, 160));
    if let Some(m) = made
        .iter()
        .rev()
        .find(|m| m.key == want || m.path == want || m.title == want)
    {
        let (text, cut) = cut(&m.content);
        return Ok(
            json!({ "source": source, "path": m.path, "text": text, "truncated": cut || m.truncated }),
        );
    }
    let Some(root) = t.project.as_deref() else {
        return Err(format!(
            "{source} made no file {want:?} and works in no folder"
        ));
    };
    let rel = Path::new(want);
    if rel.is_absolute()
        || rel.components().any(|c| {
            !matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
    {
        return Err(format!(
            "{want:?} is outside the chat's folder: give a path inside it"
        ));
    }
    let root =
        std::fs::canonicalize(root).map_err(|_| format!("the folder of {source} is gone"))?;
    let path = std::fs::canonicalize(root.join(rel))
        .map_err(|_| format!("{source} has no file {want:?} in its folder"))?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(format!("{want:?} is not a file in the chat's folder"));
    }
    let bytes = std::fs::read(&path).map_err(e)?;
    let (text, cut) = cut(&String::from_utf8_lossy(&bytes));
    Ok(
        json!({ "source": source, "path": want, "folder": folder_name(&root.to_string_lossy()), "text": text, "truncated": cut }),
    )
}

/// At most [`MAX_FILE`] bytes of `s`, cut on a character boundary, and whether it was cut.
fn cut(s: &str) -> (String, bool) {
    if s.len() <= MAX_FILE {
        return (s.to_string(), false);
    }
    let mut n = MAX_FILE;
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    (s[..n].to_string(), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::teammates::Teammate;

    fn mate(id: &str, name: &str) -> Teammate {
        serde_json::from_value(json!({ "id": id, "name": name, "agent": "claude" })).unwrap()
    }

    /// Max's walk (Nov 22, 02.png): a new Pilot is a fresh bot. A Pilot's id comes from a preset or a first name, so a
    /// new one can take the id a removed Pilot had; it must open a new, empty DM, never the removed one's history. The
    /// old conversation stays, as a plain thread no Pilot owns.
    #[test]
    fn a_new_pilot_on_a_removed_pilots_id_opens_a_fresh_dm() {
        let s = Store::memory_db().unwrap();
        let old = mate("reviewer", "Tester");
        s.put_teammate(&old).unwrap();
        let dm = open(&s, &old, None).unwrap();
        s.add_message(dm, "user", "text", "hi").unwrap();
        assert!(s.remove_teammate("reviewer").unwrap());

        let new = mate("reviewer", "Devin Bo");
        s.put_teammate(&new).unwrap();
        let fresh = open(&s, &new, None).unwrap();
        assert_ne!(fresh, dm, "the new Pilot gets its own DM thread");
        assert!(
            s.messages(fresh, 0, 100).unwrap().is_empty(),
            "and it starts empty"
        );
        assert_eq!(
            teammate_of(&s, dm),
            None,
            "the old DM is no longer any Pilot's"
        );
        assert_eq!(
            s.messages(dm, 0, 100).unwrap().len(),
            1,
            "its history is kept"
        );

        // Saving the same Pilot again (an edit) keeps its DM.
        s.put_teammate(&new).unwrap();
        assert_eq!(open(&s, &new, None).unwrap(), fresh);
    }

    /// A store from before the insert-time cleanup: the Pilot already exists and still points at a DM older than it.
    /// Its next DM opens fresh; the old conversation stays as a plain thread.
    #[test]
    fn a_pilot_whose_dm_predates_it_opens_a_fresh_dm() {
        let s = Store::memory_db().unwrap();
        let old = mate("reviewer", "Tester");
        s.put_teammate(&old).unwrap();
        let dm = open(&s, &old, None).unwrap();
        s.add_message(dm, "user", "text", "hi").unwrap();
        let made = s.thread_created_at(dm).unwrap().unwrap();
        // The newer Pilot as the old build left it: same id, made later, the DM keys untouched.
        let newer: Teammate = serde_json::from_value(json!({ "id": "reviewer", "name": "Devin Bo", "agent": "devin", "created_at": made + 5 })).unwrap();
        s.put_teammate(&newer).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10)); // the fresh DM is made after the Pilot, as in use
        assert_eq!(
            dm_thread(&s, "reviewer"),
            Some(dm),
            "the stale link, as Max's store has it"
        );

        let fresh = open(&s, &newer, None).unwrap();
        assert_ne!(fresh, dm, "a fresh DM");
        assert!(s.messages(fresh, 0, 100).unwrap().is_empty());
        assert_eq!(
            teammate_of(&s, dm),
            None,
            "the old thread is no Pilot's DM now"
        );
        assert_eq!(
            s.messages(dm, 0, 100).unwrap().len(),
            1,
            "and keeps its history"
        );
        assert_eq!(
            open(&s, &newer, None).unwrap(),
            fresh,
            "the fresh DM is kept from then on"
        );
    }

    fn args(action: &str, query: Option<&str>) -> WorkspaceArgs {
        WorkspaceArgs {
            action: action.into(),
            query: query.map(String::from),
            ..Default::default()
        }
    }

    /// Everything a store holds that a write would change: threads (with status, title, project) and every message.
    fn snapshot(s: &Store) -> String {
        let mut out = String::new();
        for t in s.threads().unwrap() {
            out.push_str(&format!("{t:?}\n"));
            for m in s.messages(t.id, 0, 10_000).unwrap() {
                out.push_str(&format!("  {} {} {} {}\n", m.id, m.role, m.kind, m.body));
            }
        }
        out
    }

    /// A workspace with: a chat about the launch that is running, an idle chat, a side thread of Juniper's, a chat where
    /// the person talked to Juniper directly, and Juniper's DM; a folder with a launch file and one inside node_modules.
    fn world() -> (Mutex<Store>, DmCtx, PathBuf) {
        let s = Store::memory_db().unwrap();
        let j = mate("juniper", "Juniper");
        s.put_teammate(&j).unwrap();
        s.put_teammate(&mate("homer", "Homer")).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "seq-dm-world-{}-{}",
            std::process::id(),
            rand_tag()
        ));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/launch")).unwrap();
        std::fs::write(dir.join("docs/launch-plan.md"), "x").unwrap();
        std::fs::write(dir.join("node_modules/launch/launch.js"), "x").unwrap();
        std::fs::write(dir.join("readme.md"), "x").unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let launch = s
            .create_thread_as("Plan the launch", "claude", None, "chat", Some(&folder))
            .unwrap();
        s.add_message(launch, "user", "text", "Draft the launch checklist")
            .unwrap();
        s.set_status(launch, "running").unwrap();
        let idle = s
            .create_thread_as("Fix the login bug", "codex", None, "chat", None)
            .unwrap();
        s.add_message(idle, "user", "text", "The login page loops")
            .unwrap();
        s.set_status(idle, "done").unwrap();
        let side = s
            .create_thread_as("Check CI", "claude", Some(idle), "chat", None)
            .unwrap();
        s.add_message(
            side,
            "agent",
            "teammate",
            &json!({ "type": "teammate", "id": "juniper", "name": "Juniper" }).to_string(),
        )
        .unwrap();
        s.set_status(side, "running").unwrap();
        let direct = s
            .create_thread_as("Release notes", "claude", None, "chat", None)
            .unwrap();
        crate::teammates::record_direct_turn(&s, direct, &j, "@juniper write the notes").unwrap();
        s.set_status(direct, "done").unwrap();
        let dm = open(&s, &j, Some(&folder)).unwrap();
        s.add_message(dm, "user", "text", "What is the launch status?")
            .unwrap();
        (
            Mutex::new(s),
            DmCtx {
                teammate: "juniper".into(),
                folder: Some(dir.clone()),
            },
            dir,
        )
    }

    /// The time, then a count: two tests starting in one clock tick must not share a folder (ticket 985).
    fn rand_tag() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    #[test]
    fn a_dm_is_one_thread_per_teammate_kept_out_of_the_chat_list() {
        let s = Store::memory_db().unwrap();
        let j = mate("juniper", "Juniper");
        let h = mate("homer", "Homer");
        let a = open(&s, &j, None).unwrap();
        // Opened again (with a folder now): the same thread, which takes the folder.
        assert_eq!(open(&s, &j, Some("C:/work/app")).unwrap(), a);
        assert_eq!(
            s.thread(a).unwrap().unwrap().project.as_deref(),
            Some("C:/work/app")
        );
        assert_eq!(
            open(&s, &j, Some("C:/other")).unwrap(),
            a,
            "a folder it has is kept"
        );
        let b = open(&s, &h, None).unwrap();
        assert_ne!(a, b, "each teammate has its own");
        assert_eq!(teammate_of(&s, a).as_deref(), Some("juniper"));
        assert_eq!(teammate_of(&s, b).as_deref(), Some("homer"));
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        assert_eq!(teammate_of(&s, chat), None);
        let listed: Vec<i64> = without_dms(&s, s.threads().unwrap())
            .iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(listed, vec![chat]);
    }

    /// The tool covers the four things a DM is asked about, and each answer is what the store says.
    #[test]
    fn the_dm_tool_answers_search_control_usage_and_chats() {
        let (store, ctx, dir) = world();
        let usage = seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
        let now = 1_800_000_000_000;
        usage
            .insert_run(seq_usage::RunUsage {
                provider: "claude".into(),
                account_id: "acc".into(),
                session_id: "s1".into(),
                project: String::new(),
                model: "fake-sonnet".into(),
                ts: now - 3_600_000,
                input: 1_000,
                output: 500,
                cache_write: 0,
                cache_read: 0,
                reasoning: 0,
                request_id: None,
                task_class: seq_usage::RunClass::Unknown,
            })
            .unwrap();
        let usage = Mutex::new(usage);
        let call = |a: &str, q: Option<&str>| {
            workspace_call(&store, Some(&usage), &ctx, &args(a, q), now).unwrap()
        };

        let found = call("search", Some("launch"));
        let titles: Vec<&str> = found["chats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["Plan the launch"], "{found}");
        assert_eq!(found["chats"][0]["snippet"], "Draft the launch checklist");
        assert!(
            found["chats"][0]["project"]
                .as_str()
                .unwrap()
                .starts_with("seq-dm-world"),
            "a folder by name, not a path: {found}"
        );
        let files: Vec<&str> = found["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap())
            .collect();
        assert_eq!(files, ["docs/launch-plan.md"], "node_modules is skipped");
        assert!(
            !found.to_string().contains("What is the launch status"),
            "the DM itself is never a search hit"
        );

        let c = call("control", None);
        assert_eq!(c["summary"], "2 in progress, 2 idle", "{c}");
        let running: Vec<&str> = c["running"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["title"].as_str().unwrap())
            .collect();
        assert!(
            running.contains(&"Plan the launch") && running.contains(&"Check CI"),
            "{c}"
        );
        let ci = c["running"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["title"] == "Check CI")
            .unwrap();
        assert_eq!(ci["teammate"], "Juniper");

        let u = call("usage", None);
        assert_eq!(u["tokens"], 1_500, "{u}");
        assert_eq!(u["by_provider"][0]["provider"], "claude");

        // Every chat of the person's, and the side threads the teammate is in; how it is in one when it is.
        let ch = call("chats", None);
        let rows: Vec<(&str, Option<&str>, bool)> = ch["chats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                (
                    x["title"].as_str().unwrap(),
                    x["how"].as_str(),
                    x["running"].as_bool().unwrap(),
                )
            })
            .collect();
        for want in [
            ("Check CI", Some("its own thread"), true),
            ("Release notes", Some("asked directly"), false),
            ("Plan the launch", None, true),
            ("Fix the login bug", None, false),
        ] {
            assert!(rows.contains(&want), "{want:?} in {ch}");
        }
        assert_eq!(rows.len(), 4, "not its DM: {ch}");
        assert_eq!(ch["summary"], "4 chats, 2 running");

        // No usage database on this computer: said plainly, not an error.
        let none = workspace_call(&store, None, &ctx, &args("usage", None), now).unwrap();
        assert!(none["note"].as_str().unwrap().contains("No usage"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Walk Dec 1 (03, 04, c/05): asked to read the person's threads, the Assistant said "its chats list came back
    /// empty"; asked to bring a thread's doc, "I can't retrieve the document itself". `chats` lists the person's chats,
    /// channels and group chats among them (never a DM or a side thread), `read` gives one chat's messages, and `file`
    /// a file in that chat's folder (model-factory.md), never one outside it.
    #[test]
    fn the_dm_reads_the_persons_chats_and_a_chats_messages_and_files() {
        let (store, ctx, dir) = world();
        let (launch, group) = {
            let s = store.lock().unwrap();
            let c = s
                .create_thread_as("brain-storming", "claude", None, "project", None)
                .unwrap();
            s.add_message(c, "user", "text", "Ideas for the grid")
                .unwrap();
            let g = s
                .create_thread_as("Max Feinberg", "claude", None, "chat", None)
                .unwrap();
            let chat = s.ensure_thread_chat(g).unwrap();
            for (id, name) in [("me", "Max"), ("maxf", "Max Feinberg")] {
                s.add_chat_member(&chat, &sequence_core::group::ChatMember::person(id, name))
                    .unwrap();
            }
            s.add_message(g, "user", "text", "See you at the review")
                .unwrap();
            let launch = s
                .threads()
                .unwrap()
                .into_iter()
                .find(|t| t.title == "Plan the launch")
                .unwrap()
                .id;
            (launch, g)
        };
        std::fs::write(dir.join("model-factory.md"), "# Model factory\nGrid notes").unwrap();
        let call = |a: WorkspaceArgs| workspace_call(&store, None, &ctx, &a, 0);
        let ch = call(args("chats", None)).unwrap();
        let rows: Vec<(&str, &str)> = ch["chats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (x["title"].as_str().unwrap(), x["kind"].as_str().unwrap()))
            .collect();
        for want in [
            ("brain-storming", "channel"),
            ("Max Feinberg", "group chat"),
            ("Plan the launch", "coding thread"),
            ("Fix the login bug", "chat"),
        ] {
            assert!(rows.contains(&want), "{want:?} in {ch}");
        }
        assert!(!rows.iter().any(|r| r.0 == "Juniper"), "never a DM: {ch}");
        let read = call(WorkspaceArgs {
            chat_id: Some(group),
            ..args("read", None)
        })
        .unwrap();
        assert!(read.to_string().contains("See you at the review"), "{read}");
        let file = |path: &str| {
            call(WorkspaceArgs {
                chat_id: Some(launch),
                path: Some(path.into()),
                ..args("file", None)
            })
        };
        let doc = file("model-factory.md").unwrap();
        assert!(
            doc["text"].as_str().unwrap().contains("Grid notes"),
            "{doc}"
        );
        assert!(
            file("../outside.md").is_err(),
            "never outside the chat's folder"
        );
        assert!(file("/etc/hosts").is_err(), "never an absolute path");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Read-only: every action leaves the store exactly as it was, and the folder's files untouched.
    #[test]
    fn every_dm_tool_action_leaves_the_store_and_files_as_they_were() {
        let (store, ctx, dir) = world();
        let usage = Mutex::new(seq_usage::Usage::memory(jiff::tz::TimeZone::UTC).unwrap());
        let before = snapshot(&store.lock().unwrap());
        let files_before: Vec<_> = walk(&dir);
        for (a, q) in [
            ("search", Some("launch login")),
            ("control", None),
            ("usage", None),
            ("chats", None),
        ] {
            workspace_call(&store, Some(&usage), &ctx, &args(a, q), 1_800_000_000_000).unwrap();
        }
        assert_eq!(snapshot(&store.lock().unwrap()), before);
        assert_eq!(walk(&dir), files_before);
        // And nothing outside the four actions runs.
        assert!(workspace_call(&store, None, &ctx, &args("write", None), 0).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn walk(d: &Path) -> Vec<(PathBuf, u64)> {
        let mut out = vec![];
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push((p.clone(), std::fs::metadata(&p).unwrap().len()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn a_dm_lists_and_keeps_its_teammates_memory_before_its_turn_binds_a_run() {
        use seq_mcp::{lists, Caps, TeammateMemoryArgs, DEFAULT_MAX_DEPTH};
        let s = Store::memory_db().unwrap();
        s.put_teammate(&mate("tester", "Tester")).unwrap();
        let t = s.teammate("tester").unwrap().unwrap();
        let thread = open(&s, &t, None).unwrap();
        // An MCP server lists its tools when the CLI starts, before the turn binds its run to the teammate.
        let run = crate::teammates::mate_of_run(&s, "dm-run", thread);
        let caps = Caps {
            dm: teammate_of(&s, thread).is_some(),
            teammate: run.is_some(),
            ..Caps::default()
        };
        for tool in ["workspace", "teammate_memory"] {
            assert!(lists(tool, 0, DEFAULT_MAX_DEPTH, caps), "{tool}: {caps:?}");
        }
        let call = |action: &str, text: Option<&str>| TeammateMemoryArgs {
            action: action.into(),
            text: text.map(String::from),
            scope: Some("global".into()),
            id: None,
        };
        let mine = run.unwrap();
        crate::teammates::memory_call(&s, &mine, &call("add", Some("likes queued tickets first")))
            .unwrap();
        let listed = crate::teammates::memory_call(&s, &mine, &call("list", None)).unwrap();
        assert!(
            listed.to_string().contains("likes queued tickets first"),
            "{listed}"
        );
    }
}
