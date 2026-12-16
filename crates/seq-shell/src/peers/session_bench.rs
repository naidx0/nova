//! What a guest of a live coding thread (`session.rs`) sees of the host's workspace, read only: the thread's files,
//! its uncommitted changes, the preview the host shares and the output of the host's terminal in that thread.
//!
//! The host answers only a member of the session, checked against the live roster on every request and again before
//! each answer leaves, and reads only under the folder the thread runs in, from its own store: a guest names a relative
//! path and nothing else (`sequence_core::envapi::thread::guest_file`). Nothing here goes through the device circle or
//! Connect. A guest that leaves or is removed, or a thread no longer shared, drops its terminal and preview views at once.
use super::{
    commands::{now_ms, Peers},
    machine::Machine,
    thread_files::{self, Wire},
};
use crate::{e, Api, R};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use seq_peer::id::KeyId;
use sequence_core::{
    envapi::thread::{self as confine, NO_FOLDER},
    ids::new_id,
    proof::redact_secrets,
    sync::Mutex,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

/// The workspace methods a guest may ask the host. Nothing writes: there is no save and no terminal input.
pub const METHODS: [&str; 9] = [
    "session.files.list",
    "session.files.read",
    "session.changes",
    "session.preview.open",
    "session.preview.read",
    "session.preview.close",
    "session.terminal.open",
    "session.terminal.read",
    "session.terminal.close",
];

pub fn is_bench(method: &str) -> bool {
    METHODS.contains(&method)
}

/// What a guest is told when its host does not answer: the guest never reads its own disk in the host's place.
pub const HOST_OFFLINE: &str = "Host offline";
const CLOSED: &str = "This shared thread is unavailable.";
const DENIED: &str = "The host has not granted this access.";
const NO_TERMINAL: &str = "The host has no terminal open in this thread.";
const VIEW_CLOSED: &str = "This view closed.";
const NO_PREVIEW: &str = "The host is not sharing a preview.";
const OTHER_PAGE: &str = "Only the preview the host shares opens here.";
const BIG_PREVIEW: &str = "The preview is too large to share.";
const NOT_TEXT: &str = "That file is not text.";

/// Files a listing names at most.
const LIST_MAX: usize = 5000;
/// Changed files a comparison names at most.
const CHANGES_MAX: usize = 2000;
/// Bytes of one file a guest reads at most, as the host's own editor opens.
pub const READ_MAX: u64 = 1024 * 1024;
/// Base64 bytes of one preview picture at most: it goes in one frame.
const SHOT_MAX: usize = 640 * 1024;
/// Bytes of a terminal's recent output kept for guests.
const TAIL_MAX: usize = 64 * 1024;
/// Requests one member may have running on the host at once.
const BUSY_MAX: usize = 4;

/// One member's open views of the host's workspace: a terminal (its handle and the terminal it shows) and a preview.
#[derive(Default)]
pub(super) struct View {
    terminal: Option<(String, String)>,
    preview: Option<String>,
}

/// A terminal's recent output, for guests of the thread it runs in. `start` counts the bytes cut from the front.
struct Tail {
    thread: i64,
    id: String,
    start: u64,
    text: String,
    open: bool,
}

static TAILS: Mutex<Vec<Tail>> = Mutex::new(Vec::new());

fn tails() -> std::sync::MutexGuard<'static, Vec<Tail>> {
    TAILS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The host opened terminal `id` in thread `thread`'s folder: its output is kept for that thread's guests.
pub fn terminal_opened(thread: i64, id: &str) {
    let mut t = tails();
    t.retain(|x| x.id != id);
    if t.len() >= 32 {
        if let Some(i) = t.iter().position(|x| !x.open) {
            t.remove(i);
        } else {
            t.remove(0);
        }
    }
    t.push(Tail {
        thread,
        id: id.into(),
        start: 0,
        text: String::new(),
        open: true,
    });
}

/// Output of terminal `id`: kept when the terminal belongs to a thread, the last [`TAIL_MAX`] bytes.
pub fn terminal_output(id: &str, data: &str) {
    let mut t = tails();
    let Some(tail) = t.iter_mut().find(|x| x.id == id) else {
        return;
    };
    tail.text.push_str(data);
    if tail.text.len() > TAIL_MAX {
        let mut cut = tail.text.len() - TAIL_MAX;
        while !tail.text.is_char_boundary(cut) {
            cut += 1;
        }
        tail.text.drain(..cut);
        tail.start += cut as u64;
    }
}

/// Terminal `id` ended.
pub fn terminal_closed(id: &str) {
    if let Some(tail) = tails().iter_mut().find(|x| x.id == id) {
        tail.open = false;
    }
}

/// The terminal guests of thread `tid` see: the newest open one, else the newest that ended.
fn terminal_of(tid: i64) -> Option<String> {
    let t = tails();
    let mine = || t.iter().rev().filter(|x| x.thread == tid);
    (mine().find(|x| x.open).or_else(|| mine().next())).map(|x| x.id.clone())
}

/// Terminal `id`'s output after byte `cursor`: all it keeps when the cursor is gone from it (`reset`).
fn terminal_since(id: &str, cursor: Option<u64>) -> R<Value> {
    let t = tails();
    let tail = t.iter().find(|x| x.id == id).ok_or(VIEW_CLOSED)?;
    let end = tail.start + tail.text.len() as u64;
    let from = cursor
        .filter(|c| *c >= tail.start && *c <= end)
        .and_then(|c| usize::try_from(c - tail.start).ok())
        .filter(|i| tail.text.is_char_boundary(*i));
    let data = &tail.text[from.unwrap_or(0)..];
    Ok(
        json!({"data": redact_secrets(data), "cursor": end, "open": tail.open, "reset": from.is_none()}),
    )
}

/// The thread a member of `chat` asks about and the folder it runs in on this computer, from this computer's store;
/// else why not. Asked again before every answer leaves.
fn admit(api: &Api, m: &Machine, chat: &str, key: KeyId) -> R<(i64, PathBuf)> {
    let h = m.hosted(chat).ok_or(CLOSED)?;
    if key == m.key() {
        return Err(DENIED.into());
    }
    if h.state() != &seq_peer::HostState::Active || h.roster().person_by_key(&key).is_none() {
        return Err(CLOSED.into());
    }
    let s = api.store.lock().map_err(e)?;
    let tid = s.shared_thread(chat).map_err(e)?.ok_or(CLOSED)?;
    if s.shared_session_for(tid).map_err(e)?.as_deref() != Some(chat)
        || s.thread_owner(tid)?.is_some()
    {
        return Err(CLOSED.into());
    }
    let t = s.thread(tid).map_err(e)?.ok_or(CLOSED)?;
    if t.agent == "shared" {
        return Err(CLOSED.into());
    }
    let folder = (t.worktree.map(|w| w.path).or(t.project)).ok_or(NO_FOLDER)?;
    Ok((tid, PathBuf::from(folder)))
}

/// Member `key`'s views of `chat`.
fn view<'a>(m: &'a mut Machine, chat: &str, key: KeyId) -> &'a mut View {
    let views = m.sessions.views.entry(chat.into()).or_default();
    views.entry(key).or_default()
}

