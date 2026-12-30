use crate::{
    Made, Places, Version,
    now::{patient, taken},
};
use rustix::process::{Pid, Signal, kill_process};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// On a Mac a program is a folder, `Nova.app`, with everything the system wants to know about it.
pub const PROGRAM: &str = if cfg!(target_os = "macos") { "Nova.app" } else { "nova" };
const INSIDE: &str = "Contents/MacOS/Nova";

/// It is done in two seconds here.
pub fn behind(_: &mut Command) {}

/// The file that runs.
pub fn exe(program: &Path) -> PathBuf {
    if program.extension().is_some_and(|e| e == "app") { program.join(INSIDE) } else { program.into() }
}

/// The program that a running file belongs to.
pub fn program(exe: &Path) -> PathBuf {
    let app = exe.ancestors().nth(3).filter(|app| app.extension().is_some_and(|e| e == "app"));
    app.unwrap_or(exe).into()
}

/// What an app tells the system under this name.
fn says(about: &Path, key: &str) -> Option<String> {
    let about = fs::read_to_string(about).ok()?;
    let after = about.split_once(&format!("<key>{key}</key>"))?.1.trim_start();
    Some(after.strip_prefix("<string>")?.split_once("</string>")?.0.into())
}

/// What its app tells the system. Nothing for one that is no app.
pub fn made(exe: &Path) -> Option<Made> {
    let about = exe.parent()?.with_file_name("Info.plist");
    let made = says(&about, "CFBundleVersion")?.split('.').map(|it| it.parse().ok()).collect::<Option<_>>()?;
    Some((says(&about, "CFBundleShortVersionString")?.parse().ok()?, made))
}

/// A Nova as people get it, and not another program of that name.
pub fn ours(program: &Path) -> bool {
    says(&program.join("Contents/Info.plist"), "CFBundleIdentifier").is_some_and(|it| it == "app.trysequence.nova")
}

/// On a Mac what was fetched is the packed folder.
pub fn unpack(file: &Path) -> io::Result<PathBuf> {
    if cfg!(not(target_os = "macos")) {
        return Ok(file.into());
    }
    let to = file.with_extension("open");
    remove(&to)?;
    let said = nova_first::output(Command::new("/usr/bin/ditto").arg("-xk").arg(file).arg(&to))?;
    if !said.status.success() {
        // Half of it would take the last room there is.
        remove(&to)?;
        return Err(wrong(&said.stderr, "it could not be unpacked"));
    }
    Ok(to.join(PROGRAM))
}

/// What the system's program says of it. A disk that is full is the one thing that a person can mend.
fn wrong(said: &[u8], else_: &'static str) -> io::Error {
    if String::from_utf8_lossy(said).contains("No space left") {
        io::ErrorKind::StorageFull.into()
    } else {
        io::Error::other(else_)
    }
}

/// Whole or not at all: a copy beside it first, then its name in one step.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        return same(from, to);
    }
    let part = to.with_extension("part");
    taken(fs::File::open(from)?, &part)?;
    moves(&part, to).inspect_err(|_| _ = remove(&part))
}

/// A program that Nova itself fetched or made goes to its place. A Mac's is copied: its system shares the space of the two.
pub fn moves(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        return same(from, to);
    }
    // The right to run first. The power can go right behind its name, and then nobody would mend it.
    fs::set_permissions(from, fs::Permissions::from_mode(0o755))?;
    fs::File::open(from)?.sync_all()?;
    patient(|| fs::rename(from, to))
}

/// Whether a file is one that runs.
pub fn runs(it: &fs::Metadata) -> bool {
    it.permissions().mode() & 0o111 != 0
}

/// How many bytes this person may still write to the disk that has this folder.
pub fn room(folder: &Path) -> Option<u64> {
    let it = rustix::fs::statvfs(folder).ok()?;
    Some(it.f_bavail.saturating_mul(it.f_frsize))
}

/// Makes `to` the same program. A folder cannot take the place of another one in one step, so the old one steps aside
/// first; what it was is written down before (`door` in `now`), and the next start does it again.
pub fn same(program: &Path, to: &Path) -> io::Result<()> {
    if !program.is_dir() {
        return copy(program, to);
    }
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let (part, old) = (to.with_extension("part"), to.with_extension("old"));
    remove(&part)?;
    remove(&old)?;
    // The system's own copy: shares the space on disk, and keeps the signature whole.
    let copy = |how: &str| nova_first::output(Command::new("/bin/cp").arg(how).arg(program).arg(&part));
    if !copy("-Rc")?.status.success() {
        remove(&part)?;
        let said = copy("-R")?;
        if !said.status.success() {
            // Half of it would take the last room there is.
            remove(&part)?;
            return Err(wrong(&said.stderr, "it could not be copied"));
        }
    }
    // Came from the internet: the person has just allowed it, and the system need not ask again.
    let _ = nova_first::status(Command::new("/usr/bin/xattr").args(["-dr", "com.apple.quarantine"]).arg(&part));
    if to.exists() {
        fs::rename(to, &old)?;
    }
    fs::rename(&part, to)?;
    remove(&old)
}

