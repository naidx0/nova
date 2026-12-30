//! `small <new folder> <file> [<version of the old one> <old folder>]` makes one small file of an update, for `tools/pack.py`,
//! and says in a line of JSON what the list has to say of it. A folder has one program in it, under the name that it has in its
//! place on a computer. Without an old one the file is all of the new one, packed. It opens each file once, as every Nova will,
//! and gives none out that does not make the very same program. Not shipped.

mod makes;

use nova_setup::{Id, Version, exe, hex, opens, summed, whole};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

const WORDS: &str = "small <new folder> <file> [<version of the old one> <old folder>]";

/// What lies in a folder that has one thing in it.
fn one(folder: &Path) -> io::Result<PathBuf> {
    let mut all = fs::read_dir(folder)?;
    match (all.next(), all.next()) {
        (Some(it), None) => Ok(it?.path()),
        _ => Err(io::Error::other(format!("{} has to have one program in it", folder.display()))),
    }
}

fn small(words: &[String]) -> io::Result<String> {
    let (new, file, old) = match words {
        [new, file] => (new, file, None),
        [new, file, version, old] => (new, file, Some((version, Path::new(old)))),
        _ => return Err(io::Error::other(WORDS)),
    };
    let (new, file, room) = (Path::new(new), Path::new(file), tempfile::tempdir()?);
    let (nothing, made) = (room.path().join("nothing"), room.path().join("made"));
    fs::create_dir(&nothing)?;
    let from = old.map_or(&*nothing, |it| it.1);
    makes::makes(from, new, file)?;
    let sum = whole(&one(new)?)?;
    opens(file, from, &made)?;
    if whole(&one(&made)?)? != sum {
        return Err(io::Error::other("it makes another program"));
    }
    let from = |(version, old): (&String, &Path)| -> io::Result<_> {
        let version: Version = version.parse().map_err(|()| io::Error::other(WORDS))?;
        let old = one(old)?;
        let [a, b, c, d, ..] = summed(&exe(&old))?;
        Ok(serde_json::json!({"version": Id { version, sum: [a, b, c, d] }.to_string(), "whole": hex(&whole(&old)?)}))
    };
    Ok(serde_json::json!({"size": fs::metadata(file)?.len(), "sha256": hex(&summed(file)?), "whole": hex(&sum),
        "from": old.map(from).transpose()?})
    .to_string())
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match small(&words) {
        Ok(says) => {
            println!("{says}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
