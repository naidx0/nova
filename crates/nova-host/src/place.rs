//! Where an agent really works: the top folder of the repository in which it changes files and runs commands. That need not
//! be the folder of its session.

use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{Call, CallState, FilePiece, Folders, Tool, files};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where this was done. Nothing when that says nothing, and `None` in it when it was in the folder of the session.
pub fn of(call: &Call, folder: &Path) -> Option<Option<String>> {
    let at = files::within(folder, &call.at)?;
    let at = match call.tool {
        Tool::Write if call.state != CallState::Done => return None,
        Tool::Write if call.at.is_empty() => files::within(folder, &call.target)?.parent()?.into(),
        Tool::Write => at.parent()?.into(),
        Tool::Run => goes(at, &call.target)?,
        // A command that only reads.
        _ if !call.at.is_empty() => at,
        _ => return None,
    };
    let own = lies(folder)?;
    // Most is done right there.
    if at == folder {
        return Some(None);
    }
    let there = top(&lies(&at)?, &own)?;
    let other = Some(&there) != top(&own, &own).as_ref();
    Some(other.then(|| there.to_string_lossy().into()))
}

/// The folders in this one, or in the person's home.
pub fn folders(at: &str) -> std::io::Result<Folders> {
    let home = || std::env::home_dir().ok_or(std::io::ErrorKind::NotFound);
    let at = match at.strip_prefix('~') {
        _ if at.is_empty() => home()?,
        Some(rest) => home()?.join(rest.trim_start_matches(['/', '\\'])),
        None => at.into(),
    };
    if !at.is_absolute() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    // Without a slash at its end, so that it is the same one again.
    let at: PathBuf = at.components().collect();
    let shown = |it: std::io::Result<fs::DirEntry>| {
        let it = it.ok()?;
        let name = it.file_name().into_string().ok()?;
        // A link to a folder is one too.
        (!name.starts_with(['.', '$']) && it.path().is_dir()).then_some(name)
    };
    let mut names: Vec<_> = fs::read_dir(&at)?.filter_map(shown).take(2_000).collect();
    names.sort_by_cached_key(|it| it.to_lowercase());
    let words = |it: &Path| it.to_string_lossy().into_owned();
    Ok(Folders { up: at.parent().map(words), at: words(&at), names })
}

/// So much of a file goes at once: it has to be over before a line that often breaks does.
const PIECE: u64 = 128 << 10;

/// The file that this names in one of these folders, by its real place.
fn named(folders: &[PathBuf], name: &str) -> io::Result<(fs::File, FilePiece)> {
    let mut all = folders.iter().filter_map(|it| files::within(it, name));
    let path = match files::whole(name) {
        // One that is whole needs no folder.
        Some(_) => all.next().or_else(|| files::within(Path::new(""), name)),
        None => all.find(|it| it.exists()),
    };
    let path = files::real(path.ok_or(io::ErrorKind::NotFound)?)?;
    // Nothing that waits for somebody to write into it is ever opened.
    let is = path.metadata()?;
    if !is.is_file() {
        return Err(if is.is_dir() { io::ErrorKind::IsADirectory } else { io::ErrorKind::InvalidInput }.into());
    }
    let file = fs::File::open(&path)?;
    let is = file.metadata()?;
    let written = is.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |it| it.as_millis() as _);
    let words = path.to_string_lossy().into();
    Ok((file, FilePiece { path: words, written, size: is.len(), at: 0, piece: String::new() }))
}

/// What stands from there on in it.
pub fn file(folders: &[PathBuf], name: &str, at: u64) -> io::Result<FilePiece> {
    let (mut file, is) = named(folders, name)?;
    let mut piece = vec![];
    if at < is.size {
        file.seek(SeekFrom::Start(at))?;
        file.take(PIECE).read_to_end(&mut piece)?;
    }
    Ok(FilePiece { at, piece: BASE64_STANDARD.encode(piece), ..is })
}

/// So much of a file says whether it is a picture, and a larger one is not opened only to be made small.
const BEGINS: u64 = 4 << 10;
const OPENS: u64 = 64 << 20;

