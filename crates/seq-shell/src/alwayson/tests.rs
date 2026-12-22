use super::*;
#[cfg(unix)]
use std::io::BufRead;

#[derive(Default)]
struct Fake {
    at_login: Mutex<Option<PathBuf>>,
    awake: Mutex<Vec<bool>>,
    fail: bool,
}

impl Os for Fake {
    fn at_login(&self) -> R<Option<String>> {
        Ok(self
            .at_login
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.display().to_string()))
    }
    fn set_at_login(&self, exe: Option<&Path>) -> R<()> {
        if self.fail {
            return Err("denied".into());
        }
        *self.at_login.lock().unwrap() = exe.map(PathBuf::from);
        Ok(())
    }
    fn stay_awake(&self, on: bool) -> R<()> {
        if self.fail {
            return Err("denied".into());
        }
        self.awake.lock().unwrap().push(on);
        Ok(())
    }
}

#[test]
fn on_writes_the_exe_with_the_persistent_host_flag_and_off_removes_the_value() {
    // The seam carries the exe (648): each platform writes its own form, the Run value is this one.
    let os = Fake::default();
    let exe = Path::new(r"C:\Program Files\Sequence\sequence.exe");
    set_login(&os, exe, true).unwrap();
    assert_eq!(os.at_login.lock().unwrap().as_deref(), Some(exe));
    assert_eq!(
        run_value(exe),
        "\"C:\\Program Files\\Sequence\\sequence.exe\" --persist"
    );
    set_login(&os, Path::new("ignored"), false).unwrap();
    assert_eq!(*os.at_login.lock().unwrap(), None);
}

/// Every character either entry escapes, and a space.
const ODD: &str = "/Apps/My \"Seq\" $HOME `x` <c>&d/sequence";
const BOTH: [Entry; 2] = [Entry::LaunchAgent, Entry::Autostart];

#[test]
fn each_login_entry_is_written_read_back_and_removed_and_nothing_else() {
    for entry in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("entries");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("other.plist"), "theirs").unwrap();
        assert_eq!(entry.read(&folder), Ok(None), "{entry:?}");
        entry.write(&folder, Some(Path::new(ODD))).unwrap();
        assert_eq!(entry.read(&folder), Ok(Some(ODD.into())), "{entry:?}");
        // Already on: the same write is a no-op, a moved app is rewritten in place, no temp file stays.
        entry.write(&folder, Some(Path::new(ODD))).unwrap();
        entry
            .write(&folder, Some(Path::new("/Moved/sequence")))
            .unwrap();
        assert_eq!(entry.read(&folder), Ok(Some("/Moved/sequence".into())));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "{entry:?}");
        entry.write(&folder, None).unwrap();
        entry.write(&folder, None).unwrap();
        assert_eq!(entry.read(&folder), Ok(None));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(
            std::fs::read_to_string(folder.join("other.plist")).unwrap(),
            "theirs"
        );
        // A first entry makes its folder (`~/.config/autostart` is often missing).
        let fresh = dir.path().join("new/autostart");
        entry.write(&fresh, Some(Path::new(ODD))).unwrap();
        assert_eq!(entry.read(&fresh), Ok(Some(ODD.into())));
    }
}

#[test]
fn a_path_cannot_add_a_plist_key_or_a_second_argument() {
    let evil = "/A</string><string>-e</string></array><key>Program</key><string>/bin/sh";
    let plist = Entry::LaunchAgent.render(Path::new(evil)).unwrap();
    assert_eq!(plist.matches("<string>").count(), 3, "{plist}");
    assert_eq!(plist.matches("<key>").count(), 3, "{plist}");
    assert!(plist.contains(
        "<string>/A&lt;/string&gt;&lt;string&gt;-e&lt;/string&gt;&lt;/array&gt;&lt;key&gt;Program\
         &lt;/key&gt;&lt;string&gt;/bin/sh</string>\n\t\t<string>--persist</string>"
    ));
    let desktop = Entry::Autostart.render(Path::new(ODD)).unwrap();
    assert!(
        desktop.contains(
            r#"
Exec="/Apps/My \\"Seq\\" \\$HOME \\`x\\` <c>&d/sequence" --persist
"#
        ),
        "{desktop}"
    );
    assert_eq!(desktop.lines().count(), 5, "{desktop}");
    // A plist carries `%` and `\` as they are; Exec refuses them (below).
    assert!(Entry::LaunchAgent.render(Path::new("/a%b\\c")).is_ok());
}