pub fn remove(program: &Path) -> io::Result<()> {
    let gone = if program.is_dir() { fs::remove_dir_all(program) } else { fs::remove_file(program) };
    gone.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

pub fn known_as(_: &Places) {}

/// The system and its version, as one tells it to who looks for a fault: "macOS 26.6".
pub fn runs_on() -> String {
    if !cfg!(target_os = "macos") {
        return "Linux".into();
    }
    let all = fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
    let after = all.split_once("<key>ProductVersion</key>").and_then(|it| it.1.split_once("<string>"));
    let version = after.and_then(|it| it.1.split_once("</string>")).map_or("", |it| it.0);
    format!("macOS {version}").trim_end().to_owned()
}

/// Under this name the shell finds the door on Linux. One that is not ours stays as it is.
fn name(places: &Places) -> PathBuf {
    places.shortcuts.join(PROGRAM)
}

/// The system finds what lies in the Applications folder of a Mac by itself, with its links.
pub fn place(places: &Places, door: &Path, _: Version, _: bool) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        return Ok(());
    }
    fs::create_dir_all(&places.shortcuts)?;
    let made = std::os::unix::fs::symlink(door, name(places));
    made.or_else(|e| if e.kind() == io::ErrorKind::AlreadyExists { Ok(()) } else { Err(e) })
}

pub fn displace(places: &Places, door: &Path) -> io::Result<()> {
    let name = name(places);
    if cfg!(target_os = "macos") || fs::read_link(&name).ok().as_deref() != Some(door) {
        return Ok(());
    }
    fs::remove_file(name)
}

/// Every other program that runs from this folder: its number and its file. A small Linux has no `ps`, so its own list
/// is read. A file that was replaced since has a word behind its name there.
#[cfg(target_os = "linux")]
pub fn running(root: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(root) = fs::canonicalize(root) else { return vec![] };
    let all = fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|it| {
        let process = it.file_name().to_str()?.parse().ok()?;
        Some((process, fs::read_link(it.path().join("exe")).ok()?))
    });
    all.filter(|(process, exe)| *process != std::process::id() && exe.starts_with(&root)).collect()
}

/// Every other program that runs from this folder: its number and its file.
#[cfg(not(target_os = "linux"))]
pub fn running(root: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(root) = fs::canonicalize(root) else { return vec![] };
    let Ok(list) = nova_first::output(Command::new("/bin/ps").args(["-axo", "pid=,comm="])) else { return vec![] };
    let list = String::from_utf8_lossy(&list.stdout).into_owned();
    let all = list.lines().filter_map(|line| {
        let (process, exe) = line.trim_start().split_once(' ')?;
        Some((process.parse().ok()?, fs::canonicalize(exe.trim()).ok()?))
    });
    all.filter(|(process, exe)| *process != std::process::id() && exe.starts_with(&root)).collect()
}

/// Asks them to end, and ends what is still there after `patience`.
pub fn end(root: &Path, patience: Duration) {
    let tell = |how: Signal| {
        for process in running(root).into_iter().filter_map(|it| Pid::from_raw(i32::try_from(it.0).ok()?)) {
            let _ = kill_process(process, how);
        }
    };
    tell(Signal::TERM);
    let until = std::time::Instant::now() + patience;
    while !running(root).is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    tell(Signal::KILL);
}

pub const GOES: &str = "Nova.gone";

/// Here a program can take its own file away while it runs.
pub fn last(door: &Path, root: &Path) -> io::Result<()> {
    patient(|| remove(door))?;
    fs::remove_dir(root)
}

/// The power can go in any moment, and what has its name counts as whole.
#[test]
fn a_program_has_its_right_to_run_before_it_has_its_name() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("from"), folder.path().join("to"));
    fs::write(&from, "program").unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|all| {
        let looks = all.spawn(|| {
            let mut wrong = 0;
            while !done.load(Ordering::Relaxed) {
                wrong += u32::from(fs::metadata(&to).is_ok_and(|it| it.permissions().mode() & 0o111 == 0));
            }
            wrong
        });
        for _ in 0..500 {
            copy(&from, &to).unwrap();
        }
        done.store(true, Ordering::Relaxed);
        assert_eq!(looks.join().unwrap(), 0, "it lay there and nobody could start it");
    });
}

/// The disk is full in the middle of it, most of all.
#[test]
fn a_copy_that_does_not_work_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("a/Nova.app"), folder.path().join("b/Nova.app"));
    fs::create_dir_all(from.join("Contents")).unwrap();
    fs::write(from.join("Contents/one"), "one").unwrap();
    fs::write(from.join("Contents/two"), "two").unwrap();
    fs::set_permissions(from.join("Contents/two"), fs::Permissions::from_mode(0o000)).unwrap();
    same(&from, &to).unwrap_err();
    assert_eq!(fs::read_dir(folder.path().join("b")).unwrap().count(), 0);
}

/// The words of `ditto` and `cp`. Everything else that hinders them nobody can name.
#[test]
fn a_disk_that_is_full_is_told_from_all_else() {
    let kind = |said: &[u8]| wrong(said, "it could not be unpacked").kind();
    assert_eq!(kind(b"ditto: Nova.app/Contents/MacOS/nova: No space left on device\n"), io::ErrorKind::StorageFull);
    assert_eq!(kind(b"ditto: Couldn't read PKZip signature\n"), io::ErrorKind::Other);
}
