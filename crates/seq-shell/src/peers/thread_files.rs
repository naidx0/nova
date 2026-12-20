//! A thread open here that runs on another of the person's computers shows its pictures, pages, files and artifacts
//! from that computer, never from this one's disk. Each read is a Connect call (`connect.thread_file`,
//! `connect.artifacts`, `connect.artifact`), so both ends need the device circle and a current admission. The computer
//! that runs the thread reads only inside the thread's own folder (`sequence_core::envapi::thread`); this end checks
//! every page and the whole file again before the window gets it.
use super::commands::Peers;
use crate::{e, Api, R};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use seq_peer::id::KeyId;
use sequence_core::envapi::thread::{self as host, FILE_MAX, PAGE};
use sequence_core::{sync::Mutex, Store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the window shows when the computer that runs a thread cannot be reached now.
pub const HOST_OFFLINE: &str = "Host computer offline";

/// The computer that runs a thread this one holds a copy of, and the thread's portable id there.
#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub key: KeyId,
    pub uid: String,
}

pub const NOT_LOCAL: &str = "That thread runs on another computer: its folder is there, not here.";
pub const SHARED_GUEST: &str =
    "This thread runs on the host's computer: its files open from there, not here.";

/// The folder the host may read for this thread, shared by the bridge and the show tool.
pub fn local_folder(s: &Store, id: i64) -> R<Option<String>> {
    sequence_core::sessions::working_folder(s, &local_thread(s, id)?).map_err(e)
}

fn local_thread(s: &Store, id: i64) -> R<sequence_core::store::Thread> {
    if s.thread_owner(id)?.is_some() {
        return Err(NOT_LOCAL.into());
    }
    let thread = s.thread(id).map_err(e)?.ok_or("Unknown thread")?;
    if thread.agent == "shared"
        && s.shared_session_for(id)
            .map_err(e)?
            .is_some_and(|c| c.starts_with("r:s"))
    {
        return Err(SHARED_GUEST.into());
    }
    Ok(thread)
}

/// A pin or delegation can leave a local checkout on the thread. It is not a command target.
pub fn command_folder(api: &Api, id: i64) -> R<(PathBuf, String)> {
    let local = crate::v2_bridge::defaults::local_key(api.live.get().map(Arc::as_ref));
    let s = api.store.lock().map_err(e)?;
    let thread = local_thread(&s, id)?;
    if s.kv(&super::devices::run_on_key(id))
        .map_err(e)?
        .is_some_and(|key| !key.trim().is_empty())
        || s.room_by_thread_id(id)
            .map_err(e)?
            .and_then(|r| r.host_device_id)
            .is_some_and(|host| !host.is_empty() && Some(&host) != local.as_ref())
        || sequence_core::sessions::check_local_resume(&s, &thread).is_err()
    {
        return Err(NOT_LOCAL.into());
    }
    let folder = sequence_core::sessions::working_folder(&s, &thread)
        .map_err(e)?
        .ok_or("Select a project first")?;
    let project = crate::live::thread_project(&s, id).unwrap_or_default();
    Ok((PathBuf::from(folder), project))
}

/// The host of thread `id` when it is a copy of another computer's thread; `None` for a thread this computer runs. A
/// copy whose computer or portable id is not known yet is offline: nothing is read from this disk in its place.
pub fn host_of(api: &Api, id: i64) -> R<Option<Host>> {
    let s = api.store.lock().map_err(e)?;
    s.thread_owner(id)?
        .map(|owner| confirmed_host(&s, id, owner))
        .transpose()
}

pub(super) fn confirmed_host(
    s: &Store,
    id: i64,
    owner: sequence_core::memlayers::ThreadOwner,
) -> R<Host> {
    // A reply can identify its writer before the thread's owner arrives.
    if !owner.confirmed {
        return Err(HOST_OFFLINE.into());
    }
    let key = (owner.key.as_deref())
        .and_then(KeyId::from_hex)
        .ok_or(HOST_OFFLINE)?;
    let uid = s.thread_uid(id)?.ok_or(HOST_OFFLINE)?;
    Ok(Host { key, uid })
}

/// This computer's peer node: not started yet reads as the host being offline.
fn peers_of(api: &Api) -> R<Peers> {
    api.peers().map_err(|_| HOST_OFFLINE.into())
}

