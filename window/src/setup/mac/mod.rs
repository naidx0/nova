//! On a Mac people have Nova as an app that lies where they put it, and more than one of them. A newer one that is opened
//! takes the place of the older one that is open, and an older one makes way for the newest that ever showed a window here.
//!
//! Before the older one is asked to go the newer one has shown that it can read the work. Then it opens beside this program,
//! which looks whether its window comes, and else opens the one before again. See `docs/plans/install.md`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use nova_setup::{Made, OLDER, Only, made};

use super::one::{One, Place};

/// So long a new one may take for its window. On a busy computer that has no shaders yet a good one took over ten seconds.
const SHOWS: Duration = Duration::from_secs(30);
/// So long the older one may take to keep everything and go.
const LEAVES: Duration = Duration::from_secs(10);
/// What somebody has just typed there is on the disk after a second.
const KEEPS: Duration = Duration::from_millis(1500);
const LOOK: Duration = Duration::from_millis(20);
const BEFORE: &str = "The newer Nova did not open, so this is the one from before.";
const STAYS: &str = "The Nova that is open does not close, so the newer one could not take its place.";

/// The folder of work of this window, and what it is when that is known.
static HERE: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// The program that showed its window here last. The newest one, because no older one takes its place.
fn newest(data: &Path) -> PathBuf {
    data.join("newest")
}

fn said(data: &Path) -> PathBuf {
    data.join("said")
}

/// The window was drawn for the first time.
pub fn shown() {
    if let Some((data, me)) = HERE.get() {
        let part = data.join("newest.part");
        let done =
            std::fs::write(&part, me.as_os_str().as_encoded_bytes()).and_then(|()| std::fs::rename(part, newest(data)));
        done.unwrap_or_else(|why| eprintln!("{why}"));
    }
}

/// Words for the person from a Nova that was opened and is not this one.
pub fn words() -> Option<String> {
    let file = said(&HERE.get()?.0);
    let words = std::fs::read_to_string(&file).ok()?;
    std::fs::remove_file(file).ok()?;
    Some(words)
}

fn leave(data: &Path, words: &str) {
    let _ = std::fs::write(said(data), words);
}

/// The window that is open says what was left for it. One from before 25 December cannot, and then the system does.
fn heard(data: &Path, words: &str) {
    let until = Instant::now() + LEAVES;
    while said(data).exists() {
        if Instant::now() > until {
            let _ = std::fs::remove_file(said(data));
            return super::trouble(words);
        }
        sleep(LOOK);
    }
}

/// True when this program shows the window. Else how it ends.
pub fn begin(data: &Path, args: &[String]) -> Option<ExitCode> {
    begin_as(data, args, std::env::current_exe().and_then(std::fs::canonicalize).ok())
}

