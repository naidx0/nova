//! What plugs into Nova beside talks, pages and terminals: each is a kind of file with a name, and all that the engine has to
//! know of it is one line here. How it looks and what it does is in a folder of the window, with a line in `window/src/plugs.rs`.

pub mod canvas;
pub mod sets;

use crate::files;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

/// So many bytes a file of these can have. Nova reads no larger one and writes none: it could not open that again.
pub const LARGEST: u64 = 64 << 20;

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Plug {
    pub key: &'static str,
    /// What one opens a new one with.
    pub name: &'static str,
    /// What one of them is, in one word. One that nobody named is called so.
    pub one: &'static str,
    /// How the names of its files end, in small letters. A new one gets the first.
    pub ends: &'static [&'static str],
    /// What else a person would type for it.
    pub also: &'static str,
    /// What is in its file, for an agent. Nothing: it is none of these.
    pub says: fn(&[u8]) -> Option<String>,
}

pub static PLUGS: &[Plug] = &[Plug {
    key: "canvas",
    name: "Canvas",
    one: "Drawing",
    ends: &[".canvas.stx", ".stx"],
    also: "new drawing draw sketch whiteboard board diagram design",
    says: canvas::says,
}];

/// All of such a file. Everybody who wants one reads it here.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    fits(file.metadata()?.len())?;
    let mut bytes = vec![];
    // It can grow meanwhile.
    file.take(LARGEST + 1).read_to_end(&mut bytes)?;
    fits(bytes.len() as u64).map(|()| bytes)
}

pub fn fits(bytes: u64) -> io::Result<()> {
    let why = || format!("it is larger than {} MB, the most that Nova opens", LARGEST >> 20);
    if bytes > LARGEST { Err(io::Error::new(io::ErrorKind::FileTooLarge, why())) } else { Ok(()) }
}

/// Whose file this is.
pub fn of(path: &str) -> Option<&'static Plug> {
    parted(path).map(|it| it.0)
}

/// What a file is called to a person: one of these without its ending.
pub fn called(path: &str) -> &str {
    let name = files::names(path).next().unwrap_or(path);
    parted(path).map_or(name, |(plug, name)| if name.is_empty() { plug.one } else { name })
}

/// A name that a person gave, as the name of a file on every computer. Nothing: no letter of it can stand in one.
pub fn as_file(name: &str) -> Option<String> {
    let bad = |it: char| it.is_control() || r#"/\:*?"<>|"#.contains(it);
    let words = name.replace(bad, " ");
    let name: String = words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let name = name.trim_matches(['.', ' ']);
    // What comes behind a name of a device does not count for Windows: with `NUL.canvas.stx` it writes into nothing.
    let sign = if files::is_device(name) { "_" } else { "" };
    (!name.is_empty()).then(|| format!("{sign}{name}"))
}

impl Plug {
    /// Whether nobody gave it this name: "Drawing", "Drawing 2".
    pub fn is_unnamed(&self, name: &str) -> bool {
        let rest = name.strip_prefix(self.one);
        rest.is_some_and(|it| it.is_empty() || it.strip_prefix(' ').is_some_and(|it| it.parse::<u32>().is_ok()))
    }
}

fn parted(path: &str) -> Option<(&'static Plug, &str)> {
    let name = files::names(path).next()?;
    let without = |end: &str| {
        let at = name.len().checked_sub(end.len())?;
        name.get(at..)?.eq_ignore_ascii_case(end).then(|| &name[..at])
    };
    PLUGS.iter().find_map(|plug| Some((plug, plug.ends.iter().find_map(|end| without(end))?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::FileKind;

    /// The large one has only a length, so nobody could have read it and be here so soon.
    #[test]
    fn a_file_that_is_too_large_is_not_read() {
        let room = tempfile::tempdir().unwrap();
        let at = room.path().join("a.canvas.stx");
        std::fs::write(&at, "{}").unwrap();
        assert_eq!(read(&at).unwrap(), b"{}");
        File::options().write(true).open(&at).unwrap().set_len(u64::from(u32::MAX)).unwrap();
        let why = read(&at).unwrap_err();
        assert_eq!(why.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(why.to_string(), "it is larger than 64 MB, the most that Nova opens");
        assert!(fits(LARGEST).is_ok() && fits(LARGEST + 1).is_err());
        assert_eq!(read(&room.path().join("gone")).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_file_of_a_plug_is_known_by_its_end_and_called_without_it() {
        for (path, name) in [
            ("/shop/Launch.canvas.stx", "Launch"),
            ("C:\\shop\\Plan 2.STX", "Plan 2"),
            ("/shop/été.canvas.stx", "été"),
            ("/shop/.canvas.stx", "Drawing"),
        ] {
            assert_eq!((of(path).map(|it| it.key), called(path)), (Some("canvas"), name), "{path}");
            assert!(matches!(FileKind::of(path), FileKind::Plug(it) if it.key == "canvas"), "{path}");
        }
        assert_eq!(FileKind::of("a.canvas.stx").word(), "Drawing");
        for (name, is) in [("Drawing", true), ("Drawing 12", true), ("Drawing of it", false), ("Launch", false)] {
            assert_eq!(PLUGS[0].is_unnamed(name), is, "{name}");
        }
        for path in ["/shop/notes.md", "stx", "é", "/shop/canvas.stx.md"] {
            assert_eq!((of(path), called(path)), (None, files::names(path).next().unwrap()), "{path}");
        }
    }

    #[test]
    fn a_name_of_a_person_can_stand_on_every_disk() {
        for (name, file) in [
            ("How we ship", "How we ship"),
            ("Now / next: 2027?", "Now next 2027"),
            ("..\\up/.hidden.", "up .hidden"),
            ("Überblick", "Überblick"),
            ("NUL", "_NUL"),
            ("aux.1", "_aux.1"),
            ("Com1 .x", "_Com1 .x"),
            ("Console", "Console"),
        ] {
            assert_eq!(as_file(name).as_deref(), Some(file), "{name}");
        }
        assert_eq!((as_file(" / "), as_file("...")), (None, None));
        assert_eq!(as_file(&"é".repeat(200)).unwrap().chars().count(), 80);
    }

    #[test]
    fn no_two_plugs_want_the_same() {
        let all = |of: fn(&Plug) -> Vec<&str>| PLUGS.iter().flat_map(of).collect::<Vec<_>>();
        for all in [all(|it| vec![it.key]), all(|it| it.ends.to_vec())] {
            assert!(all.iter().enumerate().all(|(at, it)| !it.is_empty() && !all[..at].contains(it)), "{all:?}");
        }
        assert!(all(|it| it.ends.to_vec()).iter().all(|it| it.starts_with('.') && *it == it.to_lowercase()));
    }
}