/// Whether the host is linked to this computer now and admitted by it (a read may still find it gone, or find this
/// computer not admitted there).
pub fn online(api: &Api, h: &Host) -> bool {
    api.peers().is_ok_and(|p| {
        p.connect.check(&p, h.key).is_ok() && super::env::links(&p).contains_key(&h.key)
    })
}

/// Ask the host over Connect. A host with no link now, or no answer in time, is [`HOST_OFFLINE`].
fn ask(peers: &Peers, key: KeyId, method: &str, args: Value) -> R<Value> {
    ask_within(peers, key, method, args, seq_peer::env::TIMEOUT)
}

/// [`ask`], waiting at most `wait` for the answer.
fn ask_within(peers: &Peers, key: KeyId, method: &str, args: Value, wait: Duration) -> R<Value> {
    peers.connect.check(peers, key)?;
    let env = peers.env().ok_or(HOST_OFFLINE)?;
    if !super::env::links(peers).contains_key(&key) {
        return Err(HOST_OFFLINE.into());
    }
    env.call(key, method, args, wait)
        .map_err(|r| match r.code.as_str() {
            "offline" => HOST_OFFLINE.into(),
            _ => r.message,
        })
}

/// Display only. Recheck ownership and admission after the round trip, never keeping a stale reply.
pub fn owner_folder(api: &Api, id: i64, expected_key: &str) -> Option<String> {
    let h = host_of(api, id).ok()??;
    if h.key.to_hex() != expected_key {
        return None;
    }
    let value = ask_within(
        &peers_of(api).ok()?,
        h.key,
        "connect.thread_folder",
        json!({"thread": h.uid}),
        Duration::from_secs(5),
    )
    .ok()?;
    let Value::String(path) = value else {
        return None;
    };
    (!path.is_empty() && host_of(api, id).ok()?? == h && online(api, &h)).then_some(path)
}

/// Only return a reading for the owner and folder still on screen. Never resolve that path here.
pub fn owner_dev_actions(api: &Api, id: i64, expected_key: &str, folder: &str) -> Option<u64> {
    let h = host_of(api, id).ok()??;
    if h.key.to_hex() != expected_key || folder.is_empty() {
        return None;
    }
    let value = ask_within(
        &peers_of(api).ok()?,
        h.key,
        "connect.thread_dev_actions",
        json!({"thread": h.uid}),
        Duration::from_secs(5),
    )
    .ok()?;
    if value["folder"] != folder || host_of(api, id).ok()?? != h || !online(api, &h) {
        return None;
    }
    value["running"].as_u64()
}

/// One provider of an owner's model catalog: what a picker shows, never how the owner starts its CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnerProvider {
    pub id: String,
    pub name: String,
    pub source: String,
    pub models: Vec<sequence_core::providers::Model>,
}

/// The models a thread's owner offers and the seat it runs that thread on (`connect.thread_models`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnerModels {
    pub providers: Vec<OwnerProvider>,
    pub effort_labels: std::collections::BTreeMap<String, String>,
    pub current: Option<sequence_core::context_handoff::Side>,
}

/// A new thread or one pinned to a computer has no owned copy there to query by UID.
pub fn machine_models(api: &Api, id: Option<i64>, expected_key: &str) -> Option<OwnerModels> {
    let peers = peers_of(api).ok()?;
    let key = KeyId::from_hex(expected_key)?;
    let value = ask_within(
        &peers,
        key,
        "connect.models",
        json!({}),
        Duration::from_secs(5),
    )
    .ok()?;
    let mut models: OwnerModels = serde_json::from_value(value).ok()?;
    peers.connect.check(&peers, key).ok()?;
    if !super::env::links(&peers).contains_key(&key) {
        return None;
    }
    models.current = if let Some(id) = id {
        let s = api.store.lock().ok()?;
        if super::devices::run_on(&s, id).as_deref() != Some(expected_key)
            || s.thread_owner(id).ok()?.is_some()
        {
            return None;
        }
        let uid = s.thread_uid(id).ok()??;
        s.kv(&format!("machine_model.{expected_key}.{uid}"))
            .ok()?
            .and_then(|v| crate::json_from_str(&v).ok())
    } else {
        None
    };
    Some(models)
}