fn begin_as(data: &Path, args: &[String], me: Option<PathBuf>) -> Option<ExitCode> {
    let one = One::of(data, args);
    let mine = me.as_deref().and_then(made);
    let (began, mut asked, mut words) = (Instant::now(), None::<(u32, PathBuf, Instant)>, None::<String>);
    loop {
        match one.place(|pid| {
            let (program, its) = program(pid)?;
            if words.is_none() && Some(&its) > mine.as_ref() && mine.is_some() {
                words = Some(OLDER.into());
            } else if asked.as_ref().is_some_and(|(_, _, at)| at.elapsed() > LEAVES) {
                words = Some(STAYS.into());
            }
            if let Some(words) = &words {
                leave(data, words);
            }
            (words.is_none() && Some(&its) < mine.as_ref()).then_some((pid, program))
        }) {
            Place::Mine => break,
            Place::Told => {
                words.iter().for_each(|words| heard(data, words));
                return Some(ExitCode::SUCCESS);
            }
            Place::Not((pid, program)) => {
                if asked.as_ref().is_none_or(|(it, _, _)| *it != pid) {
                    if let Err(why) = me.as_deref().map_or(Ok(()), |me| could(me, data)) {
                        words = Some(format!("The newer Nova cannot open your work, so this one stays. {why}"));
                        continue;
                    }
                    sleep(KEEPS.saturating_sub(began.elapsed()));
                    // As Cmd+Q does.
                    nova_windows::quits(pid);
                    asked = Some((pid, program, Instant::now()));
                }
                sleep(LOOK);
            }
        }
    }
    let (Some(me), Some(mine)) = (me, mine) else { return None };
    // The older one made way for this one, or this one makes way for a newer that is not open now.
    let next = if let Some((_, before, _)) = asked {
        Some((me.clone(), Some(before)))
    } else {
        let it = std::fs::read_to_string(newest(data)).ok().map(PathBuf::from);
        it.filter(|it| made(it).is_some_and(|it| it > mine) && !in_trash(it)).map(|it| (it, None))
    };
    if let Some((program, before)) = next {
        super::leaves();
        if before.is_none() {
            leave(data, OLDER);
        }
        // One that ended may have had bad luck. One that never came would only take as long again.
        if opens(&program, data, args).or_else(|| opens(&program, data, args)) == Some(true) {
            return Some(ExitCode::SUCCESS);
        }
        if let Some(before) = before {
            leave(data, BEFORE);
            match start(&before, args) {
                Ok(_) => heard(data, BEFORE),
                Err(why) => super::trouble(&format!("{BEFORE} {why}")),
            }
            return Some(ExitCode::SUCCESS);
        }
        // This one is the one from before.
        if !one.claim() {
            return Some(ExitCode::SUCCESS);
        }
        leave(data, BEFORE);
    }
    // A walk brings one that does not work, and says so beside the program.
    let ill = |how: &str| cfg!(feature = "harness") && me.with_file_name(how).exists();
    if ill("ends") {
        return Some(ExitCode::FAILURE);
    }
    if ill("no-window") {
        sleep(Duration::from_secs(3600));
    }
    let _ = HERE.set((data.to_owned(), me));
    None
}

fn in_trash(program: &Path) -> bool {
    program.iter().any(|it| it == ".Trash" || it == ".Trashes")
}

/// What runs there.
fn program(pid: u32) -> Option<(PathBuf, Made)> {
    let said = nova_first::output(Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "comm="])).ok()?;
    let program = std::fs::canonicalize(String::from_utf8(said.stdout).ok()?.trim()).ok()?;
    let made = made(&program)?;
    Some((program, made))
}

/// Whether it can read the work.
fn could(me: &Path, data: &Path) -> Result<(), String> {
    let looked = nova_first::output(Command::new(me).arg("host").arg(data).arg(nova_host::CHECK));
    let looked = looked.map_err(|e| e.to_string())?;
    if !looked.status.success() {
        let why = String::from_utf8_lossy(&looked.stderr);
        return Err(why.lines().last().unwrap_or_default().into());
    }
    Ok(())
}

fn start(program: &Path, args: &[String]) -> std::io::Result<Child> {
    let mut run = Command::new(program);
    run.args(args).stdin(Stdio::null()).stdout(Stdio::null());
    nova_first::alone(|| nova_first::lean(&mut run).spawn())
}

/// Opens it, and is true when somebody has a window then, and false when none came in time. Nothing when it ended before.
fn opens(program: &Path, data: &Path, args: &[String]) -> Option<bool> {
    let shown = newest(data);
    let _ = std::fs::remove_file(&shown);
    let Ok(mut it) = start(program, args) else { return None };
    let until = Instant::now() + SHOWS;
    loop {
        if std::fs::read_to_string(&shown).is_ok_and(|it| Path::new(&it) == program) {
            return Some(true);
        }
        match it.try_wait() {
            // It told another one that somebody wants to see it, or was closed at once.
            Ok(Some(how)) => return how.success().then_some(true),
            _ if Instant::now() > until => {
                let _ = it.kill().and_then(|()| it.wait());
                return Some(false);
            }
            _ => sleep(LOOK),
        }
    }
}

