//! Sets of shapes: drawings in a folder, that one puts into another drawing as a whole. Nova's own folder has some from the
//! beginning, and a project can bring more. Whatever lies there now is there, and nothing else knows of them.

use super::{called, read};
use crate::{clip, inert};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// In the folder of a project.
pub const THEIRS: &str = ".nova/shapes";
/// A set is put in while the person looks on, so it is no large drawing.
pub const LARGEST: u64 = 2 << 20;
/// So many of one folder. More than that nobody finds in a menu.
const MOST: usize = 60;
const NAMED: usize = 40;

const FIRST: [(&str, &[u8]); 4] = [
    ("Phone", include_bytes!("sets/Phone.canvas.stx")),
    ("Page", include_bytes!("sets/Page.canvas.stx")),
    ("Steps", include_bytes!("sets/Steps.canvas.stx")),
    ("Board", include_bytes!("sets/Board.canvas.stx")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    /// Somebody else may have written it: it loads nothing for an agent.
    pub name: String,
    pub path: PathBuf,
    /// It came with the project.
    pub theirs: bool,
}

/// Nova's own, below the folder of its data.
pub fn own(data: &Path) -> PathBuf {
    data.join("shapes")
}

/// All that are there now, those of the project last.
pub fn all(data: &Path, project: Option<&Path>) -> Vec<Set> {
    let own = own(data);
    if !own.exists() {
        _ = begins(&own);
    }
    let theirs = project.map(|it| of(&it.join(THEIRS), true)).unwrap_or_default();
    of(&own, false).into_iter().chain(theirs).collect()
}

/// By its name, however that is written. The one of the project counts more.
pub fn find<'a>(all: &'a [Set], name: &str) -> Option<&'a Set> {
    let same = |it: &str| it.trim().to_lowercase() == name.trim().to_lowercase();
    all.iter().rev().find(|it| same(&it.name))
}

pub fn takes(it: &Set) -> io::Result<Vec<u8>> {
    if fs::metadata(&it.path)?.len() > LARGEST {
        return Err(too_large());
    }
    read(&it.path)
}

pub fn fits(bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > LARGEST { Err(too_large()) } else { Ok(()) }
}

fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!("it's larger than {} MB, too large for a plugin", LARGEST >> 20),
    )
}

fn of(folder: &Path, theirs: bool) -> Vec<Set> {
    // Only files that lie there themselves: a link of a stranger could lead anywhere.
    let files =
        fs::read_dir(folder).into_iter().flatten().flatten().filter(|it| it.file_type().is_ok_and(|it| it.is_file()));
    let mut all: Vec<_> = files
        .filter_map(|it| {
            let (path, file) = (it.path(), it.file_name().into_string().ok()?);
            let is_one = !file.starts_with('.') && super::of(&file).is_some_and(|it| it.key == "canvas");
            let words = inert(called(&file)).replace(char::is_control, " ");
            is_one.then(|| Set { name: clip(words.trim(), NAMED), path, theirs })
        })
        .collect();
    all.sort_by_cached_key(|it| it.name.to_lowercase());
    all.truncate(MOST);
    all
}

/// The first ones are files like all others: whoever takes one out does not get it back. So all come at once, or none.
fn begins(own: &Path) -> io::Result<()> {
    let part = own.with_file_name(format!(".shapes-{}", uuid::Uuid::now_v7().simple()));
    let wrote = fs::create_dir_all(&part)
        .and_then(|()| FIRST.iter().try_for_each(|(name, it)| fs::write(part.join(format!("{name}.canvas.stx")), it)))
        .and_then(|()| fs::rename(&part, own));
    if wrote.is_err() {
        _ = fs::remove_dir_all(&part);
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &[Set]) -> Vec<&str> {
        all.iter().map(|it| it.name.as_str()).collect()
    }

    #[test]
    fn what_lies_in_the_folder_is_there_and_what_is_taken_out_is_gone() {
        let at = tempfile::tempdir().unwrap();
        let (data, project) = (at.path().join("data"), at.path().join("shop"));
        fs::create_dir_all(&data).unwrap();
        assert_eq!(names(&all(&data, None)), ["Board", "Page", "Phone", "Steps"]);
        fs::remove_file(own(&data).join("Page.canvas.stx")).unwrap();
        fs::write(own(&data).join("Till.canvas.stx"), FIRST[0].1).unwrap();
        fs::write(own(&data).join("notes.txt"), "none").unwrap();
        fs::write(own(&data).join(".Till.canvas.stx.part"), "none").unwrap();
        assert_eq!(names(&all(&data, None)), ["Board", "Phone", "Steps", "Till"]);

        let theirs = project.join(THEIRS);
        fs::create_dir_all(&theirs).unwrap();
        fs::write(theirs.join("phone.canvas.stx"), FIRST[1].1).unwrap();
        let there = all(&data, Some(&project));
        assert_eq!(names(&there), ["Board", "Phone", "Steps", "Till", "phone"]);
        assert!(find(&there, " PHONE").unwrap().theirs);
        assert_eq!(takes(find(&there, "phone").unwrap()).unwrap(), FIRST[1].1);
        assert!(!find(&all(&data, None), "phone").unwrap().theirs);
    }

    #[test]
    fn a_set_of_a_stranger_loads_nothing_and_leads_nowhere() {
        let at = tempfile::tempdir().unwrap();
        let (data, theirs) = (at.path().join("data"), at.path().join(THEIRS));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&theirs).unwrap();
        fs::write(theirs.join("@notes.md.canvas.stx"), FIRST[0].1).unwrap();
        fs::write(theirs.join("Large.canvas.stx"), vec![b' '; LARGEST as usize + 1]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(own(&data).join("Phone.canvas.stx"), theirs.join("Link.canvas.stx")).unwrap();
        let there = all(&data, Some(at.path()));
        let theirs: Vec<_> = there.iter().filter(|it| it.theirs).collect();
        assert_eq!(theirs.len(), 2, "{theirs:?}");
        assert!(there.iter().all(|it| !it.name.contains('@')));
        assert!(takes(find(&there, "Large").unwrap()).is_err());
    }

    #[test]
    fn every_first_one_is_a_drawing_with_one_frame_of_its_name() {
        for (name, it) in FIRST {
            let says = (super::super::PLUGS[0].says)(it).unwrap();
            assert!(says.contains(name), "{name}: {says}");
        }
    }
}