/// The owner's catalog for the copy `id` while `expected_key` still owns it; any refusal, mismatch or offline is `None`.
pub fn owner_models(api: &Api, id: i64, expected_key: &str) -> Option<OwnerModels> {
    let h = host_of(api, id).ok()??;
    if h.key.to_hex() != expected_key {
        return None;
    }
    let value = ask_within(
        &peers_of(api).ok()?,
        h.key,
        "connect.thread_models",
        json!({"thread": h.uid}),
        Duration::from_secs(5),
    )
    .ok()?;
    let models = serde_json::from_value(value).ok()?;
    (host_of(api, id).ok()?? == h && online(api, &h)).then_some(models)
}

/// One page as the host sends it ([`page`]).
#[derive(Deserialize)]
pub(super) struct Wire {
    path: String,
    pub(super) mime: String,
    offset: u64,
    total: u64,
    data: String,
}

/// Bytes every page but the last carries at least: a file of [`FILE_MAX`] takes at most 128 asks.
const MIN_PAGE: usize = PAGE / 4;

/// A whole file or artifact, read page by page from the host (`ask`, given the offset): each page must start where the
/// last ended, keep its type and length and, but for the last, carry [`MIN_PAGE`], and the whole stays within `max`.
pub(super) fn whole(mut ask: impl FnMut(u64) -> R<Value>, max: u64) -> R<(Wire, Vec<u8>)> {
    let mut bytes = Vec::new();
    let mut first: Option<Wire> = None;
    loop {
        let page: Wire = serde_json::from_value(ask(bytes.len() as u64)?).map_err(e)?;
        let part = STANDARD.decode(&page.data).map_err(e)?;
        let same = first
            .as_ref()
            .is_none_or(|f| f.mime == page.mime && f.total == page.total && f.path == page.path);
        if !same
            || page.offset != bytes.len() as u64
            || page.total > max
            || part.len() > PAGE
            || bytes.len() as u64 + part.len() as u64 > page.total
            || (part.len() < MIN_PAGE && bytes.len() as u64 + (part.len() as u64) < page.total)
        {
            return Err("The file changed while it was read. Try again.".into());
        }
        bytes.extend(part);
        let done = bytes.len() as u64 == page.total;
        first.get_or_insert(page);
        if done {
            return Ok((first.ok_or("No page")?, bytes));
        }
    }
}

/// A file of the thread on its host, whole: its MIME type and bytes. Only what the host's checks pass comes
/// ([`host::thread_file`]), at most [`FILE_MAX`] bytes, and this end checks its type against its bytes again.
pub fn thread_file(api: &Api, h: &Host, path: &str) -> R<(String, Vec<u8>)> {
    let peers = peers_of(api)?;
    let (page, bytes) = whole(
        |offset| {
            let args = json!({"thread": h.uid, "path": path, "offset": offset});
            ask(&peers, h.key, "connect.thread_file", args)
        },
        FILE_MAX,
    )?;
    let head = &bytes[..bytes.len().min(8192)];
    let mime = host::shown_as(Path::new(&page.path), head).map_err(|e| e.message)?;
    if mime != page.mime {
        return Err(host::NOT_SHOWN.into());
    }
    Ok((page.mime, bytes))
}

/// Where the app saves the pictures the person pastes into a prompt: `SEQUENCE_ATTACHMENTS`, which the desktop host sets
/// to its own attachments folder. Unset, no pasted picture is read.
pub fn attachments_dir() -> Option<PathBuf> {
    std::env::var_os("SEQUENCE_ATTACHMENTS")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
}

/// A pasted picture as this end takes it: only when its bytes are the picture its name says, and the type the host
/// gave is that one.
fn picture(path: &str, mime: &str, bytes: Vec<u8>) -> R<(String, Vec<u8>)> {
    let head = &bytes[..bytes.len().min(8192)];
    match host::shown_as(Path::new(path), head) {
        Ok(m) if m == mime && m.starts_with("image/") => Ok((mime.to_string(), bytes)),
        _ => Err(host::NOT_A_PICTURE.into()),
    }
}

/// A picture the person pasted into the thread (`path`, as its prompt names it), from the host's attachments folder,
/// whole. Only what the host's checks pass comes ([`host::pasted`]), at most [`FILE_MAX`] bytes, and this end checks
/// it is a picture by its bytes again.
pub fn pasted_picture(api: &Api, h: &Host, path: &str) -> R<(String, Vec<u8>)> {
    let peers = peers_of(api)?;
    let (page, bytes) = whole(
        |offset| {
            let args = json!({"thread": h.uid, "path": path, "offset": offset});
            ask(&peers, h.key, "connect.pasted", args)
        },
        FILE_MAX,
    )?;
    picture(&page.path, &page.mime, bytes)
}

