//! What stands in an index of git's, read without git. Only Nova's own is read so: nobody else writes it, and never while this
//! reads. What is not understood here is nothing, and git is asked.

use sha2::Digest;

use std::{
    fs,
    io::ErrorKind,
    path::Path,
    sync::{Mutex, PoisonError},
    time::SystemTime,
};

pub type Sound = ((u64, SystemTime), usize);

/// One file in it.
pub struct Entry<'a> {
    pub path: &'a [u8],
    id: &'a [u8],
}

impl Entry<'_> {
    /// As git writes it.
    pub fn id(&self) -> String {
        self.id.iter().map(|it| format!("{it:02x}")).collect()
    }
}

/// Bits of an entry: more of them follow, it is only meant to come, and it is one of several that are not merged.
const MORE: u16 = 0x4000;
const MEANT: u16 = 0x2000;
const STAGE: u16 = 0x3000;

fn sum(bytes: &[&[u8]], long: bool) -> Vec<u8> {
    if long {
        bytes.iter().fold(sha2::Sha256::new(), |all, it| all.chain_update(it)).finalize().to_vec()
    } else {
        let mut all = sha1_smol::Sha1::new();
        bytes.iter().for_each(|it| all.update(it));
        all.digest().bytes().to_vec()
    }
}

/// How git names a file with these bytes.
pub fn name(bytes: &[u8], long: bool) -> String {
    let id = sum(&[format!("blob {}\0", bytes.len()).as_bytes(), bytes], long);
    Entry { path: b"", id: &id }.id()
}

fn number(from: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(from.get(..4)?.try_into().ok()?))
}

/// Gives each file that a tree made of it would have, in its order. One that is not there has none. None: something in it is not
/// known here, and what was given until then is not all. `sound`: the one whose sum was right the last time, and how long that was.
/// To take it is most of the work in a large project.
pub fn each(file: &Path, sound: &Mutex<Option<Sound>>, mut one: impl FnMut(Entry)) -> Option<()> {
    let is = fs::metadata(file).ok().and_then(|it| Some((it.len(), it.modified().ok()?)));
    let all = match fs::read(file) {
        Ok(all) => all,
        Err(e) => return (e.kind() == ErrorKind::NotFound).then_some(()),
    };
    let (version, many) = (number(all.get(4..)?)?, number(all.get(8..)?)?);
    if !all.starts_with(b"DIRC") || !(2..=4).contains(&version) {
        return None;
    }
    // The sum of all of it stands at the end, as long as the names in it are. Without one git looks itself.
    let fits =
        |size: &usize| all.len().checked_sub(*size).is_some_and(|end| sum(&[&all[..end]], *size == 32) == all[end..]);
    let mut sound = sound.lock().unwrap_or_else(PoisonError::into_inner);
    let known = sound.filter(|it| Some(it.0) == is).map(|it| it.1);
    let size = known.or_else(|| [20, 32].into_iter().find(fits))?;
    *sound = is.map(|is| (is, size));
    drop(sound);
    let end = all.len() - size;
    let (mut at, mut path) = (12, vec![]);
    for _ in 0..many {
        let begins = at;
        let id = all.get(at + 40..at + 40 + size)?;
        at += 40 + size;
        let flags = u16::from_be_bytes(all.get(at..at + 2)?.try_into().ok()?);
        at += 2;
        let mut meant = false;
        if flags & MORE != 0 {
            meant = u16::from_be_bytes(all.get(at..at + 2)?.try_into().ok()?) & MEANT != 0;
            at += 2;
        }
        if version == 4 {
            // So many letters of the last one go, and these come.
            let mut gone = 0_usize;
            loop {
                let byte = *all.get(at)?;
                at += 1;
                gone = gone.checked_mul(128)?.checked_add(usize::from(byte & 127))?;
                if byte & 128 == 0 {
                    break;
                }
                gone += 1;
            }
            path.truncate(path.len().checked_sub(gone)?);
        } else {
            path.clear();
        }
        let long = all.get(at..end)?.iter().position(|it| *it == 0)?;
        path.extend_from_slice(&all[at..at + long]);
        at += long + 1;
        if version != 4 {
            // Each begins at a multiple of eight.
            at = begins + (at - begins).next_multiple_of(8);
        }
        if flags & STAGE == 0 && !meant {
            one(Entry { path: &path, id });
        }
    }
    // One with a small letter has to be known, or the files are not all: they lie in another index too, or a folder stands there
    // for all that is in it.
    while at < end {
        let name = all.get(at..at + 4)?;
        if !name[0].is_ascii_uppercase() {
            return None;
        }
        at = at.checked_add(8)?.checked_add(number(&all[at + 4..])? as usize)?;
    }
    (at == end).then_some(())
}