/// Whoever throws Nova away wants no part of it to work on: its engine ends as if the Mac was turned off, and takes along the
/// versions that nobody would find. The work stays.
pub fn goes_with_the_app(folder: &Path) {
    let (folder, me) = (folder.to_owned(), std::env::current_exe().and_then(std::fs::canonicalize).unwrap_or_default());
    // Asked each time: the person may have put it somewhere else.
    let gone = move || {
        let home = nova_setup::Places::here().filter(|it| it.data == folder).map(nova_setup::Home::new)?;
        let ours =
            std::fs::canonicalize(&home.places.root).is_ok_and(|root| me.starts_with(root)) && home.is_thrown_away();
        (ours && std::fs::File::open(folder.join("window.lock")).is_ok_and(|it| it.try_lock().is_ok())).then_some(home)
    };
    std::thread::spawn(move || {
        // An update takes it from its place for a moment, too.
        let mut times = 0;
        loop {
            sleep(Duration::from_secs(10));
            let home = gone();
            times = if home.is_some() { times + 1 } else { 0 };
            if let Some(home) = home.filter(|_| times == 3) {
                match home.clears(super::off::keys) {
                    Ok(true) => super::off::leave_only_work(),
                    Ok(false) => {
                        times = 0;
                        continue;
                    }
                    Err(why) => eprintln!("{why}"),
                }
                break;
            }
        }
        std::process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::UnixListener;

    use super::*;

    fn app(root: &Path, name: &str, version: &str, build: &str, script: &str) -> PathBuf {
        let contents = root.join(format!("{name}.app/Contents"));
        let exe = contents.join("MacOS/Nova");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        let plist = format!(
            "<plist><dict><key>CFBundleShortVersionString</key><string>{version}</string>\
             <key>CFBundleVersion</key><string>{build}</string></dict></plist>"
        );
        std::fs::write(contents.join("Info.plist"), plist).unwrap();
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::canonicalize(exe).unwrap()
    }

    fn socket_path(root: &Path, id: &str) -> PathBuf {
        let uid = std::fs::metadata(root).unwrap().uid();
        let clean: PathBuf = std::env::temp_dir().components().collect();
        let meta = std::fs::symlink_metadata(&clean).unwrap();
        let dir = if meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0 {
            clean
        } else {
            let own = clean.join(format!("stencil-instance-{uid}"));
            let _ = std::fs::create_dir(&own);
            std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o700)).unwrap();
            own
        };
        dir.join(format!("{id}.instance.v2.sock"))
    }

    /// If another Nova claims the window while an older one is trying to open a newer one that fails,
    /// the older one must hand over and exit instead of opening a second window.
    #[test]
    fn an_older_one_exits_when_another_window_claims_the_place_while_the_newer_fails() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let (tried, claimed) = (data.join("tried"), data.join("claimed"));
        let old = app(root.path(), "Old", "0.1.0", "1", "#!/bin/sh\nexit 0\n");
        let new = app(
            root.path(),
            "New",
            "0.2.0",
            "2",
            &format!(
                "#!/bin/sh\n: > '{}'\nwhile [ ! -f '{}' ]; do sleep 0.02; done\nexit 1\n",
                tried.display(),
                claimed.display()
            ),
        );
        std::fs::write(newest(&data), new.as_os_str().as_encoded_bytes()).unwrap();
        let sock = socket_path(root.path(), &One::of(&data, &[]).id(0));
        let _ = std::fs::remove_file(&sock);

        let (data_t, tried_t, claimed_t, sock_t) = (data.clone(), tried.clone(), claimed.clone(), sock.clone());
        let other = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !tried_t.exists() {
                assert!(Instant::now() < deadline, "newer app was never started");
                sleep(Duration::from_millis(10));
            }
            let open =
                |name: &str| File::options().write(true).create(true).truncate(false).open(data_t.join(name)).unwrap();
            let (win, hears) = (open("window.lock"), open("hears.lock"));
            win.lock().unwrap();
            hears.lock().unwrap();
            let listener = UnixListener::bind(&sock_t).unwrap();
            std::fs::write(data_t.join("hears"), format!("0 {}", std::process::id())).unwrap();
            std::fs::write(&claimed_t, "").unwrap();
            let (mut peer, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let _ = peer.read_to_end(&mut buf);
            let _ = peer.write_all(&[1]);
            drop(peer);
            (win, hears, listener)
        });

        let result = begin_as(&data, &[], Some(old));
        let _held = other.join().unwrap();
        let _ = std::fs::remove_file(&sock);
        super::super::leaves();
        assert_eq!(
            format!("{result:?}"),
            format!("{:?}", Some(ExitCode::SUCCESS)),
            "must not open a second window when another one claimed the place"
        );
    }
}