/// The host answering a workspace request of member `key` of coding session `chat`. Public so a test can ask as
/// anyone; it decides who may know anything itself.
pub fn serve(
    api: &Api,
    peers: &Peers,
    chat: &str,
    key: KeyId,
    method: &str,
    p: &Value,
) -> R<Value> {
    let (tid, folder) = peers.with_quiet(|m| admit(api, m, chat, key))?;
    let own = sequence_core::runfolder::own_folders()
        .map(|(_, own)| own)
        .unwrap_or_default();
    let handle = || p["handle"].as_str().unwrap_or_default().to_owned();
    let result = match method {
        "session.files.list" => list(&folder, &own)?,
        "session.files.read" => read(
            &folder,
            p["path"].as_str().unwrap_or_default(),
            p["side"].as_str() == Some("before"),
            p["offset"].as_u64().unwrap_or(0),
            &own,
        )?,
        "session.changes" => changes(&folder, &own)?,
        "session.terminal.open" => {
            let id = terminal_of(tid).ok_or(NO_TERMINAL)?;
            let handle = new_id().to_hyphenated();
            peers.with_quiet(|m| {
                view(m, chat, key).terminal = Some((handle.clone(), id.clone()));
                Ok(())
            })?;
            let mut out = terminal_since(&id, None)?;
            out["handle"] = json!(handle);
            out
        }
        "session.terminal.read" => {
            let id = peers.with_quiet(|m| {
                Ok((view(m, chat, key).terminal.as_ref())
                    .filter(|(h, _)| *h == handle())
                    .map(|(_, id)| id.clone()))
            })?;
            terminal_since(&id.ok_or(VIEW_CLOSED)?, p["cursor"].as_u64())?
        }
        "session.preview.open" | "session.preview.read" => {
            let inspect =
                (api.live.get().and_then(|l| l.preview.get()).cloned()).ok_or(NO_PREVIEW)?;
            let held = if method == "session.preview.open" {
                let h = new_id().to_hyphenated();
                peers.with_quiet(|m| {
                    view(m, chat, key).preview = Some(h.clone());
                    Ok(())
                })?;
                h
            } else {
                handle()
            };
            let mut frame = preview_frame(&*inspect, p["url"].as_str())?;
            frame["handle"] = json!(held);
            frame
        }
        "session.terminal.close" | "session.preview.close" => {
            peers.with_quiet(|m| {
                let v = view(m, chat, key);
                if method == "session.terminal.close" {
                    v.terminal = None;
                } else {
                    v.preview = None;
                }
                Ok(())
            })?;
            json!(true)
        }
        _ => return Err(DENIED.into()),
    };
    // The member may have left, been removed or lost the thread while this ran: nothing goes to them then.
    peers.with_quiet(|m| {
        admit(api, m, chat, key)?;
        let v = view(m, chat, key);
        let held = match method {
            "session.terminal.open" | "session.terminal.read" => {
                v.terminal.as_ref().map(|(h, _)| h)
            }
            "session.preview.open" | "session.preview.read" => v.preview.as_ref(),
            _ => return Ok(()),
        };
        match held {
            Some(h) if result["handle"] == *h || *h == handle() => Ok(()),
            _ => Err(VIEW_CLOSED.into()),
        }
    })?;
    Ok(result)
}