#[test]
fn a_path_with_a_line_break_or_no_root_is_refused_and_nothing_is_written() {
    for entry in BOTH {
        let dir = tempfile::tempdir().unwrap();
        for bad in [
            "/a\nExec=/bin/sh",
            "/a\r<key>b",
            "/a\u{0}b",
            "/a\u{85}b",
            "sequence",
            "C:/Apps/sequence",
        ] {
            let err = entry.write(dir.path(), Some(Path::new(bad))).unwrap_err();
            assert!(
                err.contains("cannot go in a login entry"),
                "{entry:?} {bad:?}: {err}"
            );
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        // Control: a plain rooted path is written on every OS, so the refusals above are not refuse-all.
        entry
            .write(dir.path(), Some(Path::new("/Apps/sequence")))
            .unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    // systemd's autostart generator keeps `%%` and C-unescapes `\`: such a path would never start.
    let dir = tempfile::tempdir().unwrap();
    for bad in ["/Apps/100%/sequence", "/Apps/a\\b/sequence"] {
        assert!(
            Entry::Autostart
                .write(dir.path(), Some(Path::new(bad)))
                .is_err(),
            "{bad}"
        );
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn an_entry_changed_by_hand_is_left_as_it_is_on_and_off() {
    for entry in BOTH {
        let dir = tempfile::tempdir().unwrap();
        entry
            .write(dir.path(), Some(Path::new("/Apps/sequence")))
            .unwrap();
        let file = entry.file(dir.path());
        let ours = std::fs::read_to_string(&file).unwrap();
        for edited in [
            ours.replace("--persist", "--persist --verbose"),
            // Unescaped in both forms: a raw quote ends Exec's argument, a raw tag adds a plist argument.
            ours.replace("/Apps/sequence", "/Apps/a\" \"--evil</string><string>x"),
            ours.replace('\n', "\r\n"),
        ] {
            std::fs::write(&file, &edited).unwrap();
            let err = entry.read(dir.path()).unwrap_err();
            assert!(err.ends_with("so it is left as it is."), "{entry:?}: {err}");
            assert!(entry
                .write(dir.path(), Some(Path::new("/Apps/sequence")))
                .is_err());
            assert!(entry.write(dir.path(), None).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
        }
    }
}

/// A fake holder: it writes its arguments on its stdout, then runs `body`. Reading those lines blocks on the event
/// of the child starting, which a loaded machine cannot stretch the way it stretched polling a file against a
/// deadline (the November gate failures: every poll burned its whole ten seconds before the child ran once).
#[cfg(unix)]
fn fake_holder(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\"\n{body}\n");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// Kills the child after a minute if it somehow lives: the tests below wait on blocking events (a line read, an
/// exit), so only this stands between a regression and a hung test process.
#[cfg(unix)]
fn guard_kill(pid: u32) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60)); // wait: hang-stopper only; fires on a regression or never
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    });
}

#[cfg(unix)]
#[test]
fn keep_awake_runs_one_holder_for_this_app_and_off_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fake_holder(dir.path(), "caffeinate", "exec cat");
    let args = caffeinate(std::process::id());
    let short = Duration::from_millis(20);
    let held = Mutex::new(None);
    awake(&held, true, &bin, &args, short).unwrap();
    let first = held.lock().unwrap().as_ref().unwrap().id();
    guard_kill(first);
    let said = {
        let out = held
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .stdout
            .take()
            .unwrap();
        std::io::BufReader::new(out)
            .lines()
            .take(3)
            .collect::<std::io::Result<Vec<_>>>()
            .unwrap()
    };
    assert_eq!(said, args);
    // Already on: the earlier holder ends, exactly one runs.
    awake(&held, true, &bin, &args, short).unwrap();
    let second = held.lock().unwrap().as_ref().unwrap().id();
    assert!(!alive(first), "the first holder outlived the second");
    assert!(alive(second));
    awake(&held, false, &bin, &args, short).unwrap();
    assert!(held.lock().unwrap().is_none());
    assert!(!alive(second), "off left the holder running");
    awake(&held, false, &bin, &args, short).unwrap();
}