/// The picture that this names, for a place with so many dots. None in it: it is no picture. One that cannot be made small
/// has no piece, and says how large it is.
pub fn picture(folders: &[PathBuf], name: &str, dots: [u32; 2]) -> io::Result<Option<FilePiece>> {
    let (mut file, is) = named(folders, name)?;
    let mut bytes = vec![];
    (&mut file).take(BEGINS).read_to_end(&mut bytes)?;
    if !nova_small::is_picture(&bytes) {
        return Ok(None);
    }
    if is.size > OPENS {
        return Ok(Some(is));
    }
    // It can grow meanwhile.
    file.take(OPENS).read_to_end(&mut bytes)?;
    Ok(Some(match nova_small::placed(bytes, dots) {
        Some(small) => FilePiece { size: small.len() as u64, piece: BASE64_STANDARD.encode(small), ..is },
        None => is,
    }))
}

#[cfg(test)]
thread_local! {
    /// So many real places this thread asked the system for.
    static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The system reads each folder on the way to it for links, and Windows opens it.
fn lies(at: &Path) -> Option<PathBuf> {
    #[cfg(test)]
    LOOKED.set(LOOKED.get() + 1);
    files::real(at).ok()
}

/// The home of the person. It stays where it is while they work.
fn home() -> Option<&'static Path> {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    if HOME.get().is_none() {
        _ = HOME.set(lies(&std::env::home_dir()?)?);
    }
    HOME.get().map(PathBuf::as_path)
}

/// The repository that this is in, or the folder of the session. Both are said by their real places.
fn top(at: &Path, folder: &Path) -> Option<PathBuf> {
    // Some keep their settings in git, and with them the folder that holds everything they have.
    let kept = |it: &&Path| files::has_git(it) && Some(files::bare(it)) != home().map(files::bare);
    // One that is above a long one has a short name on Windows.
    let named = |it: &Path| if *it == *files::bare(it) { it.into() } else { lies(it).unwrap_or(it.into()) };
    let top = at.ancestors().find(kept).map(named);
    top.or_else(|| files::bare(at).starts_with(files::bare(folder)).then(|| folder.into()))
}

/// The branch that lies in this folder, read where git keeps it: a program for each look would be slow. Nothing without one.
pub fn branch(folder: &Path) -> Option<String> {
    let folder = lies(folder)?;
    let top = top(&folder, &folder)?;
    let head = fs::read_to_string(files::git_file(&top, "HEAD").ok()??).ok()?;
    // A newer git keeps it in a table and writes this in its place.
    head.trim().strip_prefix("ref: refs/heads/").filter(|it| *it != ".invalid").map(Into::into)
}

/// The folder in which a command does its work: where it goes, or where it tells git to look. Nothing when nobody can say.
fn goes(mut at: PathBuf, command: &str) -> Option<PathBuf> {
    let (mut there, mut lost) = (None, false);
    for words in commands(command) {
        let first = words[0].to_lowercase();
        let named = match &*first {
            "cd" | "pushd" | "set-location" => words[1..].iter().find(|it| !it.starts_with('-') && *it != "/d"),
            "git" if words.get(1).is_some_and(|it| it == "-C") => words.get(2),
            _ => continue,
        };
        let Some(to) = named.and_then(|to| real(&at, to)) else {
            lost = true;
            continue;
        };
        if first != "git" {
            at.clone_from(&to);
        }
        there = Some(to);
    }
    there.or((!lost).then_some(at))
}

/// The folder of this name, when there is one.
fn real(at: &Path, name: &str) -> Option<PathBuf> {
    // The shell of Git for Windows writes C:/ as /c/.
    let drive = name.strip_prefix('/').filter(|_| cfg!(windows)).map(|it| it.split_once('/').unwrap_or((it, "")));
    let name = match drive {
        Some((drive, rest)) if drive.len() == 1 => format!("{drive}:/{rest}"),
        _ => format!("{name}/"),
    };
    files::within(at, &name).filter(|it| it.is_dir())
}

