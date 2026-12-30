//! Files that a person gives to a talk from another computer. Its agent works here, so they have to be here.

use std::fs;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

use base64::prelude::{BASE64_STANDARD, Engine};
use uuid::Uuid;

/// The largest file that is taken.
const LARGE: u64 = 32 << 20;

/// Writes this piece. When it was the last one it gives the path. A piece that comes again takes its own place.
pub fn piece(folder: &Path, id: Uuid, name: &str, at: u64, piece: &str, last: bool) -> io::Result<Option<String>> {
    let wrong = |words| io::Error::new(io::ErrorKind::InvalidInput, words);
    let piece = BASE64_STANDARD.decode(piece).map_err(|_| wrong("a piece of it is broken"))?;
    let at_home = folder.join("pasted").join(id.simple().to_string());
    if at.saturating_add(piece.len() as u64) > LARGE {
        _ = fs::remove_dir_all(at_home);
        return Err(wrong("it has more than 32 MB"));
    }
    fs::create_dir_all(&at_home)?;
    let path = at_home.join(plain(name));
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(false).open(&path)?;
    if file.metadata()?.len() < at {
        return Err(wrong("a piece of it is missing"));
    }
    file.seek(SeekFrom::Start(at))?;
    file.write_all(&piece)?;
    Ok(last.then(|| path.to_string_lossy().into_owned()))
}

/// Only a name, on every system, and never a way to another folder. Of a long one the end stays: it says what kind it is.
pub fn plain(name: &str) -> String {
    let safe = |c: char| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c };
    let name: String = name.chars().map(safe).collect();
    let name = name.char_indices().rev().nth(59).map_or(&*name, |(at, _)| &name[at..]).trim_matches(['.', ' ']);
    if name.is_empty() { "file".into() } else { name.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn give(folder: &Path, name: &str, at: u64, words: &[u8], last: bool) -> io::Result<Option<String>> {
        piece(folder, Uuid::from_u128(7), name, at, &BASE64_STANDARD.encode(words), last)
    }

    #[test]
    fn a_file_comes_in_pieces_and_one_that_comes_twice_is_there_once() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(give(dir.path(), "prices.txt", 0, b"Tea ", false).unwrap(), None);
        assert_eq!(give(dir.path(), "prices.txt", 4, b"2, ", false).unwrap(), None);
        assert_eq!(give(dir.path(), "prices.txt", 4, b"2, ", false).unwrap(), None);
        let path = give(dir.path(), "prices.txt", 7, b"Rye 3", true).unwrap().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Tea 2, Rye 3");
        assert!(give(dir.path(), "prices.txt", 99, b"x", true).is_err(), "a piece is missing");
        assert!(give(dir.path(), "prices.txt", u64::MAX, b"x", true).is_err());
        assert!(give(dir.path(), "prices.txt", LARGE, b"x", true).is_err() && !Path::new(&path).exists(), "too large");
    }

    #[test]
    fn a_name_leads_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("pasted").join(Uuid::from_u128(7).simple().to_string());
        for name in ["../../host.lock", r"..\..\host.lock", "/etc/hosts", r"C:\Windows\x", "a.png:b", "..", ""] {
            let path = give(dir.path(), name, 0, b"x", true).unwrap().unwrap();
            assert_eq!(Path::new(&path).parent(), Some(&*home), "{name} went to {path}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(plain(&format!("{}.png", "\u{1f375}".repeat(300))).ends_with(".png"));
    }
}