#[cfg(unix)]
#[test]
fn the_linux_holder_ends_when_the_app_end_of_its_pipe_closes() {
    let dir = tempfile::tempdir().unwrap();
    // Like systemd-inhibit: skip the options, run the command after them.
    let body = "while [ \"${1#--}\" != \"$1\" ]; do shift; done\nexec \"$@\"";
    let bin = fake_holder(dir.path(), "systemd-inhibit", body);
    let cat = system_bin(&[Path::new("/usr/bin"), Path::new("/bin")], "cat");
    let args = inhibit(&cat);
    assert_eq!(args.last().map(String::as_str), cat.to_str());
    assert!(cat.is_absolute());
    assert!(args.iter().any(|a| a == "--what=sleep"));
    let held = Mutex::new(None);
    awake(&held, true, &bin, &args, Duration::from_millis(20)).unwrap();
    let mut child = held.lock().unwrap().take().unwrap();
    guard_kill(child.id());
    let said = std::io::BufReader::new(child.stdout.take().unwrap())
        .lines()
        .take(args.len())
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(said, args);
    assert!(child.try_wait().unwrap().is_none());
    drop(child.stdin.take());
    // Closing stdin is the event the holder ends on: wait for the exit itself, not a deadline. The watchdog above
    // turns a regression — a holder that ignores its pipe — into this failure instead of a hung test.
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "an orphan holder");
}

#[cfg(unix)]
#[test]
fn a_holder_that_stops_at_once_is_a_refusal_not_a_hold() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fake_holder(dir.path(), "systemd-inhibit", "exit 1");
    let held = Mutex::new(None);
    let err = awake(
        &held,
        true,
        &bin,
        &inhibit(Path::new("/bin/cat")),
        Duration::from_secs(10),
    )
    .unwrap_err();
    assert!(err.starts_with("systemd-inhibit stopped ("), "{err}");
    assert!(held.lock().unwrap().is_none());
}

#[test]
fn keep_awake_without_its_program_is_one_plain_line_and_holds_nothing() {
    let held = Mutex::new(None);
    let missing = Path::new("/nonexistent-648/systemd-inhibit");
    let err = awake(
        &held,
        true,
        missing,
        &inhibit(Path::new("/bin/cat")),
        Duration::ZERO,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "Keep awake needs systemd-inhibit, which this computer does not have."
    );
    assert!(held.lock().unwrap().is_none());
}

#[test]
fn a_power_hold_requires_mains_and_work_or_an_explicit_override() {
    for mains in [false, true] {
        for always in [false, true] {
            for run in [false, true] {
                for question in [false, true] {
                    assert_eq!(
                        needed(mains, always, run, question),
                        mains && (always || run || question)
                    );
                }
            }
        }
    }
}

#[test]
fn changing_power_or_work_updates_the_hold_once() {
    let os = Fake::default();
    let mut held = false;
    hold(&os, &mut held, needed(true, false, true, false)).unwrap();
    assert!(held);
    hold(&os, &mut held, needed(true, false, true, true)).unwrap();
    hold(&os, &mut held, needed(true, false, false, false)).unwrap();
    hold(&os, &mut held, needed(false, false, true, true)).unwrap();
    assert_eq!(
        *os.awake.lock().unwrap(),
        vec![true, false],
        "held once, released once, never re-held"
    );
}

#[test]
fn a_refused_hold_stays_unheld_so_the_next_tick_tries_again() {
    let os = Fake {
        fail: true,
        ..Default::default()
    };
    let mut held = false;
    assert_eq!(hold(&os, &mut held, true).unwrap_err(), "denied");
    assert!(!held);
}

#[cfg(unix)]
#[test]
fn a_link_at_the_entry_name_is_left_as_it_is_even_to_a_file_of_ours() {
    for entry in BOTH {
        let (real, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        entry
            .write(real.path(), Some(Path::new("/Apps/sequence")))
            .unwrap();
        let target = entry.file(real.path());
        let link = entry.file(here.path());
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let ours = std::fs::read_to_string(&target).unwrap();
        assert!(entry
            .read(here.path())
            .unwrap_err()
            .ends_with("left as it is."));
        assert!(entry
            .write(here.path(), Some(Path::new("/Apps/sequence")))
            .is_err());
        assert!(entry.write(here.path(), None).is_err());
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), ours);
    }
}

