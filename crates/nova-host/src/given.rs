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

/// So long a name may be, in letters and in bytes: more no disk takes, with a number behind it.
const LONG: (usize, usize) = (120, 200);

/// Only a name, on every system, and never a way to another folder. A long one keeps its beginning and its end, which says
/// what kind it is. What Windows takes for a device gets a line before it.
pub fn plain(name: &str) -> String {
    let safe = |c: char| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c };
    let name: String = name.chars().map(safe).collect();
    let name = name.trim_matches(['.', ' ']);
    let all: Vec<char> = name.chars().collect();
    let mut keeps = all.len().min(LONG.0);
    let mut name = name.to_owned();
    while keeps < all.len() || name.len() > LONG.1 {
        let end = keeps / 3;
        name = all[..keeps - end - 1].iter().chain(&['…']).chain(&all[all.len() - end..]).collect();
        if name.len() <= LONG.1 {
            break;
        }
        keeps -= 5;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |of: &str| {
        let n = stem.strip_prefix(of).map(|it| it.chars().collect::<Vec<_>>());
        matches!(n.as_deref(), Some(['0'..='9' | '¹' | '²' | '³']))
    };
    if name.is_empty() {
        "file".into()
    } else if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&&*stem) || numbered("COM") || numbered("LPT")
    {
        format!("_{name}")
    } else {
        name
    }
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
        for long in ["\u{1f375}".repeat(300), "a".repeat(300), "\u{1f375}".repeat(51)] {
            let name = plain(&format!("{long}.png"));
            assert!(name.ends_with(".png") && name.len() <= LONG.1 && name.contains('…'), "{name}");
        }
        assert_eq!(
            ["nul", "Com1 .txt", "lpt²", "console.txt", "com10"].map(plain),
            ["_nul", "_Com1 .txt", "_lpt²", "console.txt", "com10"]
        );
    }
}
