//! For tries only: a program that carries a note at its very end says it is another version, or fails on purpose. So one
//! build stands for a whole row of versions, good and bad. The note is read only when `NOVA_SETUP_TRY` is set.

use crate::{Places, Version};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
};

const MARK: &str = "\nNOVA-TRIAL ";
const SIZE: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Ends right away.
    Ends,
    /// Runs, but no window ever comes.
    NoWindow,
    /// Is well at first, and ends a moment after that. Only for a Nova without a window.
    Dies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trial {
    pub version: Version,
    pub fault: Option<Fault>,
}

impl Trial {
    /// What this program says it is.
    pub fn of(program: &Path) -> Option<Self> {
        Places::is_try().then(|| Self::read(program)).flatten()
    }

    fn read(program: &Path) -> Option<Self> {
        let mut file = File::open(program).ok()?;
        file.seek(SeekFrom::End(-(SIZE as i64))).ok()?;
        let mut end = [0; SIZE];
        file.read_exact(&mut end).ok()?;
        let text = std::str::from_utf8(&end).ok()?.strip_prefix(MARK)?.trim_end();
        let (version, fault) = text.split_once(' ').unwrap_or((text, ""));
        let fault = match fault {
            "ends" => Some(Fault::Ends),
            "no-window" => Some(Fault::NoWindow),
            "dies" => Some(Fault::Dies),
            _ => None,
        };
        Some(Self { version: version.parse().ok()?, fault })
    }

    /// The bytes that make a program this version: `0.2.0`, `0.3.0 ends`.
    pub fn note(says: &str) -> Vec<u8> {
        format!("{:<SIZE$}", format!("{MARK}{says}")).into_bytes()
    }
}

/// Before each thing that lasts. `NOVA_SETUP_STOP=7` ends the program at the seventh, as a power cut would.
pub(crate) fn step() {
    static STEPS: AtomicU32 = AtomicU32::new(0);
    static STOP: LazyLock<Option<u32>> =
        LazyLock::new(|| Places::is_try().then(|| std::env::var("NOVA_SETUP_STOP").ok()?.parse().ok()).flatten());
    if let Some(stop) = *STOP
        && STEPS.fetch_add(1, Ordering::Relaxed) + 1 == stop
    {
        std::process::abort();
    }
}

#[test]
fn the_note_at_the_end_is_read() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("it");
    std::fs::write(&file, [b"program".repeat(40), Trial::note("0.3.0 ends")].concat()).unwrap();
    assert_eq!(Trial::read(&file), Some(Trial { version: Version(0, 3, 0), fault: Some(Fault::Ends) }));
    std::fs::write(&file, b"program".repeat(40)).unwrap();
    assert_eq!(Trial::read(&file), None);
}