/// The host receiving one workspace request, off the pump: at most [`BUSY_MAX`] per member at once.
pub(super) fn receive(
    api: &std::sync::Arc<Api>,
    peers: &Peers,
    chat: &str,
    key: KeyId,
    (id, method, args): (String, String, Value),
    deadline: i64,
) {
    let slot = (chat.to_owned(), key);
    let taken = peers.with_quiet(|m| {
        let n = m.sessions.busy.entry(slot.clone()).or_default();
        let free = *n < BUSY_MAX;
        if free {
            *n += 1;
        }
        Ok(free)
    });
    let (api, peers, chat) = (api.clone(), peers.clone(), chat.to_owned());
    crate::rt::spawn_blocking(move || {
        let result = match taken {
            Ok(true) if now_ms() < deadline => serve(&api, &peers, &chat, key, &method, &args),
            Ok(true) => Err("This request expired.".to_owned()),
            _ => Err("The host is busy. Try again.".to_owned()),
        };
        let reply = json!([id, result]).to_string();
        let _ = peers.with(|m| {
            if matches!(taken, Ok(true)) {
                if let Some(n) = m.sessions.busy.get_mut(&slot) {
                    *n = n.saturating_sub(1);
                }
            }
            m.with_host(&chat, |h, _| h.session_reply(key, reply, now_ms()))
        });
    });
}

/// The guest's side of a workspace request: `ask` sends one request to the host. A whole file comes page by page and
/// is checked as it comes ([`thread_files::whole`]); a host that does not answer is [`HOST_OFFLINE`].
pub(super) fn guest(method: &str, args: &Value, ask: impl Fn(&Value) -> R<Value>) -> R<Value> {
    let ask = |a: &Value| {
        ask(a).map_err(|why| match why.as_str() {
            "Host did not respond." => HOST_OFFLINE.to_owned(),
            _ => why,
        })
    };
    if method != "session.files.read" {
        return ask(args);
    }
    let name = (args["name"].as_str().or(args["path"].as_str())).ok_or("Missing file name")?;
    let side = |side: &str| -> R<(Wire, Vec<u8>)> {
        thread_files::whole(
            |offset| ask(&json!({"path": name, "side": side, "offset": offset})),
            READ_MAX,
        )
    };
    let text = |(wire, bytes): (Wire, Vec<u8>)| -> R<String> {
        if !wire.mime.starts_with("text/") {
            return Err(NOT_TEXT.into());
        }
        String::from_utf8(bytes).map_err(|_| NOT_TEXT.into())
    };
    let after = text(side("after")?)?;
    let before = text(side("before")?)?;
    Ok(json!({"before": before, "after": after, "read_only": true}))
}