/// Each command of a line in its words, without quotes.
fn commands(line: &str) -> Vec<Vec<String>> {
    let (mut all, mut now, mut word, mut quote) = (vec![], vec![], None::<String>, None);
    for sign in line.chars().chain(['\n']) {
        let ends = quote.is_none() && "\n;&|()".contains(sign);
        match quote {
            Some(end) if end == sign => quote = None,
            None if matches!(sign, '"' | '\'') => {
                quote = Some(sign);
                word.get_or_insert_default();
            }
            None if ends || sign.is_whitespace() => now.extend(word.take()),
            _ => word.get_or_insert_default().push(sign),
        }
        if ends && !now.is_empty() {
            all.push(std::mem::take(&mut now));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_files_are_read_without_a_program_that_the_folder_names() {
        let room = tempfile::tempdir().unwrap();
        let (at, ran) = (room.path().join("shop"), room.path().join("ran"));
        fs::create_dir(&at).unwrap();
        fs::write(at.join("a.md"), "a").unwrap();
        let program = format!("echo >'{}';:", ran.to_string_lossy().replace('\\', "/"));
        let git = |args: &[&str]| {
            let git = nova_changes::find("git").unwrap();
            assert!(std::process::Command::new(git).args(args).current_dir(&at).status().unwrap().success());
        };
        git(&["init", "-q"]);
        git(&["config", "core.fsmonitor", &program]);
        git(&["ls-files", "-co"]);
        assert!(ran.exists(), "git itself starts it");
        fs::remove_file(&ran).unwrap();
        assert_eq!(crate::tools::names(&at), ["a.md"]);
        assert!(!ran.exists());
    }

    /// To look there would sign the person in at that computer.
    #[test]
    fn a_folder_on_another_computer_is_no_place() {
        let room = tempfile::tempdir().unwrap();
        fs::write(room.path().join("a.md"), "a").unwrap();
        // It leads to a folder that is there, so only the way it is written can be the reason.
        let far =
            if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", room.path().display()) };
        let runs = |target: String, at: &str| {
            let call = Call { tool: Tool::Run, target, at: at.into(), ..Default::default() };
            of(&call, room.path())
        };
        assert_eq!(runs("ls".into(), ""), Some(None));
        assert_eq!(runs("ls".into(), &far), None);
        assert!(real(room.path(), &far).is_none() && real(room.path(), ".").is_some());
        assert!(file(&[room.path().into()], "a.md", 0).is_ok());
        for folders in [vec![], vec![room.path().into()]] {
            assert!(file(&folders, &format!("{far}/a.md"), 0).is_err());
            assert!(file(&folders, &format!("{}/a.md", room.path().display()), 0).is_ok());
        }
    }

    /// The branch is there, so only the way to it can be the reason.
    #[test]
    fn a_branch_that_is_kept_on_another_computer_is_none() {
        let room = tempfile::tempdir().unwrap();
        let (at, kept) = (room.path().join("shop"), room.path().join("kept"));
        for it in [&at, &kept] {
            fs::create_dir(it).unwrap();
        }
        fs::write(kept.join("HEAD"), "ref: refs/heads/sums\n").unwrap();
        let far = if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", kept.display()) };
        for (to, is) in [(kept.display().to_string(), Some("sums")), (far, None)] {
            fs::write(at.join(".git"), format!("gitdir: {to}\n")).unwrap();
            assert_eq!(branch(&at).as_deref(), is, "{to}");
        }
    }

    /// With thirty agents nine of ten such questions were for a place that was known already. A link that somebody moves during
    /// a step counts at the next one.
    #[test]
    fn a_step_asks_for_each_real_place_once() {
        let room = tempfile::tempdir().unwrap();
        let room = files::real(room.path()).unwrap();
        for name in ["shop/.git/objects", "shop/src", "other/.git/objects", "other/src"] {
            fs::create_dir_all(room.join(name)).unwrap();
        }
        for (name, branch) in [("shop", "sums"), ("other", "taxes")] {
            fs::write(room.join(name).join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        }
        let shop = room.join("shop");
        let call = |tool, target: &str| Call { tool, target: target.into(), state: CallState::Done, ..Call::default() };
        let asked = |does: &dyn Fn() -> Option<Option<String>>| {
            LOOKED.set(0);
            (does(), LOOKED.get())
        };
        // Once where the home of the person is, and that is known from then on.
        branch(&shop);
        let other = Some(Some(room.join("other").to_string_lossy().into_owned()));
        assert_eq!(asked(&|| of(&call(Tool::Run, "ls"), &shop)), (Some(None), 1), "in the folder of the session");
        assert_eq!(asked(&|| of(&call(Tool::Write, "src/a.rs"), &shop)), (Some(None), 2));
        assert_eq!(asked(&|| of(&call(Tool::Run, "cd ../other/src && ls"), &shop)), (other.clone(), 2));
        assert_eq!(asked(&|| Some(branch(&shop))), (Some(Some("sums".into())), 1));
        #[cfg(unix)]
        {
            let link = room.join("link");
            std::os::unix::fs::symlink(&shop, &link).unwrap();
            let there = |name: &str| of(&call(Tool::Write, &format!("{}/a.rs", link.join(name).display())), &shop);
            assert_eq!((there("src"), branch(&link).as_deref()), (Some(None), Some("sums")));
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(room.join("other"), &link).unwrap();
            assert_eq!((there("src"), branch(&link).as_deref()), (other, Some("taxes")));
        }
    }

    #[test]
    fn the_folders_of_a_folder_are_said_by_name_and_no_files() {
        let room = tempfile::tempdir().unwrap();
        for name in ["b", "A", ".hidden", "b/c"] {
            fs::create_dir_all(room.path().join(name)).unwrap();
        }
        fs::write(room.path().join("note.txt"), "").unwrap();
        let at = room.path().to_string_lossy().into_owned();
        let all = folders(&format!("{at}{}", std::path::MAIN_SEPARATOR)).unwrap();
        assert_eq!((all.at.as_str(), all.names), (&*at, vec!["A".to_owned(), "b".to_owned()]));
        assert_eq!(folders(&room.path().join("b").to_string_lossy()).unwrap().up.as_deref(), Some(&*at));
        assert!(folders("b").is_err() && folders(&room.path().join("no").to_string_lossy()).is_err());
        assert!(PathBuf::from(folders("").unwrap().at).is_dir());
    }

    #[test]
    fn a_command_says_in_which_folder_it_works() {
        let room = tempfile::tempdir().unwrap();
        let room = files::real(room.path()).unwrap();
        for name in ["app/src", "two words", "shop"] {
            std::fs::create_dir_all(room.join(name)).unwrap();
        }
        let whole = room.join("app").to_string_lossy().replace('\\', "/");
        let is = |command: &str| {
            let at = files::real(goes(room.join("shop"), command)?).unwrap();
            Some(at.strip_prefix(&room).unwrap().to_string_lossy().replace('\\', "/"))
        };
        for (command, there) in [
            ("cargo test", Some("shop")),
            ("cd ../app && cargo test", Some("app")),
            ("cd ../app; cd src; ls", Some("app/src")),
            ("(cd '../two words' && ls) | head", Some("two words")),
            ("cargo fmt\ncd \"../two words\"\nls", Some("two words")),
            ("git -C ../app log && ls", Some("app")),
            ("Set-Location -LiteralPath ../app", Some("app")),
            // Only what goes somewhere is one, and not each word that is called so.
            ("echo cd ../app", Some("shop")),
            ("git log -C ../app", Some("shop")),
            ("echo 'x; cd ../app'", Some("shop")),
            // Nobody knows where that is.
            ("cd $ROOT && ls", None),
            ("cd ../gone", None),
            ("cd ../app && cat <<END\ncd nowhere\nEND", Some("app")),
        ] {
            assert_eq!(is(command).as_deref(), there, "{command}");
        }
        assert_eq!(is(&format!("cd {whole}/src && ls")).as_deref(), Some("app/src"));
        if cfg!(windows) {
            let (drive, rest) = whole.split_once(":/").unwrap();
            assert_eq!(is(&format!("cd /{}/{rest} && ls", drive.to_lowercase())).as_deref(), Some("app"));
        }
    }
}
