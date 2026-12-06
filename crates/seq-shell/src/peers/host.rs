//! New links made on the host from any of the person's computers. A computer that is not the host (`device_host`) asks
//! the host over the circle-only `env` channel (`peers/env.rs`) to make a device or friend code there, lists the asks
//! waiting there, and answers one, so the person never walks to the host. The host answers these from its peer node
//! ([`answer`]); a host out of reach (off, or on a build without them) leaves the refusal naming it
//! ([`super::devices::host_line`]). Contract: docs/CORE-API.md "New links on the host".
use super::commands::{now_ms, Peers, PeersApp};
use super::devices::{pair_code, shown, DeviceJoin, PairCode};
use super::machine::Machine;
use crate::R;
use seq_peer::codes::Target;
use seq_peer::env::Refusal;
use seq_peer::id::KeyId;
use seq_peer::social::DeviceKind;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// The commands the host answers; docs/CORE-API.md lists the same set (a test reads it).
pub const COMMANDS: &[&str] = &[
    "host_device_code",
    "host_friend_code",
    "host_waiting",
    "host_answer",
];

/// What starts the id of an ask that waits on the host, as this computer lists it: its yes or no is said there.
pub const ON_HOST: &str = "host:";

/// What an answer to an ask no longer waiting on the host is told.
pub const GONE: &str = "That ask is no longer waiting on your host computer.";

/// How long one question to the host waits for its answer.
const WAIT: Duration = Duration::from_secs(8);
/// The asks read from the host are read again when a list is read here this long after.
const STALE_MS: i64 = 3_000;
/// After a code is made on the host, its asks are read this often for this long: the person waits for one.
const EVERY: Duration = Duration::from_secs(1);
const WATCH_MS: i64 = 10 * 60_000;
/// Refusals that say the host cannot make it now: no answer, or a build that does not know the command.
const AWAY: &[&str] = &["offline", "unknown_command"];

/// The asks waiting on the host, as this computer last read them (each id under [`ON_HOST`]), and its reading of them.
#[derive(Default)]
pub struct Relay {
    joins: Mutex<(Option<KeyId>, Vec<Value>)>,
    read_at: AtomicI64,
    watch_until: AtomicI64,
    reading: AtomicBool,
}

/// The host answering one of [`COMMANDS`] for another of the person's computers (the channel lets only the circle in);
/// `None` for any other command. A computer that is not the host by its own settings refuses with its host line.
pub(crate) fn answer(p: &Peers, method: &str, args: &Value) -> Option<Result<Value, Refusal>> {
    let now = now_ms();
    let done = match method {
        "host_device_code" => p.with(|m| {
            m.host_refusal()?;
            let into = json!({ "into": "device", "name": args["name"].as_str() });
            m.create_invite("invitation", Some(into), false, None, now)
        }),
        "host_friend_code" => p.with(|m| {
            m.host_refusal()?;
            let uses = args["uses"].as_u64().map_or(1, |u| u.clamp(1, 255) as u8);
            let auto = args["auto_accept"].as_bool().unwrap_or(false);
            m.create_invite_for(
                "friend",
                None,
                auto,
                args["expires_in_ms"].as_i64(),
                uses,
                now,
            )
        }),
        "host_waiting" => p.with_quiet(|m| Ok(json!({ "joins": joins_here(m) }))),
        "host_answer" => p.with(|m| {
            let request = args["request"].as_str().unwrap_or_default();
            if !joins_here(m).iter().any(|j| j["request"] == request) {
                return Err(GONE.into());
            }
            let yes = args["yes"].as_bool() == Some(true);
            (m.approve_join_by_person(request, yes, None, now)).map(|()| json!({ "ok": true }))
        }),
        _ => return None,
    };
    Some(done.map_err(|e| Refusal::new("refused", e)))
}

/// The asks on this computer's own codes another of the person's computers may answer: a friend's, and a computer's
/// on a device code, each with its code's id.
fn joins_here(m: &Machine) -> Vec<Value> {
    (m.book.pending().iter())
        .filter(|r| matches!(r.target, None | Some(Target::Device { .. })))
        .map(|r| {
            let mut v = m.code_join_view(r);
            v["code"] = json!(r.code);
            v
        })
        .collect()
}

/// The host when this computer is not it: its key, the line naming it, and whether its link is up. `None`: new links
/// are made here.
fn host_of(p: &Peers) -> Option<(KeyId, String, bool)> {
    p.with_quiet(|m| {
        let (Err(line), Some(k)) = (m.host_refusal(), m.device_host()) else {
            return Ok(None);
        };
        let up = m.net.peers().iter().any(|x| x.key == k);
        Ok(Some((k, line, up)))
    })
    .ok()
    .flatten()
}

/// Ask the host; a host out of reach is the line naming it, any other refusal its own words.
fn ask(p: &Peers, (host, line, up): (KeyId, String, bool), method: &str, args: Value) -> R<Value> {
    let env = p.env().filter(|_| up).ok_or_else(|| line.clone())?;
    (env.call(host, method, args, WAIT)).map_err(|r| match AWAY.contains(&r.code.as_str()) {
        true => line,
        false => r.message,
    })
}

/// Make a code on the host with `method`, when this computer is not the host (`None`: make it here); its asks are then
/// read while the person waits for one.
pub(crate) fn make(p: &Peers, method: &str, args: Value) -> Option<R<Value>> {
    let made = ask(p, host_of(p)?, method, args);
    if made.is_ok() {
        read(p, true);
    }
    Some(made)
}

