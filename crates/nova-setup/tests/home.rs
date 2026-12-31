//! A stand-in for the program goes the whole way: opened from a folder, installed, replaced, going back, taken off. All
//! in a folder and a branch of the registry of its own, which are gone afterwards, also when a test fails.

#![allow(clippy::unwrap_used)]

mod made;

use made::inside;
use nova_setup::{Counts, Home, Places, Trial};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::TempDir;

struct Try {
    folder: PathBuf,
    home: Home,
    children: Vec<Child>,
    /// Whatever is started is in its group, also what that starts in turn. It does nothing, and goes last.
    #[cfg(unix)]
    first: Child,
    _temp: TempDir,
}

impl Try {
    fn new() -> Self {
        let temp = tempfile::Builder::new().prefix("nova").tempdir().unwrap();
        // The registry branch is called after this name, so it is new each time.
        let folder = temp.path().join(temp.path().file_name().unwrap());
        fs::create_dir_all(folder.join("Downloads")).unwrap();
        let home = Home::new(Places::in_folder(folder.clone()));
        Self {
            folder,
            home,
            children: vec![],
            #[cfg(unix)]
            first: first(),
            _temp: temp,
        }
    }

    /// Everything that was started here ends, also what that started in turn.
    fn ends(&mut self) {
        #[cfg(unix)]
        {
            let _ = Command::new("/bin/kill").args(["-9", "--", &format!("-{}", self.first.id())]).status();
            let _ = self.first.wait();
        }
        #[cfg(windows)]
        system::end(&self.folder);
    }

    /// A file that somebody downloaded: `0.2.0`, or `0.2.0 ends` for one that does not work.
    fn file(&self, says: &str) -> PathBuf {
        let mut bytes = fs::read(env!("CARGO_BIN_EXE_little-nova")).unwrap();
        bytes.extend(Trial::note(says));
        made::program(&self.folder.join("Downloads"), &format!("Nova {says}"), &bytes)
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(inside(program));
        command.env("NOVA_SETUP_TRY", &self.folder).env("NOVA_SETUP_SHOWS", "1500");
        #[cfg(unix)]
        command.process_group(self.first.id() as i32);
        command
    }

    fn open(&mut self, program: &Path) {
        let child = self.command(program).spawn().unwrap();
        self.children.push(child);
    }

    fn log(&self) -> String {
        fs::read_to_string(self.folder.join("log")).unwrap_or_default()
    }

    fn wait(&self, what: &str, is: impl Fn(&Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !is(self) {
            assert!(Instant::now() < until, "{what} did not happen: {}\n{:?}", self.log(), self.home.now());
            sleep(Duration::from_millis(10));
        }
    }

    fn hears(&self, line: &str) {
        self.wait(line, |t| t.log().lines().any(|l| l == line));
    }

    fn close(&self) {
        fs::write(self.folder.join("close"), "").unwrap();
        self.wait("closing", |t| t.folder.join("closed").exists());
        fs::remove_file(self.folder.join("close")).unwrap();
        fs::remove_file(self.folder.join("closed")).unwrap();
    }

    fn counts(&self) -> String {
        self.home.now().unwrap().now.unwrap().version.to_string()
    }

    fn versions(&self) -> usize {
        fs::read_dir(self.home.places.root.join("versions")).map_or(0, |all| all.count())
    }
}

impl Drop for Try {
    fn drop(&mut self) {
        let _ = fs::write(self.folder.join("close"), "");
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.ends();
        #[cfg(windows)]
        system::forget(&self.home.places);
    }
}

#[cfg(unix)]
fn first() -> Child {
    Command::new("/bin/cat").stdin(std::process::Stdio::piped()).process_group(0).spawn().unwrap()
}

/// What the system itself says, asked past the crate.
mod system {
    use super::*;