fn git(dir: &Path, args: &[&str], max: usize) -> R<Option<Vec<u8>>> {
    let mut c = std::process::Command::new("git");
    sequence_core::process::hide_console(&mut c);
    c.arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null());
    let out = sequence_core::process::run_bounded(c, Duration::from_secs(15), max)
        .map_err(|_| "Git is not available on the host.")?;
    if out.timed_out || out.truncated {
        return Err("The host's repository is too large to read here.".into());
    }
    Ok(out.success().then_some(out.stdout))
}

fn names(out: &[u8]) -> impl Iterator<Item = String> + '_ {
    (out.split(|b| *b == 0))
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

/// The files of the thread's folder a guest may see, tracked and untracked but not ignored, at most [`LIST_MAX`];
/// a folder outside git is walked, leaving out hidden and build folders.
pub fn list(folder: &Path, own: &[PathBuf]) -> R<Value> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        ".",
    ];
    let all: Vec<String> = match git(folder, &args, 8 << 20)? {
        Some(out) => names(&out).collect(),
        None => walk(folder),
    };
    let files = all
        .into_iter()
        .filter(|n| confine::guest_may_see(folder, n, own));
    Ok(json!(files.take(LIST_MAX).collect::<Vec<_>>()))
}

fn walk(root: &Path) -> Vec<String> {
    const SKIP: [&str; 6] = [
        "node_modules",
        "target",
        "dist",
        "build",
        "__pycache__",
        "venv",
    ];
    let (mut out, mut dirs) = (vec![], vec![PathBuf::new()]);
    while let Some(rel) = dirs.pop() {
        for entry in std::fs::read_dir(root.join(&rel))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(k) if k.is_dir() && !name.starts_with('.') && !SKIP.contains(&name.as_str()) => {
                    dirs.push(rel.join(&name))
                }
                Ok(k) if k.is_file() => {
                    out.push(rel.join(&name).to_string_lossy().replace('\\', "/"))
                }
                _ => (),
            }
            if out.len() > LIST_MAX {
                return out;
            }
        }
    }
    out.sort();
    out
}

/// The thread folder's uncommitted changes against its own `HEAD` (the empty tree before the first commit), each
/// `{name, add, del}` as the host's Changes tab lists them; a folder outside git has none.
pub fn changes(folder: &Path, own: &[PathBuf]) -> R<Value> {
    let diff = |base: &str| {
        let args = [
            "diff",
            "--relative",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--numstat",
            "-z",
            base,
            "--",
            ".",
        ];
        git(folder, &args, 4 << 20)
    };
    let others = [
        "ls-files",
        "-z",
        "--others",
        "--exclude-standard",
        "--",
        ".",
    ];
    let Some(others) = git(folder, &others, 4 << 20)? else {
        return Ok(json!([]));
    };
    let diff = match diff("HEAD")? {
        Some(d) => d,
        None => diff("4b825dc642cb6eb9a060e54bf8d69288fbee4904")?.unwrap_or_default(),
    };
    let mut rows = vec![];
    for row in names(&diff) {
        let mut f = row.splitn(3, '\t');
        let mut n = || f.next().and_then(|s| s.parse::<usize>().ok());
        let (add, del) = (n(), n());
        if let Some(name) = f.next().filter(|n| confine::guest_may_see(folder, n, own)) {
            rows.push(json!({"name": name, "add": add, "del": del}));
        }
    }
    for name in names(&others)
        .filter(|n| confine::guest_may_see(folder, n, own))
        .take(1000)
    {
        let add = confine::guest_file(folder, &name, 0, own, READ_MAX)
            .ok()
            .filter(|p| p.mime.starts_with("text/") && p.total as usize == p.bytes.len())
            .and_then(|p| String::from_utf8(p.bytes).ok())
            .map(|s| s.lines().count());
        rows.push(json!({"name": name, "add": add, "del": 0}));
    }
    rows.truncate(CHANGES_MAX);
    Ok(json!(rows))
}