/// A device code made on the host, with its id there (`None`: make it here).
pub(crate) fn device_code(p: &Peers, name: Option<&str>) -> Option<R<(String, PairCode)>> {
    let made = make(p, "host_device_code", json!({ "name": name }))?;
    Some(made.and_then(|v| pair_code(&v, now_ms())))
}

/// The pairing number of the ask on the host's code `code` (its id there), read from the host now: `None` before
/// that ask, and for any other code.
pub(crate) fn pair_number(p: &Peers, code: &str) -> Option<String> {
    let v = ask(p, host_of(p)?, "host_waiting", json!({})).ok()?;
    let j = (v["joins"].as_array()?.iter()).find(|j| j["code"] == code)?;
    j["pair_number"].as_str().map(String::from)
}

/// Yes or no to an ask listed from the host ([`ON_HOST`]), said on the host; `None` for an ask here.
pub(crate) fn answer_on_host(p: &Peers, request: &str, yes: bool) -> Option<R<()>> {
    let id = request.strip_prefix(ON_HOST)?;
    let Some(host) = host_of(p) else {
        return Some(Err(GONE.into()));
    };
    let done = ask(p, host, "host_answer", json!({ "request": id, "yes": yes }));
    if done.is_ok() {
        lock(&p.relay.joins).1.retain(|j| j["request"] != request);
    }
    read(p, false);
    Some(done.map(|_| ()))
}

/// The computers waiting on the host for a yes on its device codes, as this computer lists them.
pub(crate) fn device_joins(p: &Peers) -> Vec<DeviceJoin> {
    (waiting(p).iter())
        .filter(|j| j["target"]["into"] == "device")
        .map(|j| DeviceJoin {
            request: j["request"].as_str().unwrap_or_default().into(),
            name: shown(j["name"].as_str().unwrap_or_default()),
            pair_number: j["pair_number"].as_str().unwrap_or_default().into(),
            kind: match j["target"]["kind"] == "remote" {
                true => DeviceKind::Remote,
                false => DeviceKind::Computer,
            },
            at: j["at"].as_i64(),
        })
        .collect()
}

/// The friends' asks waiting on the host, as `pending_joins` lists them.
pub(crate) fn friend_joins(p: &Peers) -> Vec<Value> {
    (waiting(p).into_iter())
        .filter(|j| j["target"].is_null())
        .collect()
}

/// The asks waiting on the host as last read (none when this computer makes its own), read again off this thread
/// once they are [`STALE_MS`] old: a list is read on the window's thread.
fn waiting(p: &Peers) -> Vec<Value> {
    let Some((host, ..)) = host_of(p) else {
        return vec![];
    };
    if now_ms() - p.relay.read_at.load(SeqCst) >= STALE_MS {
        read(p, false);
    }
    let g = lock(&p.relay.joins);
    match g.0 == Some(host) {
        true => g.1.clone(),
        false => vec![],
    }
}

/// Read the host's asks on a thread of its own: once, or (`watch`) every [`EVERY`] for [`WATCH_MS`]. One thread reads
/// at a time; it ends with the computer's node.
fn read(p: &Peers, watch: bool) {
    let r = &p.relay;
    r.read_at.store(now_ms(), SeqCst);
    if watch {
        r.watch_until.store(now_ms() + WATCH_MS, SeqCst);
    }
    if r.reading.swap(true, SeqCst) {
        return;
    }
    let w = Arc::downgrade(p);
    let spawned = std::thread::Builder::new()
        .name("host-asks".into())
        .spawn(move || reread(w));
    if spawned.is_err() {
        r.reading.store(false, SeqCst);
    }
}

fn reread(w: Weak<PeersApp>) {
    loop {
        let Some(p) = w.upgrade() else {
            return;
        };
        fetch(&p);
        let r = &p.relay;
        if now_ms() < r.watch_until.load(SeqCst) {
            drop(p);
            std::thread::sleep(EVERY);
            continue;
        }
        r.reading.store(false, SeqCst);
        // A watch asked while this thread was ending found it reading: it goes on.
        if now_ms() >= r.watch_until.load(SeqCst) || r.reading.swap(true, SeqCst) {
            return;
        }
    }
}

/// Read the host's asks now; a change is told as the Devices list's (`devices://changed`). A host out of reach has
/// none that can be answered from here.
fn fetch(p: &Peers) {
    p.relay.read_at.store(now_ms(), SeqCst);
    let host = host_of(p);
    let joins = (host.clone())
        .and_then(|h| ask(p, h, "host_waiting", json!({})).ok())
        .and_then(|v| {
            v["joins"]
                .as_array()
                .map(|a| a.iter().filter_map(relayed).collect())
        })
        .unwrap_or_default();
    let now = (host.map(|h| h.0), joins);
    let moved = std::mem::replace(&mut *lock(&p.relay.joins), now.clone()) != now;
    if moved {
        let _ = p.with(|m| {
            m.emit("devices://changed", json!({}));
            Ok(())
        });
    }
}

/// An ask as the host listed it, its id under [`ON_HOST`].
fn relayed(j: &Value) -> Option<Value> {
    let request = j["request"].as_str()?;
    let mut j = j.clone();
    j["request"] = json!(format!("{ON_HOST}{request}"));
    Some(j)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests;