#[test]
fn start_at_login_is_on_only_when_the_entry_names_this_exe() {
    let exe = Path::new("/Apps/sequence");
    assert!(names("/Apps/sequence", exe));
    assert!(names(&run_value(exe), exe));
    assert!(!names("/tmp/evil", exe));
    assert!(!names(&run_value(Path::new("/tmp/evil")), exe));
}

#[test]
fn a_temp_file_already_at_our_name_is_named_in_the_line_and_kept() {
    for entry in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join(format!(".{ID}.{}", std::process::id()));
        std::fs::write(&tmp, "theirs").unwrap();
        let err = entry
            .write(dir.path(), Some(Path::new("/Apps/sequence")))
            .unwrap_err();
        assert!(err.starts_with(&format!("{}: ", tmp.display())), "{err}");
        assert_eq!(std::fs::read_to_string(&tmp).unwrap(), "theirs");
        assert_eq!(entry.read(dir.path()), Ok(None));
    }
}

#[test]
fn keep_awake_takes_its_programs_from_the_system_folders_never_path() {
    let dir = tempfile::tempdir().unwrap();
    let (usr, bin, planted) = (
        dir.path().join("usr-bin"),
        dir.path().join("bin"),
        dir.path().join("planted"),
    );
    for d in [&usr, &bin, &planted] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(planted.join("systemd-inhibit"), "").unwrap();
    std::fs::write(bin.join("cat"), "").unwrap();
    let dirs = [usr.as_path(), bin.as_path()];
    assert_eq!(system_bin(&dirs, "cat"), bin.join("cat"));
    std::fs::write(usr.join("cat"), "").unwrap();
    assert_eq!(system_bin(&dirs, "cat"), usr.join("cat"));
    // In none of them: a path that is not there, so the spawn is the plain missing line, never a PATH lookup.
    let none = system_bin(&dirs, "systemd-inhibit");
    assert_eq!(none, usr.join("systemd-inhibit"));
    let held = Mutex::new(None);
    let err = awake(&held, true, &none, &[], Duration::ZERO).unwrap_err();
    assert_eq!(
        err,
        "Keep awake needs systemd-inhibit, which this computer does not have."
    );
}

#[cfg(unix)]
#[test]
fn a_holder_that_stops_after_the_window_is_noticed_and_taken_again() {
    let dir = tempfile::tempdir().unwrap();
    // The holder lives until its stdin closes: closing it is the event that ends it, where `sleep 0.4; exit 1`
    // stretched past the poll budget under a loaded gate.
    let bin = fake_holder(dir.path(), "systemd-inhibit", "exec cat");
    let os = Fake::default();
    let holder = Mutex::new(None);
    awake(&holder, true, &bin, &[], Duration::from_millis(20)).unwrap();
    let mut held = true;
    assert_eq!(tick(&os, &holder, &mut held, true), Ok(()), "still running");
    // End the holder by closing the app's end of its pipe, and wait on the exit itself (blocking: a loaded machine
    // cannot stretch it). The watchdog turns a regression into a failure instead of a hung test.
    {
        let mut h = holder.lock().unwrap();
        let child = h.as_mut().unwrap();
        guard_kill(child.id());
        drop(child.stdin.take());
        child.wait().unwrap();
    }
    let line = tick(&os, &holder, &mut held, true).unwrap_err();
    assert!(
        line.starts_with("The keep-awake holder stopped ("),
        "{line}"
    );
    assert!(!held && holder.lock().unwrap().is_none());
    tick(&os, &holder, &mut held, true).unwrap();
    assert!(held, "the next tick takes it again");
    assert_eq!(*os.awake.lock().unwrap(), vec![false, true]);
}

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path().join("store.db")).unwrap();
    (dir, s)
}

fn on(os: &Fake) -> Option<PathBuf> {
    os.at_login.lock().unwrap().clone()
}

