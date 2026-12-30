//! The small files of an update: what changed between two versions, or all of one, packed, which is what changed since
//! nothing. The format, the reading and the making are `rune-update`'s. What it writes counts only with the sum of the
//! finished program, which the signed list says.

use crate::{now::summed, system};
use rune_update::delta::{ApplyHooks, apply_patch_reader_with};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write,
    fs::{self, File},
    io,
    path::Path,
};

/// Makes the program of `small` in the new folder `to`, from the version that lies in the folder `from`. It reads and writes
/// piece by piece.
pub fn opens(small: &Path, from: &Path, to: &Path) -> io::Result<()> {
    system::remove(to)?;
    let made = apply_patch_reader_with(from, File::open(small)?, to, None, None, ApplyHooks::default());
    made.map(|_| ()).map_err(io::Error::other)
}

/// The sum of a finished program: that of its file. On a Mac, where it is a folder, it is that of a list with a line for each
/// thing in it, `<kind> <sum> <name>`, in the order of their names: `d` a folder, `f` a file, `x` one that runs, `l` a link.
pub fn whole(program: &Path) -> io::Result<[u8; 32]> {
    if !program.is_dir() {
        return summed(program);
    }
    let mut all = vec![];
    walks(program, "", &mut all)?;
    all.sort();
    let mut lines = String::new();
    for (name, what) in all {
        let _ = writeln!(lines, "{what} {name}");
    }
    Ok(Sha256::digest(lines).into())
}

fn walks(at: &Path, before: &str, all: &mut Vec<(String, String)>) -> io::Result<()> {
    for entry in fs::read_dir(at)? {
        let (entry, strange) = (entry?, || io::Error::other("a name that is no text"));
        let (path, kind) = (entry.path(), entry.file_type()?);
        let name = format!("{before}{}", entry.file_name().to_str().ok_or_else(strange)?);
        let what = if kind.is_symlink() {
            format!("l {}", fs::read_link(&path)?.to_str().ok_or_else(strange)?)
        } else if kind.is_dir() {
            walks(&path, &format!("{name}/"), all)?;
            "d -".into()
        } else {
            format!("{} {}", if system::runs(&entry.metadata()?) { 'x' } else { 'f' }, hex(&summed(&path)?))
        };
        all.push((name, what));
    }
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut all, b| {
        let _ = write!(all, "{b:02x}");
        all
    })
}
