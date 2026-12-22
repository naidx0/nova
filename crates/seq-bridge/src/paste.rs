//! A picture pasted in a window onto this computer from another one. The desktop saves its own pastes itself
//! (desktop/main.cjs `saveImage`); one from another computer arrives here in parts, so it never holds up what else the
//! link carries, and lands in the same folder under the same kind of name.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use seq_shell::{e, R};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

pub const MOST: u64 = 25 * 1024 * 1024;
const TOO_BIG: &str = "Images must be at most 25 MB.";
const KEEP: usize = 500;
const KEEP_MS: i64 = 30 * 86_400_000;

/// `<13-digit time>-<24 hex>.<ext>`, the only names this makes, reads or removes.
fn ours(name: &str) -> Option<(i64, &str)> {
    let (stem, ext) = name.split_once('.')?;
    let (at, id) = stem.split_once('-')?;
    let ok = at.len() == 13
        && at.bytes().all(|b| b.is_ascii_digit())
        && id.len() == 24
        && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && matches!(ext, "part" | "png" | "jpg" | "gif" | "webp");
    ok.then(|| Some((at.parse().ok()?, ext)))?
}

fn kind(head: &[u8]) -> Option<&'static str> {
    match head {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// `picture_save { name?, at, data, done }`: add `data` (base64) at byte `at` of the picture `name`, a new one without
/// a name. Gives the name to go on with, and the finished picture's path once `done`.
pub fn save(dir: Option<&Path>, p: &Value) -> R<Value> {
    let dir = dir.ok_or("Nova keeps no pasted pictures here.")?;
    let data = STANDARD
        .decode(p["data"].as_str().ok_or("Missing data")?)
        .map_err(|_| "That picture arrived damaged.")?;
    let at = p["at"].as_u64().ok_or("Missing at")?;
    if at.saturating_add(data.len() as u64) > MOST {
        return Err(TOO_BIG.into());
    }
    let now = seq_shell::routines::now_ms();
    let (name, mut file) = match p["name"].as_str() {
        None => {
            make_folder(dir)?;
            tidy(dir, now);
            let id = crate::endpoint::nonce::<12>().map_err(e)?;
            let name = format!("{now:013}-{id}.part");
            let mut new = fs::OpenOptions::new();
            new.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
            let file = new.open(dir.join(&name)).map_err(e)?;
            (name, file)
        }
        Some(name) => {
            if !matches!(ours(name), Some((_, "part"))) {
                return Err("No such picture.".into());
            }
            let file = fs::OpenOptions::new().append(true).open(dir.join(name));
            (name.to_owned(), file.map_err(|_| "No such picture.")?)
        }
    };
    if file.metadata().map_err(e)?.len() != at {
        return Err("That picture arrived out of order.".into());
    }
    file.write_all(&data).map_err(e)?;
    drop(file);
    if p["done"] != true {
        return Ok(json!(name));
    }
    let part = dir.join(&name);
    let mut head = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(fs::File::open(&part).map_err(e)?, 16),
        &mut head,
    )
    .map_err(e)?;
    let Some(ext) = kind(&head) else {
        let _ = fs::remove_file(&part);
        return Err("Use a PNG, JPEG, GIF or WebP image.".into());
    };
    let whole = part.with_extension(ext);
    fs::rename(&part, &whole).map_err(e)?;
    Ok(json!(whole))
}

fn make_folder(dir: &Path) -> R<()> {
    let mut make = fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(dir).map_err(e)
}

/// The newest [`KEEP`] pictures of the last thirty days stay, and a part left behind for a day goes.
fn tidy(dir: &Path, now: i64) {
    let mut all: Vec<(i64, String)> = (fs::read_dir(dir).into_iter().flatten().flatten())
        .filter_map(|f| f.file_name().into_string().ok())
        .filter_map(|name| Some((ours(&name)?.0, name)))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    for (i, (at, name)) in all.iter().enumerate() {
        let left = name.ends_with(".part") && now - at > 86_400_000;
        if i >= KEEP || now - at > KEEP_MS || left {
            let _ = fs::remove_file(dir.join(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789abcdefghij";

    fn part(name: Option<&str>, at: usize, data: &[u8], done: bool) -> Value {
        json!({"name":name,"at":at,"data":STANDARD.encode(data),"done":done})
    }

    #[test]
    fn a_picture_in_parts_is_one_picture() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("attachments");
        let send = |p: Value| save(Some(&to), &p);
        let name = send(part(None, 0, &PNG[..10], false)).unwrap();
        let name = name.as_str();
        assert!(send(part(name, 0, &PNG[10..], true)).is_err(), "sent twice");
        assert_eq!(
            send(part(name, 10, &PNG[10..20], false)).unwrap(),
            name.unwrap()
        );
        let path = send(part(name, 20, &PNG[20..], true)).unwrap();
        assert_eq!(fs::read(path.as_str().unwrap()).unwrap(), PNG);
        assert!(path.as_str().unwrap().ends_with(".png"));
        assert!(send(part(name, 0, PNG, true)).is_err(), "it is finished");
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
    }

    #[test]
    fn only_a_picture_of_a_fair_size_under_a_name_made_here() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("notes.txt"), "mine").unwrap();
        let send = |p: Value| save(Some(dir.path()), &p);
        for name in [
            "notes.txt",
            "../notes.txt",
            "1734300000000-0123456789abcdef01234567.png",
        ] {
            assert!(send(part(Some(name), 0, PNG, true)).is_err(), "{name}");
        }
        assert!(send(part(None, 0, b"#!/bin/sh", true)).is_err());
        assert_eq!(
            send(part(None, MOST as usize, PNG, true)).unwrap_err(),
            TOO_BIG
        );
        assert!(save(None, &part(None, 0, PNG, true)).is_err());
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "a refused one leaves nothing");
        assert_eq!(fs::read(dir.path().join("notes.txt")).unwrap(), b"mine");
    }

    #[test]
    fn old_pictures_go_and_other_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let old = "1000000000000-0123456789abcdef01234567.png";
        for name in [old, "photo.png"] {
            fs::write(dir.path().join(name), PNG).unwrap();
        }
        save(Some(dir.path()), &part(None, 0, PNG, true)).unwrap();
        assert!(!dir.path().join(old).exists());
        assert!(dir.path().join("photo.png").exists());
    }
}