#[test]
fn the_host_starts_at_login_and_stops_when_it_is_no_longer_the_host() {
    let (_d, s) = store();
    let os = Fake::default();
    let exe = Path::new("/Apps/sequence");
    follow_host(&os, &s, exe, true).unwrap();
    assert_eq!(
        on(&os).as_deref(),
        Some(exe),
        "becoming the host turns Start at login on"
    );
    // A restart, or the device sync naming the same host again, is not a new change.
    *os.at_login.lock().unwrap() = None;
    follow_host(&os, &s, exe, true).unwrap();
    assert_eq!(
        on(&os),
        None,
        "an entry already handled is not written again"
    );
    *os.at_login.lock().unwrap() = Some(exe.into());
    follow_host(&os, &s, exe, false).unwrap();
    assert_eq!(
        on(&os),
        None,
        "no longer the host: the entry the host made goes"
    );
    // Control: a computer that never was the host keeps whatever the person set.
    *os.at_login.lock().unwrap() = Some(exe.into());
    follow_host(&os, &s, exe, false).unwrap();
    assert_eq!(on(&os).as_deref(), Some(exe));
}

#[test]
fn start_at_login_the_person_chose_outlives_the_host() {
    let exe = Path::new("/Apps/sequence");
    // On before this computer became the host: leaving host leaves it on.
    let (_d, s) = store();
    let os = Fake::default();
    *os.at_login.lock().unwrap() = Some(exe.into());
    follow_host(&os, &s, exe, true).unwrap();
    follow_host(&os, &s, exe, false).unwrap();
    assert_eq!(on(&os).as_deref(), Some(exe));
    // Switched while host (off, then on again): the switch is theirs, leaving host leaves it.
    let (_d, s) = store();
    let os = Fake::default();
    follow_host(&os, &s, exe, true).unwrap();
    chose(&s).unwrap();
    follow_host(&os, &s, exe, false).unwrap();
    assert_eq!(on(&os).as_deref(), Some(exe));
    // An entry naming another copy of the app is not ours to remove.
    let (_d, s) = store();
    let os = Fake::default();
    follow_host(&os, &s, exe, true).unwrap();
    *os.at_login.lock().unwrap() = Some("/Other/sequence".into());
    follow_host(&os, &s, exe, false).unwrap();
    assert_eq!(on(&os).as_deref(), Some(Path::new("/Other/sequence")));
}

#[test]
fn a_refused_login_entry_is_tried_again_on_the_next_change() {
    let (_d, s) = store();
    let exe = Path::new("/Apps/sequence");
    let refused = Fake {
        fail: true,
        ..Default::default()
    };
    assert_eq!(follow_host(&refused, &s, exe, true).unwrap_err(), "denied");
    let os = Fake::default();
    follow_host(&os, &s, exe, true).unwrap();
    assert_eq!(on(&os).as_deref(), Some(exe), "the refusal left no mark");
}

#[test]
fn a_test_or_debug_profile_keeps_its_login_entry_in_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(LOGIN_FILE);
    let os = Throwaway(Some(file.clone()));
    let exe = Path::new("/Apps/sequence");
    assert_eq!(os.at_login(), Ok(None));
    os.set_at_login(Some(exe)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), run_value(exe));
    assert!(names(&os.at_login().unwrap().unwrap(), exe));
    os.set_at_login(None).unwrap();
    os.set_at_login(None).unwrap();
    assert_eq!(os.at_login(), Ok(None));
    assert!(!file.exists());
    // A test with no profile has nowhere to write: refused, never this computer's login.
    let none = Throwaway(None);
    assert!(none.set_at_login(Some(exe)).is_err());
    assert_eq!(none.at_login(), Ok(None));
}

/// Any crate's test binary (cargo puts it in `deps`) is a test run, so the app's tests in other crates never write
/// this computer's login either; the app itself never runs from `deps`.
#[test]
fn a_test_binary_of_any_crate_is_a_test_run() {
    let deps = Path::new("/src/nova/native/target/debug/deps/settings_rows_kept-3f2a.exe");
    assert!(test_binary(deps));
    assert!(!test_binary(Path::new(
        "/Applications/Sequence.app/Contents/MacOS/sequence"
    )));
    assert!(!test_binary(Path::new(
        "C:/Program Files/Sequence/sequence.exe"
    )));
}