    #[cfg(windows)]
    pub fn powershell(words: &str) -> String {
        let out = Command::new("powershell").args(["-NoProfile", "-Command", words]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Everything that runs from this folder ends.
    #[cfg(windows)]
    pub fn end(root: &Path) {
        powershell(&format!(
            "Get-CimInstance Win32_Process -Filter \"ExecutablePath like '{}%'\" | ForEach-Object {{ Stop-Process -Force $_.ProcessId }}",
            root.display().to_string().replace('\\', r"\\")
        ));
    }

    #[cfg(windows)]
    pub fn forget(places: &Places) {
        assert!(places.branch.starts_with(r"Software\nova-setup-try-"));
        let _ = Command::new("reg")
            .args(["delete", &format!(r"HKCU\{}", places.branch.trim_end_matches('\\')), "/f"])
            .output();
    }

    #[cfg(windows)]
    pub fn registry(places: &Places, key: &str, name: &str) -> String {
        powershell(&format!(
            "(Get-ItemProperty -LiteralPath 'HKCU:\\{}{key}' -ErrorAction SilentlyContinue).'{name}'",
            places.branch
        ))
    }

    #[cfg(windows)]
    pub fn target(link: &Path) -> String {
        powershell(&format!("(New-Object -ComObject WScript.Shell).CreateShortcut('{}').TargetPath", link.display()))
    }

    #[cfg(windows)]
    pub fn shortcut(link: &Path, to: &str) {
        powershell(&format!(
            "$l = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath = '{to}'; $l.Save()",
            link.display()
        ));
    }
}

#[cfg(windows)]
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\app.trysequence.nova";
#[cfg(windows)]
const LINK: &str = r"Software\Classes\nova\shell\open\command";

#[test]
fn opening_a_file_brings_nova_and_opening_it_again_changes_nothing() {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    let door = t.home.door();
    assert!(inside(&door).is_file());
    let version = fs::read_dir(t.home.places.root.join("versions")).unwrap().next().unwrap().unwrap().path();
    let licence = fs::read_to_string(version.join("Geist-OFL.txt")).unwrap();
    assert!(licence.contains("The Geist Project Authors") && licence.contains("SIL OPEN FONT LICENSE"));
    let licence = fs::read_to_string(version.join("Excalifont-OFL.txt")).unwrap();
    assert!(licence.contains("Excalidraw") && licence.contains("SIL OPEN FONT LICENSE"));
    #[cfg(windows)]
    {
        let places = &t.home.places;
        assert_eq!(system::target(&places.shortcuts.join("Nova.lnk")), door.display().to_string());
        assert_eq!(system::registry(places, ENTRY, "DisplayName"), "Nova");
        assert_eq!(system::registry(places, ENTRY, "DisplayVersion"), "0.1");
        assert_eq!(system::registry(places, ENTRY, "UninstallString"), format!("\"{}\" off", door.display()));
        assert_eq!(system::registry(places, LINK, "(default)"), format!("\"{}\" \"%1\"", door.display()));
    }
    // What was opened is not needed any more, and nothing holds on to it.
    fs::remove_dir_all(t.folder.join("Downloads")).unwrap();
    t.close();

    fs::create_dir_all(t.folder.join("Downloads")).unwrap();
    let before = t.home.now().unwrap();
    let again = t.file("0.1.0");
    t.open(&again);
    t.wait("a second window", |t| t.log().matches("settled 0.1").count() == 2);
    assert_eq!((t.home.now().unwrap(), t.versions()), (before, 1));
    t.close();

    // From the Start menu: the door itself is the window.
    let path = t.home.door();
    t.open(&path);
    t.wait("a third window", |t| t.log().matches("settled 0.1").count() == 3);
    assert!(t.children.last_mut().unwrap().try_wait().unwrap().is_none(), "the door is the window");
}

/// The system tells the program that somebody opened, by its description. That one only starts the version that counts.
#[cfg(target_os = "macos")]
#[test]
fn a_window_that_nova_starts_packs_its_memory_as_one_that_the_system_starts() {
    let mut t = Try::new();
    for (nth, says) in ["0.1.0", "0.2.0"].into_iter().enumerate() {
        let file = t.file(says);
        t.open(&file);
        t.wait("a window", |t| t.log().matches("settled ").count() > nth);
    }
    let log = t.log();
    let said: Vec<_> = log.lines().filter(|it| it.starts_with("lean ")).collect();
    assert_eq!(said, [r#"lean Some("1")"#; 2], "{log}");
}

#[test]
fn a_newer_file_takes_over_while_the_window_is_open_and_an_older_one_says_so() {
    let mut t = Try::new();
    let (first, second) = (t.file("0.1.0"), t.file("0.2.0"));
    t.open(&first);
    t.hears("settled 0.1");
    t.close();
    // The window is the door this time, which cannot be written over while it runs.
    let door = t.home.door();
    t.open(&door);
    t.wait("the door", |t| t.log().matches("settled 0.1").count() == 2);
    t.open(&second);
    t.hears("changes 0.1");
    t.hears("settled 0.2");
    // One of the two says that it is opening, and never both.
    assert_eq!(t.log().matches("watched ").count(), 1, "{}", t.log());
    assert!(t.log().contains("watched 0.2"));
    assert_eq!(fs::read(inside(&door)).unwrap(), fs::read(inside(&second)).unwrap(), "the door is the new one");
    #[cfg(windows)]
    assert_eq!(system::registry(&t.home.places, ENTRY, "DisplayVersion"), "0.2");
    assert_eq!(t.home.now().unwrap().before.unwrap().version.to_string(), "0.1", "and there is a way back");
    t.close();

    t.open(&first);
    t.hears("said The file you opened is Nova 0.1. This is 0.2, which is newer, so it stays.");
    assert_eq!(t.counts(), "0.2");
    t.close();

    // Two back is one too many to keep.
    let third = t.file("0.3.0");
    t.open(&third);
    t.hears("settled 0.3");
    assert_eq!(t.versions(), 2);
}

/// The first picture can get ready beside the copy. Setup used to ask again and wait before opening an update.
#[test]
fn nobody_waits_for_what_the_window_makes_by_itself() {
    let mut t = Try::new();
    for version in ["0.1.0", "0.2.0"] {
        let file = t.file(version);
        t.open(&file);
        t.hears(&format!("settled {}", &version[..3]));
        let program = t.home.program(t.home.now().unwrap().now.unwrap());
        assert!(!inside(&program).with_extension("ready").exists(), "{version}: another program ran before the window");
    }
    assert!(!t.log().contains("did not open"), "{}", t.log());
}

/// An app of version 0.1.0 as `tools/pack.py` makes it, below the folder of a try.
#[cfg(target_os = "macos")]
fn app(t: &Try, at: &str, made: &str) -> PathBuf {
    let (from, to) = (t.file("0.1.0"), t.folder.join(at));
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    let _ = fs::remove_dir_all(&to);
    fs::rename(from, &to).unwrap();
    // Else all of them have the same bytes.
    let mut program = fs::OpenOptions::new().append(true).open(inside(&to)).unwrap();
    std::io::Write::write_all(
        &mut program,
        format!("{made}{}", String::from_utf8(Trial::note("0.1.0")).unwrap()).as_bytes(),
    )
    .unwrap();
    let about = format!(
        "<key>CFBundleIdentifier</key><string>app.trysequence.nova</string><key>CFBundleShortVersionString</key>\n<string>0.1.0</string><key>CFBundleVersion</key><string>{made}</string>"
    );
    fs::write(to.join("Contents/Info.plist"), about).unwrap();
    to
}

/// Whoever drags Nova into the Applications folder has one Nova, and it is that one, also in the Dock.
#[cfg(target_os = "macos")]
#[test]
fn where_the_person_put_it_is_the_only_one() {
    let mut t = Try::new();
    let made = |program: &Path| nova_setup::made(&inside(program)).unwrap().1;
    let mine = app(&t, "Everybody/Nova.app", "261225.0657");
    t.open(&mine);
    t.hears("settled 0.1");
    assert!(t.children.last_mut().unwrap().try_wait().unwrap().is_none(), "what was opened is the window");
    assert!(!t.folder.join("Applications/Nova.app").exists(), "a second one stands beside it");
    t.close();

    // They put a newer one in its place, as the Finder does.
    app(&t, "Everybody/Nova.app", "261225.1002");
    t.open(&mine);
    t.wait("the newer one", |t| t.log().matches("settled 0.1").count() == 2);
    let counts = |t: &Try| made(&t.home.program(t.home.now().unwrap().now.unwrap()));
    assert_eq!((counts(&t), made(&mine)), (vec![261225, 1002], vec![261225, 1002]), "it is the one that counts");
    t.close();

    app(&t, "Everybody/Nova.app", "261225.0657");
    t.open(&mine);
    t.hears(&format!("said {}", nova_setup::OLDER));
    t.wait("its end", |t| t.log().matches("settled 0.1").count() == 3);
    assert_eq!((counts(&t), made(&mine)), (vec![261225, 1002], vec![261225, 1002]));
}

#[cfg(target_os = "macos")]
#[test]
fn who_drags_it_after_opening_it_still_has_one() {
    let mut t = Try::new();
    let first = app(&t, "Downloads/first.app", "261225.0657");
    t.open(&first);
    t.hears("settled 0.1");
    let ours = t.folder.join("Applications/Nova.app");
    assert!(ours.exists());
    t.close();
    let mine = app(&t, "Everybody/Nova.app", "261225.0657");
    t.open(&mine);
    t.wait("a second window", |t| t.log().matches("settled 0.1").count() == 2);
    assert!(!ours.exists() && mine.exists());
    t.close();
    // And one of that name that is not ours is nobody's to take.
    fs::create_dir_all(ours.join("Contents")).unwrap();
    fs::write(ours.join("Contents/Info.plist"), "<key>CFBundleIdentifier</key><string>theirs</string>").unwrap();
    t.open(&mine);
    t.wait("a third window", |t| t.log().matches("settled 0.1").count() == 3);
    assert!(ours.exists());
}

#[cfg(target_os = "macos")]
#[test]
fn it_knows_when_it_lies_in_the_trash() {
    let mut t = Try::new();
    assert!(!t.home.is_thrown_away(), "it was never here");
    let mine = app(&t, "Everybody/Nova.app", "261225.0657");
    t.home = Home::new(Places::in_folder(t.folder.clone()));
    t.open(&mine);
    t.hears("settled 0.1");
    assert!(!t.home.is_thrown_away());
    assert!(!t.home.clears(|_| Ok(())).unwrap() && t.home.program(t.home.now().unwrap().now.unwrap()).exists());
    t.close();
    fs::rename(&mine, t.folder.join("Trash.app")).unwrap();
    fs::create_dir_all(&t.home.places.data).unwrap();
    assert!(t.home.is_thrown_away());
    // Its versions lie where nobody finds them.
    assert!(t.home.clears(|_| Ok(())).unwrap());
    assert!(!t.home.places.root.exists());
    assert!(t.home.places.data.exists());
}

/// As every build before the first release is: the number stands still, and only the app says when it was made.
#[cfg(target_os = "macos")]
#[test]
fn of_two_with_the_same_version_the_one_made_later_stays() {
    let mut t = Try::new();
    let (older, newer) = (app(&t, "Downloads/older.app", "261225.0657"), app(&t, "Downloads/newer.app", "261225.1002"));
    let which = |t: &Try| nova_setup::made(&inside(&t.home.program(t.home.now().unwrap().now.unwrap()))).unwrap().1;
    t.open(&older);
    t.hears("settled 0.1");
    t.open(&newer);
    t.wait("the newer one", |t| t.log().matches("settled 0.1").count() == 2);
    assert_eq!(which(&t), [261225, 1002]);
    t.open(&older);
    t.wait("the older one to end", |t| fs::read_to_string(t.home.places.root.join("said")).is_ok());
    assert_eq!((which(&t), t.home.said().unwrap()), (vec![261225, 1002], nova_setup::OLDER.into()));
}

#[test]
fn a_new_one_that_ends_or_shows_no_window_twice_makes_room_for_the_one_before() {
    for (wrong, tries) in [("0.2.0 ends", 1), ("0.2.0 no-window", 2)] {
        let mut t = Try::new();
        let (first, second) = (t.file("0.1.0"), t.file(wrong));
        t.open(&first);
        t.hears("settled 0.1");
        t.open(&second);
        t.hears("changes 0.1");
        t.hears("said Nova 0.2 did not open, so this is 0.1 again.");
        assert_eq!(t.log().matches("tries 0.2").count(), tries, "{wrong}");
        assert_eq!(t.counts(), "0.1");
        assert_eq!(t.home.now().unwrap().bad.unwrap().version.to_string(), "0.2");
        t.close();
        let door = t.home.door();
        t.open(&door);
        t.wait("the old one", |t| t.log().matches("window 0.1").count() == 3);
    }
}

/// Only Windows has a shortcut that could stay behind.
#[cfg(windows)]
#[test]
fn the_first_one_that_does_not_work_leaves_no_trace_outside_its_folder() {
    let mut t = Try::new();
    let file = t.file("0.1.0 ends");
    t.open(&file);
    t.hears("tries 0.1");
    t.children[0].wait().unwrap();
    assert!(!t.home.places.shortcuts.exists());
}

#[cfg(windows)]
#[test]
fn what_belongs_to_another_program_is_left_alone() {
    let mut t = Try::new();
    let places = t.home.places.clone();
    fs::create_dir_all(&places.shortcuts).unwrap();
    let theirs = places.shortcuts.join("Nova.lnk");
    system::shortcut(&theirs, r"C:\Windows\notepad.exe");
    let command = r#""C:\Other\other.exe" "%1""#;
    let key = format!(r"HKCU\{}{LINK}", places.branch);
    let set = Command::new("reg").args(["add", &key, "/ve", "/d", command, "/f"]).output().unwrap();
    assert!(set.status.success());

    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    assert_eq!(system::target(&theirs).to_lowercase(), r"c:\windows\notepad.exe");
    let ours = places.shortcuts.join("Nova (new).lnk");
    assert_eq!(system::target(&ours), t.home.door().display().to_string());
    assert_eq!(system::registry(&places, LINK, "(default)"), command);
    t.close();

    let off = t.command(&t.home.door()).arg("off").status().unwrap();
    assert!(off.success());
    t.wait("the folder to go", |t| !t.home.places.root.exists());
    assert!(theirs.exists() && !ours.exists());
    assert_eq!(system::registry(&places, LINK, "(default)"), command);
}

#[test]
fn a_folder_of_another_program_is_not_taken() {
    let mut t = Try::new();
    let root = t.home.places.root.clone();
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("theirs.txt"), "theirs").unwrap();
    let file = t.file("0.1.0");
    t.open(&file);
    t.wait("words", |t| t.log().contains("trouble Another program lies in"));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

/// In all programs of the Mac as in the person's own: at the first open, for a new version, for one that is there, in the
/// question whether Nova was thrown away, and when it is taken off.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_program_of_the_same_name_that_is_not_ours_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let other = |t: &Try, at: &str| {
        let app = t.folder.join(at);
        let _ = fs::remove_dir_all(&app);
        fs::create_dir_all(inside(&app).parent().unwrap()).unwrap();
        fs::write(app.join("Contents/Info.plist"), "<key>CFBundleIdentifier</key><string>com.other.Nova</string>")
            .unwrap();
        fs::write(inside(&app), format!("#!/bin/sh\necho theirs ran >> '{}/log'\n", t.folder.display())).unwrap();
        fs::set_permissions(inside(&app), fs::Permissions::from_mode(0o755)).unwrap();
    };
    let whole = |t: &Try, at: &str, when: &str| {
        let theirs = fs::read_to_string(inside(&t.folder.join(at))).unwrap_or_default();
        assert!(theirs.contains("theirs ran"), "{at}, {when}: it is not theirs any more");
        assert!(!t.log().contains("theirs ran"), "{at}, {when}: it was started in place of Nova");
    };
    let fresh = |t: &Try| Home::new(Places::in_folder(t.folder.clone()));
    for (at, everybody) in [("Everybody/Nova.app", true), ("Applications/Nova.app", false)] {
        let mut t = Try::new();
        other(&t, at);
        let file = t.file("0.1.0");
        t.open(&file);
        // In their own there is no other place for it, and it says so.
        t.wait("the first open", |t| {
            t.log().contains(if everybody { "settled 0.1" } else { "trouble Another program lies in" })
        });
        whole(&t, at, "first open");
        assert!(t.folder.join("Applications/Nova.app").exists());
        assert!(!fresh(&t).is_thrown_away(), "{at}: it lies where it was put, or never was here");

        // Ours lay there, and somebody put theirs in its place.
        let mut t = Try::new();
        let ours = app(&t, if everybody { at } else { "Downloads/Nova.app" }, "261225.0657");
        t.home = fresh(&t);
        t.open(&ours);
        t.hears("settled 0.1");
        let program = t.home.program(t.home.now().unwrap().now.unwrap());
        t.close();
        other(&t, at);
        for home in [&t.home, &fresh(&t)] {
            assert!(home.is_thrown_away(), "{at}: another program counts as Nova");
        }
        // What the engine or a link still knows of opens, and settles where it may.
        t.open(&program);
        t.wait("its window", |t| t.log().matches("window 0.1").count() == 2);
        t.wait("its end", |t| {
            if everybody { t.log().matches("settled 0.1").count() == 2 } else { t.home.now().unwrap().door.is_none() }
        });
        whole(&t, at, "settle");
        assert!(!fresh(&t).is_thrown_away(), "{at}: somebody opened it again");
        t.children.pop().unwrap().kill().unwrap();

        let newer = t.file("0.2.0");
        t.open(&newer);
        t.wait("a new version", |t| {
            t.log().contains(if everybody { "settled 0.2" } else { "trouble Another program lies in" })
        });
        whole(&t, at, "a new version");
        t.children.pop().unwrap().kill().unwrap();
        t.ends();
        t.first = first();

        assert!(t.command(&program).arg("off").status().unwrap().success());
        t.wait("the folder to go", |t| !t.home.places.root.exists());
        whole(&t, at, "off");
        assert_eq!(t.folder.join("Applications/Nova.app").exists(), !everybody, "ours goes, theirs stays");
    }
}

/// Thrown away and opened out of the image once more: there is no app any more in its place, so one has to come.
#[cfg(target_os = "macos")]
#[test]
fn who_threw_it_away_can_open_the_file_again() {
    let mut t = Try::new();
    let mine = app(&t, "Everybody/Nova.app", "261225.0657");
    t.open(&mine);
    t.hears("settled 0.1");
    t.close();
    let file = t.folder.join("Downloads/Nova.app");
    fs::rename(&mine, &file).unwrap();
    t.open(&file);
    t.wait("a second window", |t| t.log().matches("settled 0.1").count() == 2);
    assert!(inside(&t.folder.join("Applications/Nova.app")).is_file(), "{}", t.log());
}

/// The computer where nobody sits: 0.1 ran well, its engine goes on without a window, and 0.2 was fetched.
fn nobody_sits_there(says: &str) -> (Try, PathBuf) {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    t.close();
    let old = t.home.program(t.home.now().unwrap().now.unwrap());
    fs::write(t.folder.join("breaks"), says).unwrap();
    let engine = t.command(&old).arg("host").spawn().unwrap();
    t.children.push(engine);
    t.hears("answers 0.1");
    waits(&t, "0.2.0");
    (t, old)
}

/// This version lies there and waits, as after it was fetched.
fn waits(t: &Try, version: &str) {
    let bytes = fs::read(inside(&t.file(version))).unwrap();
    let id = format!("{version}-00000002");
    let place = t.home.program(id.parse().unwrap());
    let made = made::program(place.parent().unwrap(), "Nova", &bytes);
    // On Linux the program there has another name than a file that one gets.
    if made != place {
        fs::rename(made, place).unwrap();
    }
    let file = t.home.places.root.join("now");
    let now = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{now}ready {id}\n")).unwrap();
}

/// The old version changes over, and nobody looks. `stop`: cut off at this step.
fn behind(t: &Try, old: &Path, stop: Option<u32>) -> bool {
    let mut run = t.command(old);
    if let Some(stop) = stop {
        run.env("NOVA_SETUP_STOP", stop.to_string());
    }
    run.arg("behind").status().unwrap().success()
}

fn windows(t: &Try) -> usize {
    t.log().lines().filter(|it| it.starts_with("window ")).count()
}

/// Which engine answers in the end, the last that said so.
fn engine(t: &Try) -> String {
    let runs = fs::File::options().write(true).open(t.folder.join("engine.lock")).unwrap().try_lock().is_err();
    assert!(runs, "an engine runs: {}", t.log());
    t.log().lines().rfind(|it| it.starts_with("answers ")).unwrap().replace("answers ", "")
}

#[test]
fn without_a_window_the_engine_alone_changes_over_and_nothing_comes_up() {
    let (mut t, old) = nobody_sits_there("");
    assert!(behind(&t, &old, None));
    assert_eq!((t.counts(), engine(&t), windows(&t)), ("0.2".into(), "0.2".into(), 1), "{}", t.log());
    // Said again it does nothing.
    assert!(behind(&t, &old, None));
    assert!(t.log().ends_with("behind Ok(Nothing)\n"), "{}", t.log());
    // Its first window is still watched, and it comes from the same door.
    let door = t.home.door();
    t.open(&door);
    t.hears("watched 0.2");
    t.hears("settled 0.2");
    assert_eq!(engine(&t), "0.2");
}

#[test]
fn without_a_window_an_engine_that_does_not_answer_gives_way_to_the_one_before() {
    for how in ["ends", "silent"] {
        let (mut t, old) = nobody_sits_there(&format!("0.2 {how}"));
        assert!(behind(&t, &old, None));
        assert_eq!((t.counts(), engine(&t), windows(&t)), ("0.1".into(), "0.1".into(), 1), "{how}: {}", t.log());
        let now = t.home.now().unwrap();
        assert!(now.ready.is_none() && now.bad.is_some_and(|it| it.version.to_string() == "0.2"), "{now:?}");
        // The next window says it.
        let door = t.home.door();
        t.open(&door);
        t.hears("said Nova 0.2 did not open, so this is 0.1 again.");
    }
}

#[test]
fn updates_that_are_off_come_when_the_person_presses_and_stay_off() {
    let (t, old) = nobody_sits_there("");
    t.home.look_or_not(false).unwrap();
    assert!(behind(&t, &old, None));
    assert_eq!((t.counts(), engine(&t)), ("0.1".into(), "0.1".into()), "nobody pressed");
    assert!(t.command(&old).args(["behind", "--asked"]).status().unwrap().success());
    assert_eq!((t.counts(), engine(&t)), ("0.2".into(), "0.2".into()), "{}", t.log());
    assert!(!t.home.looks());
}

#[test]
fn a_new_one_that_stands_in_the_tray_is_no_broken_one_and_its_first_window_is_still_watched() {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    t.close();
    waits(&t, "0.2.0");
    let door = t.home.door();
    // Whoever started it is done, and says so as one that handed over.
    let done = t.command(&door).arg("--tray").status().unwrap().code();
    assert_eq!(done, Some(i32::from(nova_setup::HANDED)), "{}", t.log());
    t.hears("tray 0.2");
    assert_eq!((t.counts(), t.home.now().unwrap().tried, windows(&t)), ("0.2".into(), Some(0), 1), "{}", t.log());
    t.close();
    t.open(&door);
    t.hears("watched 0.2");
    t.hears("settled 0.2");
}

#[test]
fn one_that_cannot_open_the_work_disturbs_nobody_and_may_try_later() {
    let (t, old) = nobody_sits_there("0.2 reads");
    assert!(behind(&t, &old, None));
    assert!(!t.log().contains("leaves") && t.log().contains("Unread"), "{}", t.log());
    assert_eq!((t.counts(), engine(&t)), ("0.1".into(), "0.1".into()));
    fs::remove_file(t.folder.join("breaks")).unwrap();
    assert!(behind(&t, &old, None));
    assert_eq!((t.counts(), engine(&t)), ("0.2".into(), "0.2".into()), "{}", t.log());
}

#[test]
fn work_is_never_cut_off_and_a_window_that_opens_meanwhile_takes_it_over() {
    let (mut t, old) = nobody_sits_there("");
    fs::write(t.folder.join("works"), "").unwrap();
    let waits = t.command(&old).arg("behind").spawn().unwrap();
    t.children.push(waits);
    t.wait("the wish", |t| t.folder.join("room").exists());
    // The person comes back and opens Nova while it waits. It does not wait for the work, too.
    let door = t.home.door();
    t.open(&door);
    t.hears("window 0.2");
    assert!(!t.log().contains("leaves"), "{}", t.log());
    fs::remove_file(t.folder.join("works")).unwrap();
    t.hears("behind Ok(Window)");
    t.hears("settled 0.2");
    // Open already, it is asked at once.
    let next = t.home.program(t.home.now().unwrap().now.unwrap());
    self::waits(&t, "0.3.0");
    assert!(behind(&t, &next, None));
    assert_eq!(t.log().matches("behind Ok(Window)").count(), 2, "{}", t.log());
}

/// Without power at each step. The old one counts, or the new one, and either can go on by itself.
#[test]
fn without_a_window_it_can_be_cut_off_at_each_step() {
    for says in ["", "0.2 ends"] {
        let good = if says.is_empty() { "0.2" } else { "0.1" };
        let mut cut = 0;
        for stop in 1.. {
            let (t, old) = nobody_sits_there(says);
            if behind(&t, &old, Some(stop)) {
                break;
            }
            cut += 1;
            assert!(["0.1", good].contains(&&*t.counts()), "{stop}: {}", t.log());
            // Whoever starts it again: the one that counts.
            let now = t.home.program(t.home.now().unwrap().now.unwrap());
            assert!(behind(&t, &now, None), "{stop}");
            assert_eq!(t.counts(), good, "{stop}: {}", t.log());
        }
        assert!(cut >= 2, "{cut}");
    }
}

#[test]
fn taking_it_off_leaves_the_work() {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    fs::create_dir_all(&t.home.places.data).unwrap();
    fs::write(t.home.places.data.join("nova.db"), "words").unwrap();
    // The door is a window too, and lies in another folder on a Mac.
    t.close();
    let door = t.home.door();
    t.open(&door);
    t.wait("the door", |t| t.log().matches("settled 0.1").count() == 2);
    // An engine that goes on without a window.
    let engine = t.home.program(t.home.now().unwrap().now.unwrap());
    let child = t.command(&engine).arg("host").spawn().unwrap();
    t.children.push(child);
    // A window has looked whether this one is new.
    t.home.is_new();
    assert!(t.home.places.root.join("seen").exists());
    // Nova was ended in the middle of writing one of its own.
    for half in [".now.part", ".said.1.part", ".seen.1.part"] {
        fs::write(t.home.places.root.join(half), "half").unwrap();
    }
    let mut off = t.command(&t.home.door());
    #[cfg(windows)]
    let output = t.folder.join("output");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        off.stdout(fs::File::options().write(true).create_new(true).share_mode(0).open(&output).unwrap());
    }
    assert!(off.arg("off").status().unwrap().success());
    drop(off);
    // The caller can take its output away even while the last file of the program still goes.
    #[cfg(windows)]
    fs::remove_file(output).expect("the cleanup shell kept the caller's output open");
    t.wait("the folder to go", |t| !t.home.places.root.exists());
    assert!(t.home.places.data.join("nova.db").exists());
    #[cfg(windows)]
    {
        assert_eq!(fs::read_dir(&t.home.places.shortcuts).unwrap().count(), 0);
        assert_eq!(system::registry(&t.home.places, ENTRY, "DisplayName"), "");
        assert_eq!(system::registry(&t.home.places, LINK, "(default)"), "");
    }
    assert!(t.children.iter_mut().all(|c| c.try_wait().unwrap().is_some()), "the engine and the window ended");
}

/// Killed at each step, and then once more, from the list of programs or by opening Nova again.
#[test]
fn the_work_goes_whole_when_the_person_wants_it_however_often_that_is_cut_off() {
    let mut cut = 0;
    for stop in 1.. {
        let mut t = Try::new();
        let file = t.file("0.1.0");
        t.open(&file);
        t.hears("settled 0.1");
        t.close();
        let data = t.home.places.data.clone();
        let going = data.with_extension("goes");
        fs::create_dir_all(data.join("copies/shop")).unwrap();
        for name in ["nova.db", "copies/shop/a", "copies/shop/b"] {
            fs::write(data.join(name), "words").unwrap();
        }
        // As git leaves what it keeps.
        let mut only_read = fs::metadata(data.join("copies/shop/a")).unwrap().permissions();
        only_read.set_readonly(true);
        fs::set_permissions(data.join("copies/shop/a"), only_read).unwrap();
        // A project of the person that somebody linked into it.
        let project = t.folder.join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("mine"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&project, data.join("linked")).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let line = format!("/d /c mklink /J \"{}\" \"{}\"", data.join("linked").display(), project.display());
            assert!(Command::new("cmd").raw_arg(line).status().unwrap().success());
        }

        let off = |stop: Option<u32>| {
            let mut off = t.command(&t.home.door());
            off.args(["off", "--work"]).envs(stop.map(|it| ("NOVA_SETUP_STOP", it.to_string())));
            let done = off.stderr(std::process::Stdio::null()).status().unwrap().success();
            if done {
                // The Windows shell removes the last file. Do not let TempDir do its work for it.
                t.wait("the folder to go", |t| !t.home.places.root.exists());
            }
            done
        };
        let whole = off(Some(stop));
        if !whole {
            cut += 1;
            assert!(!(data.exists() && going.exists()), "stopped at {stop}: there are two");
            if data.exists() {
                assert!(
                    data.join("copies/shop/b").exists() && !t.log().contains("keys of"),
                    "stopped at {stop}: half of it"
                );
            }
            if stop % 2 == 0 && going.exists() {
                // They opened Nova again and said something. Then only the old work goes.
                fs::create_dir_all(&data).unwrap();
                fs::write(data.join("nova.db"), "new").unwrap();
                t.home.rest_goes(|_| Ok(())).unwrap();
                assert_eq!(fs::read_to_string(data.join("nova.db")).unwrap(), "new");
                assert!(!going.exists(), "stopped at {stop}");
            } else if inside(&t.home.door()).is_file() {
                assert!(off(None), "stopped at {stop}: it cannot be said again");
            }
            // Without its door it is as good as gone, and that is after the work.
        }
        assert!(stop % 2 == 0 || !data.exists() && !going.exists(), "stopped at {stop}: the work is still there");
        assert!(project.join("mine").exists(), "stopped at {stop}: that was never Nova's");
        if whole {
            assert_eq!(t.log().matches("keys of words").count(), 1);
            break;
        }
    }
    assert!(cut > 12, "it was cut off only {cut} times");
}

/// Found by `tools/pack_storm.py`: what clears away after the first one took the second one along.
#[test]
fn a_nova_that_comes_back_at_once_stays() {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    t.close();
    assert!(t.command(&t.home.door()).arg("off").status().unwrap().success());
    t.open(&file);
    t.wait("the second one", |t| t.log().matches("settled 0.1").count() == 2);
    t.close();
    sleep(Duration::from_millis(2500));
    assert!(inside(&t.home.door()).is_file());
    assert_eq!(
        fs::read_dir(&t.home.places.root)
            .unwrap()
            .filter(|f| f.as_ref().unwrap().path().ends_with("Nova.gone"))
            .count(),
        0
    );
}

/// What clears away after an earlier Nova takes the empty folder along, a moment later. Whoever opened Nova in that moment
/// saw nothing of it. Not on a Mac: nothing clears away later there, and it calls a file in a folder that is just going an
/// "Invalid argument".
#[cfg(not(target_os = "macos"))]
#[test]
fn a_folder_that_goes_in_this_moment_is_made_again() {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let t = Try::new();
    let root = &t.home.places.root;
    let ends = AtomicBool::new(false);
    let failed: Vec<_> = std::thread::scope(|all| {
        all.spawn(|| {
            while !ends.load(Relaxed) {
                let _ = fs::remove_dir(root);
            }
        });
        let opens = |_| {
            let done = t.home.clears(|_| Ok(()));
            let _ = fs::remove_file(root.join("lock"));
            done.err()
        };
        // By the clock: the shortest pause of Windows is fifteen times that of Linux, and so many rounds took it five minutes.
        let until = Instant::now() + Duration::from_secs(10);
        let failed = (0..20_000).take_while(|_| Instant::now() < until).filter_map(opens).collect();
        ends.store(true, Relaxed);
        failed
    });
    assert!(failed.is_empty(), "{} times: {:?}", failed.len(), failed[0]);
}

/// The first Nova of a person is no news to them, and neither is one that they saw.
#[test]
fn a_newer_one_says_once_that_it_is_new() {
    let mut t = Try::new();
    let (first, second) = (t.file("0.0.9"), t.file("0.1.0"));
    t.open(&first);
    t.hears("settled 0.0.9");
    assert_eq!((t.home.is_new(), t.home.is_new()), (None, None));
    t.open(&second);
    t.hears("window 0.1");
    t.wait("the newer one", |t| t.counts() == "0.1");
    assert_eq!(t.home.is_new().map(|it| it.whole()).as_deref(), Some("0.1.0"));
    assert_eq!(t.home.is_new(), None);
    // One from before this was kept has only what counted before.
    fs::remove_file(t.home.places.root.join("seen")).unwrap();
    assert!(t.home.is_new().is_some());
}

/// On Linux a person writes `nova`, so its name lies where the shell looks. A program or a link of somebody else that has
/// the name already stays, and Nova says how it is called instead.
#[cfg(target_os = "linux")]
#[test]
fn the_shell_finds_nova_by_its_name_and_the_name_of_another_program_stays_with_it() {
    let mut t = Try::new();
    let name = t.home.places.shortcuts.join("nova");
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    assert_eq!(fs::read_link(&name).unwrap(), t.home.door());
    t.close();
    assert!(t.command(&t.home.door()).arg("off").status().unwrap().success());
    assert!(fs::symlink_metadata(&name).is_err());

    fs::write(&name, "of somebody else").unwrap();
    t.open(&file);
    t.wait("a second one", |t| t.log().matches("settled 0.1").count() == 2);
    assert_eq!(fs::read_to_string(&name).unwrap(), "of somebody else");
    t.close();
    assert!(t.command(&t.home.door()).arg("off").status().unwrap().success());
    assert_eq!(fs::read_to_string(&name).unwrap(), "of somebody else");
}

/// A server and a computer of today with another processor are not the same: a list has a program for each.
#[cfg(target_os = "linux")]
#[test]
fn a_list_names_the_processor_of_a_linux_as_well() {
    assert_eq!(nova_setup::SYSTEM, format!("linux-{}", std::env::consts::ARCH));
}

/// Whoever has no window waits for the new version by itself: it gets its program, and nothing is started twice.
#[test]
fn one_without_a_window_is_told_which_program_counts_and_holds_the_new_one_that_it_tries() {
    let t = Try::new();
    let (first, second) = (t.file("0.1.0"), t.file("0.2.0 ends"));
    let version = |of: &str| of.parse().unwrap();
    t.home.bring(&inside(&first), version("0.1.0")).unwrap();
    let one = t.home.program(t.home.now().unwrap().now.unwrap());
    let args = ["serve".into()];
    assert!(
        matches!(t.home.counts_for(&inside(&first), &args, || false).unwrap(), Counts::Other(it) if it == inside(&one))
    );
    assert!(matches!(t.home.counts_for(&inside(&one), &args, || false).unwrap(), Counts::Here));
    t.home.shown(&inside(&one)).unwrap();
    t.home.bring(&inside(&second), version("0.2.0")).unwrap();
    // It ends without a word, so the one before it counts again and nobody holds anything.
    assert!(matches!(t.home.counts_for(&inside(&one), &args, || false).unwrap(), Counts::Here));
    assert_eq!(t.home.is_bad(), Some(version("0.2.0")));
}