/// One page of file `path` of the thread's folder from byte `offset`: as it is now, or as the folder's `HEAD` has it
/// (`before`). A file that is not there (deleted, or new since `HEAD`) is empty.
pub fn read(folder: &Path, path: &str, before: bool, offset: u64, own: &[PathBuf]) -> R<Value> {
    let empty = || json!({"path": path, "mime": "text/plain", "offset": 0, "total": 0, "data": ""});
    let message = |e: sequence_core::chatapi::ApiError| e.message;
    if !before {
        return match confine::guest_file(folder, path, offset, own, READ_MAX) {
            Err(e) if e.message == confine::NOT_THERE => Ok(empty()),
            page => Ok(thread_files::page(page.map_err(message)?)),
        };
    }
    confine::guest_path(path).map_err(message)?;
    if !confine::guest_may_see(folder, path, own) {
        return Err(sequence_core::envapi::SECRET.into());
    }
    let object = format!("HEAD:./{}", path.replace('\\', "/"));
    let Some(size) = git(folder, &["cat-file", "-s", &object], 64)? else {
        return Ok(empty());
    };
    let size: u64 = String::from_utf8_lossy(&size).trim().parse().map_err(e)?;
    if size > READ_MAX {
        return Err(confine::TOO_LARGE.into());
    }
    let bytes = git(
        folder,
        &["cat-file", "blob", &object],
        READ_MAX as usize + 1,
    )?
    .unwrap_or_default();
    if bytes.contains(&0) {
        return Err(confine::NOT_SHOWN.into());
    }
    let total = bytes.len() as u64;
    if offset > total {
        return Err("That is past the end of the file.".into());
    }
    let start = offset as usize;
    let end = (start + confine::PAGE).min(bytes.len());
    Ok(
        json!({"path": path, "mime": "text/plain", "offset": offset, "total": total,
        "data": STANDARD.encode(&bytes[start..end])}),
    )
}

/// The preview the host shares, as the host's preview link gives it (`inspect`): its address, title and a picture.
/// Nothing but the shared page opens: an address the guest names must be that page's.
pub fn preview_frame(inspect: &dyn Fn(&str) -> R<Value>, asked: Option<&str>) -> R<Value> {
    let state = inspect("state").map_err(|_| NO_PREVIEW)?;
    let url = state["url"].as_str().ok_or(NO_PREVIEW)?;
    if asked.is_some_and(|a| a != url) {
        return Err(OTHER_PAGE.into());
    }
    let shot = inspect("screenshot").map_err(|_| NO_PREVIEW)?;
    let mime = shot["mime"]
        .as_str()
        .filter(|m| matches!(*m, "image/jpeg" | "image/png"))
        .ok_or(NO_PREVIEW)?;
    let data = shot["data"].as_str().ok_or(NO_PREVIEW)?;
    if data.len() > SHOT_MAX {
        return Err(BIG_PREVIEW.into());
    }
    Ok(
        json!({"url": url, "title": redact_secrets(state["title"].as_str().unwrap_or("")),
        "viewport": state["viewport"], "image": {"mime": mime, "data": data}}),
    )
}