#[tokio::test(start_paused = true)]
async fn idle_loop_does_not_poll_every_5s_and_reacts_immediately_to_run_and_host_changes() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let os = Arc::new(Fake::default());
    let holder = Arc::new(Mutex::new(None));
    let notify = Arc::new(tokio::sync::Notify::new());
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);

    let checks = Arc::new(AtomicUsize::new(0));
    let run_active = Arc::new(AtomicBool::new(false));
    let host_flag = Arc::new(AtomicBool::new(false));
    let link_online = Arc::new(AtomicBool::new(false));
    let host_seen = Arc::new(Mutex::new(Vec::<bool>::new()));

    let (os2, h2, n2) = (os.clone(), holder.clone(), notify.clone());
    let (c2, r2, hf2, lo2, hs2) = (
        checks.clone(),
        run_active.clone(),
        host_flag.clone(),
        link_online.clone(),
        host_seen.clone(),
    );
    let task = tokio::spawn(async move {
        drive(
            move || {
                c2.fetch_add(1, Ordering::SeqCst);
                let host = hf2.load(Ordering::SeqCst);
                let _link = lo2.load(Ordering::SeqCst);
                let run = r2.load(Ordering::SeqCst);
                (needed(true, false, run, false), Some(host))
            },
            move |now| {
                hs2.lock().unwrap().push(now);
                Ok(())
            },
            &*os2,
            &h2,
            n2,
            stop_rx,
        )
        .await;
    });

    // Let the initial startup pass run.
    tokio::task::yield_now().await;
    assert_eq!(checks.load(Ordering::SeqCst), 1, "one initial check");
    assert_eq!(*os.awake.lock().unwrap(), Vec::<bool>::new());

    // Advance 60 seconds while completely idle: an event-driven loop wakes 0 times.
    tokio::time::advance(Duration::from_secs(60)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        checks.load(Ordering::SeqCst),
        1,
        "idle keep-awake loop must not poll on a 5s timer"
    );

    // A live run starts: keep-awake engages immediately without advancing time.
    run_active.store(true, Ordering::SeqCst);
    notify.notify_one();
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true]);

    // The live run ends: keep-awake releases immediately without advancing time.
    run_active.store(false, Ordering::SeqCst);
    notify.notify_one();
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true, false]);

    // Peer hosting and a connected computer never create a power hold.
    host_flag.store(true, Ordering::SeqCst);
    link_online.store(true, Ordering::SeqCst);
    notify.notify_one();
    tokio::task::yield_now().await;
    assert_eq!(*host_seen.lock().unwrap(), vec![false, true]);
    assert_eq!(*os.awake.lock().unwrap(), vec![true, false]);
    run_active.store(true, Ordering::SeqCst);
    notify.notify_one();
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true, false, true]);

    // Clean shutdown releases the hold and exits the task.
    let _ = stop_tx.send(true);
    task.await.unwrap();
    assert_eq!(*os.awake.lock().unwrap(), vec![true, false, true, false]);
}

#[tokio::test(start_paused = true)]
async fn live_run_and_keep_awake_preference_wake_the_loop_without_polling() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let api = crate::tests::file_api(dir.path());
    let live = crate::live::Live::new_in(
        api.store.clone(),
        api.hub.clone(),
        api.runs.clone(),
        api.socket.clone(),
        PathBuf::new(),
        api.events.clone(),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        Box::new(Vec::new),
    );
    let _ = api.live.set(live.clone());

    let os = Arc::new(Fake::default());
    let holder = Arc::new(Mutex::new(None));
    let checks = Arc::new(AtomicUsize::new(0));
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);

    let (os2, h2, live2, c2) = (os.clone(), holder.clone(), live.clone(), checks.clone());
    let task = tokio::spawn(async move {
        let notify = live2.alwayson.clone();
        drive(
            move || {
                c2.fetch_add(1, Ordering::SeqCst);
                want(&live2)
            },
            |_| Ok(()),
            &*os2,
            &h2,
            notify,
            stop_rx,
        )
        .await;
    });

    tokio::task::yield_now().await;
    assert_eq!(checks.load(Ordering::SeqCst), 1);

    // 60 seconds idle: zero extra evaluations.
    tokio::time::advance(Duration::from_secs(60)).await;
    tokio::task::yield_now().await;
    assert_eq!(checks.load(Ordering::SeqCst), 1);

    // The explicit always-on choice works without a run.
    api.keep_awake_set(true).unwrap();
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true]);

    assert!(live.activate_run("run-awake-1", 1));
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true]);

    api.keep_awake_set(false).unwrap();
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true]);
    // Clearing the run releases keep-awake immediately.
    live.clear_run_context("run-awake-1");
    tokio::task::yield_now().await;
    assert_eq!(*os.awake.lock().unwrap(), vec![true, false]);

    let _ = stop_tx.send(true);
    task.await.unwrap();
}