/// A picture pasted into thread `id`, one this computer runs, by the same rules a host answers another computer with.
pub fn local_pasted(api: &Api, id: i64, dir: Option<&Path>, path: &str) -> R<(String, Vec<u8>)> {
    let mut bytes = Vec::new();
    loop {
        let p = {
            let s = api.store.lock().map_err(e)?;
            host::pasted(&s, id, dir, path, bytes.len() as u64).map_err(|e| e.message)?
        };
        let done = p.bytes.is_empty() || bytes.len() as u64 + p.bytes.len() as u64 >= p.total;
        bytes.extend(p.bytes);
        if done {
            return picture(&p.path, p.mime, bytes);
        }
    }
}

/// The thread's artifacts on its host, oldest first, each with `turn_id`: the id here of the prompt whose turn made
/// it, when this computer holds that message.
pub fn thread_artifacts(api: &Api, h: &Host) -> R<Vec<Value>> {
    artifacts_within(api, h, seq_peer::env::TIMEOUT)
}

/// How long a thread's view keeps its host's artifact list, and waits for a new one at most.
const ARTIFACTS_KEPT: Duration = Duration::from_secs(5);

/// [`thread_artifacts`] as a thread's view shows them: asked again at most every [`ARTIFACTS_KEPT`] (the view asks on
/// every change, the list changes once a turn), and the last list while the host cannot answer (none at first).
pub fn thread_artifacts_kept(api: &Api, h: &Host) -> Vec<Value> {
    type Kept = Vec<(String, Instant, Vec<Value>)>;
    static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
    let lock = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let last = (lock().iter())
        .find(|(uid, ..)| *uid == h.uid)
        .map(|(_, at, rows)| (*at, rows.clone()));
    if let Some((at, rows)) = &last {
        if at.elapsed() < ARTIFACTS_KEPT {
            return rows.clone();
        }
    }
    let rows = artifacts_within(api, h, ARTIFACTS_KEPT)
        .unwrap_or_else(|_| last.map(|(_, rows)| rows).unwrap_or_default());
    let mut kept = lock();
    kept.retain(|(uid, ..)| *uid != h.uid);
    if kept.len() >= 8 {
        kept.remove(0);
    }
    kept.push((h.uid.clone(), Instant::now(), rows.clone()));
    rows
}

fn artifacts_within(api: &Api, h: &Host, wait: Duration) -> R<Vec<Value>> {
    let v = ask_within(
        &peers_of(api)?,
        h.key,
        "connect.artifacts",
        json!({"thread": h.uid}),
        wait,
    )?;
    let Value::Array(mut rows) = v else {
        return Err("Invalid artifact list".into());
    };
    let s = api.store.lock().map_err(e)?;
    for row in &mut rows {
        let turn = match row["turn"].as_str() {
            Some(uid) => s.message_with_uid(uid).map_err(e)?,
            None => None,
        };
        row["turn_id"] = json!(turn);
    }
    Ok(rows)
}

/// The content of artifact `id` of the thread on its host.
pub fn thread_artifact(api: &Api, h: &Host, id: i64) -> R<String> {
    let peers = peers_of(api)?;
    let max = sequence_core::artifacts::MAX_BYTES as u64;
    let (_, bytes) = whole(
        |offset| {
            let args = json!({"thread": h.uid, "id": id, "offset": offset});
            ask(&peers, h.key, "connect.artifact", args)
        },
        max,
    )?;
    String::from_utf8(bytes).map_err(e)
}

/// A page as it goes to the computer that asked: its bytes as base64.
pub(super) fn page(p: host::Page) -> Value {
    json!({"path": p.path, "mime": p.mime, "offset": p.offset, "total": p.total, "data": STANDARD.encode(p.bytes)})
}

