//! One site, two computers with different folders, identities, messages and drafts.
use super::{Trial, give, online, reply, step, visit};
use nova_road::Device;
use std::path::Path;

fn turns(log: &Path, wanted: &[&str]) -> Trial<()> {
    let text = std::fs::read_to_string(log).map_err(|_| "missing agent log")?;
    if visit::calls(&text).ne(wanted.iter().copied()) {
        return Err("an agent got the wrong words or got them twice");
    }
    Ok(())
}

pub(super) async fn walk(first: &Device, log: &Path, site: &str, relay: &str) -> Trial<()> {
    turns(log, &["say say At the pier"])?;
    let other = online(relay).await?;
    let dir = tempfile::tempdir().map_err(|_| "second folder")?;
    let second = dir.path().join("pretend.log");
    let engine = visit::engine(&other, dir.path(), "Beacon");
    let result = async {
        let control = visit::ready(dir.path()).await?;
        give(control.invite().await.map_err(|_| "second invitation")?, site, relay)?;
        match step().await? {
            command @ (b'u' | b'l') => {
                if command == b'l' {
                    let devices = control.devices().await.map_err(|_| "no prepared device")?;
                    let [phone] = devices.as_slice() else { return Err("expected one prepared phone") };
                    control.remove(phone.id).await.map_err(|_| "remove prepared phone")?;
                    eprintln!("Two computers. The second removed the phone before it could finish saving.");
                }
                if !control.devices().await.map_err(|_| "no second device")?.is_empty() || second.exists() {
                    return Err("unfinished pairing gave access");
                }
                reply(b'x')?;
                if step().await? != b'd' || !control.devices().await.map_err(|_| "second check")?.is_empty() || second.exists() {
                    return Err("unexpected delivery after abort");
                }
                turns(log, &["say say At the pier", "say say Still at the pier"])?;
                if first.devices().map_err(|_| "first list")?.len() != 1 {
                    return Err("lost the first device");
                }
                eprintln!("Two computers. No device or turn on the second. Both turns on the first.");
                return reply(b'y');
            }
            b'r' => {}
            _ => return Err("expected removal"),
        }
        turns(log, &["say say At the pier"])?;
        turns(&second, &["say say On the hill"])?;
        let a = first.devices().map_err(|_| "first list")?;
        let b = other.devices().map_err(|_| "second list")?;
        let ([a], [b]) = (a.as_slice(), b.as_slice()) else { return Err("one phone per computer") };
        if !a.incoming || !b.incoming || a.id == b.id {
            return Err("each computer needs its own phone identity");
        }
        control.remove(b.id).await.map_err(|_| "end second visit")?;
        reply(b'x')?;
        if step().await? != b'd' || !control.devices().await.map_err(|_| "after removal")?.is_empty() {
            return Err("second device still here");
        }
        turns(log, &["say say At the pier", "say say Still at the pier"])?;
        turns(&second, &["say say On the hill"])?;
        if !first.path(a.id).map_err(|_| "first path")?.is_some_and(|p| p.relay && p.received > 0 && p.sent > 0) {
            return Err("no remaining relay path");
        }
        eprintln!("Two computers, two distinct phone identities. Two turns on the first, one on the second. Only the second removed.");
        reply(b'y')
    }.await;
    engine.abort();
    other.close().await;
    result
}