/// The views of `chat` that went with the people no longer in it.
pub(super) fn roster_changed(
    views: &mut HashMap<String, HashMap<KeyId, View>>,
    chat: &str,
    people: &[KeyId],
) {
    if let Some(v) = views.get_mut(chat) {
        v.retain(|key, _| people.contains(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                ok.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&ok.stderr)
            );
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "sample@example.invalid"]);
        run(&["config", "user.name", "Sample"]);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "fn a() {}\n").unwrap();
        std::fs::write(root.join("README.md"), "hello\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "first"]);
        std::fs::write(root.join("src/lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        std::fs::write(root.join("notes.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join(".env"), "TOKEN=planted-not-real\n").unwrap();
        std::fs::write(root.join("deploy.pem"), "-----BEGIN-----\n").unwrap();
        dir
    }

    fn whole(folder: &Path, path: &str, before: bool) -> R<String> {
        guest("session.files.read", &json!({"name": path}), |a| {
            let side = a["side"] == "before";
            read(
                folder,
                a["path"].as_str().unwrap(),
                side,
                a["offset"].as_u64().unwrap(),
                &[],
            )
        })
        .map(|v| {
            v[if before { "before" } else { "after" }]
                .as_str()
                .unwrap()
                .to_owned()
        })
    }

    #[test]
    fn a_guest_lists_reads_and_compares_the_threads_folder_without_secrets() {
        let dir = repo();
        let root = dir.path();
        let files = list(root, &[]).unwrap();
        let files: Vec<&str> = files
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap())
            .collect();
        for name in ["README.md", "src/lib.rs", "notes.txt"] {
            assert!(files.contains(&name), "{name} in {files:?}");
        }
        for secret in [".env", "deploy.pem"] {
            assert!(!files.contains(&secret), "{secret} listed");
        }
        let rows = changes(root, &[]).unwrap();
        let named: Vec<&str> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap())
            .collect();
        assert_eq!(named, ["src/lib.rs", "notes.txt"]);
        assert_eq!(rows[0]["add"], 1);
        assert_eq!(rows[1]["add"], 2);
        assert_eq!(
            whole(root, "src/lib.rs", false).unwrap(),
            "fn a() {}\nfn b() {}\n"
        );
        assert_eq!(whole(root, "src/lib.rs", true).unwrap(), "fn a() {}\n");
        assert_eq!(whole(root, "notes.txt", true).unwrap(), "");
        for refused in [".env", "deploy.pem", "../outside.txt", ".git/config"] {
            assert!(whole(root, refused, false).is_err(), "{refused}");
            assert!(whole(root, refused, true).is_err(), "{refused} before");
        }
        let absolute = root.join("README.md").to_string_lossy().into_owned();
        assert!(whole(root, &absolute, false).is_err());
    }

    #[test]
    fn a_host_that_does_not_answer_is_offline_and_nothing_is_read_here() {
        let asked = std::cell::Cell::new(0);
        let offline = guest("session.files.list", &json!({}), |_| {
            asked.set(asked.get() + 1);
            Err("Host did not respond.".into())
        });
        assert_eq!(offline.unwrap_err(), HOST_OFFLINE);
        assert_eq!(asked.get(), 1);
        let ended = guest("session.changes", &json!({}), |_| Err(CLOSED.into()));
        assert_eq!(ended.unwrap_err(), CLOSED);
    }

    #[test]
    fn only_the_preview_the_host_shares_opens() {
        let shared = |what: &str| -> R<Value> {
            Ok(match what {
                "state" => {
                    json!({"url": "http://localhost:5173/", "title": "Sample", "viewport": "desktop"})
                }
                _ => json!({"mime": "image/jpeg", "data": "AAAA"}),
            })
        };
        let frame = preview_frame(&shared, None).unwrap();
        assert_eq!(frame["url"], "http://localhost:5173/");
        assert_eq!(frame["image"]["data"], "AAAA");
        assert!(preview_frame(&shared, Some("http://localhost:5173/")).is_ok());
        for other in [
            "http://localhost:8080/",
            "http://127.0.0.1:5173/",
            "https://example.com/",
        ] {
            assert_eq!(
                preview_frame(&shared, Some(other)).unwrap_err(),
                OTHER_PAGE,
                "{other}"
            );
        }
        let unshared =
            |_: &str| -> R<Value> { Err("The preview is not shared with agents".into()) };
        assert_eq!(preview_frame(&unshared, None).unwrap_err(), NO_PREVIEW);
        let huge = |what: &str| -> R<Value> {
            Ok(match what {
                "state" => json!({"url": "http://localhost:5173/"}),
                _ => json!({"mime": "image/jpeg", "data": "A".repeat(SHOT_MAX + 1)}),
            })
        };
        assert_eq!(preview_frame(&huge, None).unwrap_err(), BIG_PREVIEW);
    }

    #[test]
    fn a_terminal_tail_keeps_recent_output_for_its_thread_only() {
        terminal_opened(7001, "t-a");
        terminal_output("t-a", "build ok\n");
        assert_eq!(terminal_of(7001).as_deref(), Some("t-a"));
        assert_eq!(terminal_of(7002), None);
        let first = terminal_since("t-a", None).unwrap();
        assert_eq!(first["data"], "build ok\n");
        terminal_output("t-a", "tests ok\n");
        let next = terminal_since("t-a", first["cursor"].as_u64()).unwrap();
        assert_eq!(
            (next["data"].as_str(), next["reset"].as_bool()),
            (Some("tests ok\n"), Some(false))
        );
        terminal_output("t-a", &"é".repeat(TAIL_MAX));
        let behind = terminal_since("t-a", first["cursor"].as_u64()).unwrap();
        assert_eq!(behind["reset"], true);
        assert!(behind["data"].as_str().unwrap().len() <= TAIL_MAX);
        terminal_closed("t-a");
        assert_eq!(terminal_since("t-a", None).unwrap()["open"], false);
    }
}