/// This computer answering a thread read from an admitted computer of the circle (Connect checked both before this),
/// or `None` for another method.
pub(crate) fn answer(
    store: &Mutex<Store>,
    attachments: Option<&Path>,
    method: &str,
    args: &Value,
) -> Option<R<Value>> {
    if !matches!(
        method,
        "connect.thread_folder"
            | "connect.thread_file"
            | "connect.artifacts"
            | "connect.artifact"
            | "connect.pasted"
    ) {
        return None;
    }
    let api = |e: sequence_core::chatapi::ApiError| e.message;
    let run = || -> R<Value> {
        let uid = args["thread"].as_str().ok_or("Missing thread")?;
        let offset = || args["offset"].as_u64().ok_or("Missing offset");
        match method {
            "connect.thread_folder" => {
                let folder = host::thread_folder(&*store.lock().map_err(e)?, uid).map_err(api)?;
                Ok(json!(host::display_folder(&folder)))
            }
            "connect.thread_file" => {
                let folder = host::thread_folder(&*store.lock().map_err(e)?, uid).map_err(api)?;
                // Sequence's own folders stay out even when the thread's folder holds one.
                let (_, own) = sequence_core::runfolder::own_folders()?;
                let path = args["path"].as_str().ok_or("Missing path")?;
                Ok(page(
                    host::thread_file(&folder, path, offset()?, &own).map_err(api)?,
                ))
            }
            "connect.pasted" => {
                let path = args["path"].as_str().ok_or("Missing path")?;
                let s = store.lock().map_err(e)?;
                Ok(page(
                    host::pasted_page(&s, uid, attachments, path, offset()?).map_err(api)?,
                ))
            }
            "connect.artifacts" => Ok(json!(host::thread_artifacts(
                &*store.lock().map_err(e)?,
                uid
            )
            .map_err(api)?)),
            _ => {
                let id = args["id"].as_i64().ok_or("Missing artifact")?;
                let s = store.lock().map_err(e)?;
                Ok(page(
                    host::artifact_page(&s, uid, id, offset()?).map_err(api)?,
                ))
            }
        }
    };
    Some(run())
}

/// A file of a thread this computer runs, whole, by the same rules a host answers another computer with.
pub fn local_file(folder: &Path, path: &str) -> R<(String, Vec<u8>)> {
    let (_, own) = sequence_core::runfolder::own_folders()?;
    let mut bytes = Vec::new();
    loop {
        let p = host::thread_file(folder, path, bytes.len() as u64, &own).map_err(|e| e.message)?;
        let done = p.bytes.is_empty() || bytes.len() as u64 + p.bytes.len() as u64 >= p.total;
        bytes.extend(p.bytes);
        if done {
            return Ok((p.mime.to_string(), bytes));
        }
    }
}

/// A file as the window takes it: its MIME type and its bytes as base64.
pub fn encoded(mime: &str, bytes: &[u8]) -> Value {
    json!({"mime": mime, "data": STANDARD.encode(bytes)})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that sends `total` bytes `size` at a time, counting the pages asked of it.
    fn host(total: usize, size: usize, asked: &mut usize) -> impl FnMut(u64) -> R<Value> + '_ {
        move |offset| {
            *asked += 1;
            let at = offset as usize;
            let part = vec![b'a'; size.min(total - at)];
            Ok(
                json!({"path": "a.txt", "mime": "text/plain", "offset": offset, "total": total,
                      "data": STANDARD.encode(part)}),
            )
        }
    }

    /// A file comes whole in full pages; a host that sends it in slivers is refused at its first short page instead
    /// of being asked thousands of times.
    /// This end draws a pasted picture only when its own bytes are the picture its name says, whatever the host
    /// claims.
    #[test]
    fn a_pasted_picture_is_checked_again_by_its_bytes_here() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let name = "/a/attachments/1734300000000-0123456789abcdef01234567.png";
        assert_eq!(
            picture(name, "image/png", PNG.to_vec()).unwrap().0,
            "image/png"
        );
        let script = b"<script>alert(1)</script>".to_vec();
        assert_eq!(
            picture(name, "image/png", script).unwrap_err(),
            host::NOT_A_PICTURE
        );
        assert_eq!(
            picture("/a/b.html", "text/html", b"<h1>x</h1>".to_vec()).unwrap_err(),
            host::NOT_A_PICTURE
        );
        assert_eq!(
            picture(name, "image/gif", PNG.to_vec()).unwrap_err(),
            host::NOT_A_PICTURE
        );
    }

    #[test]
    fn a_file_comes_in_full_pages_and_a_host_cannot_make_this_end_ask_without_end() {
        let mut asked = 0;
        let (_, bytes) = whole(host(PAGE + 10, PAGE, &mut asked), FILE_MAX).unwrap();
        assert_eq!((bytes.len(), asked), (PAGE + 10, 2));

        let mut asked = 0;
        let no = whole(host(FILE_MAX as usize, 1, &mut asked), FILE_MAX)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(no, "The file changed while it was read. Try again.");
        assert_eq!(asked, 1, "refused at the first short page");
    }
}
