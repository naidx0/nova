use super::*;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
};

#[test]
fn cmd_reads_a_quoted_command_and_its_second_part() {
    let shell = Shell::of(Some(r#"cmd /d /c echo "one  two" && exit /b 42"#), None);
    let pty = start(&shell, Size { cols: 80, rows: 24 }).unwrap();
    assert_eq!(pty.wait.done(), Some(42));
}

/// Windows says no to a program of its Store that gets its job along with the start. PowerShell 7 is one on many computers,
/// and no terminal opened there any more.
#[test]
fn a_program_of_the_store_starts_as_any_other() {
    let store = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Microsoft/WindowsApps");
    let known: [(_, &[&str], _); 2] =
        [("pwsh.exe", &["-NoProfile", "-Command", "exit 42"], 42), ("winget.exe", &["--version"], 0)];
    let mut tried = 0;
    for (name, args, code) in known {
        let (program, args) = (store.join(name), args.iter().map(OsString::from).collect());
        if !program.is_file() {
            continue;
        }
        let shell = Shell { program, args, login: false, folder: None };
        let pty = start(&shell, Size { cols: 80, rows: 24 }).unwrap_or_else(|no| panic!("{name}: {no}"));
        let mut output = pty.output;
        std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
        assert_eq!(pty.wait.done(), Some(code), "{name}");
        tried += 1;
    }
    assert!(tried > 0 || std::env::var_os("CI").is_none(), "nothing of the Store is on this computer");
}

/// Not a test: the program that `a_shell_that_only_begins_ends_with_nova` ends in the middle.
#[test]
fn begins_shells_and_is_killed() {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if std::env::var_os("NOVA_BEGINS_SHELLS").is_none() {
        return;
    }
    let shell = Shell::of(Some("cmd /d /q"), None);
    let all: Vec<_> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..12).map(|_| scope.spawn(|| start(&shell, Size { cols: 152, rows: 33 }))).collect();
        all.into_iter().map(|it| it.join().unwrap().unwrap()).collect()
    });
    assert_eq!(all.len(), 12);
    // SAFETY: this program ends itself, as the Task Manager would.
    unsafe { TerminateProcess(GetCurrentProcess(), 7) };
}

/// When it was started, in tenths of a microsecond. The handle stays good after its end.
fn born(it: &impl AsRawHandle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [made, gone, kernel, user] = &mut times;
    // SAFETY: the handle is open as long as it is borrowed, and each pointer is to a local.
    let told = unsafe { GetProcessTimes(it.as_raw_handle(), made, gone, kernel, user) };
    (told != 0).then(|| u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime))
}

fn born_as(id: u32) -> Option<u64> {
    // SAFETY: the handle is checked and owned here.
    let it = unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        (!it.is_null()).then(|| OwnedHandle::from_raw_handle(it))
    };
    born(&it?)
}

/// About every fifteenth shell stayed, and its console with it. 40 of them were days old.
#[test]
fn a_shell_that_only_begins_ends_with_nova() {
    let me = std::env::current_exe().unwrap();
    let kills = |_| {
        let mut nova = std::process::Command::new(&me)
            .args(["--exact", "pty::windows::tests::begins_shells_and_is_killed"])
            .env("NOVA_BEGINS_SHELLS", "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert_eq!(nova.wait().unwrap().code(), Some(7), "it was killed in the middle");
        nova
    };
    // As long as these are held, nobody else gets the number of one. But it can have had one before, and what that
    // started and left behind still names it: a helper of the compiler was counted here. That is older than ours.
    let ended: Vec<_> = (0..8).map(kills).collect();
    let since: Vec<_> = ended.iter().map(|it| (it.id(), born(it).expect("when it was started"))).collect();
    let ours = |id, parent| {
        let nova = since.iter().find(|it| it.0 == parent);
        nova.is_some_and(|nova| born_as(id).is_none_or(|born| born >= nova.1))
    };
    let left = || {
        let all = nova_first::programs().unwrap();
        all.into_iter().filter(|it| ours(it.0, it.1)).map(|it| (it.0, it.2)).collect::<Vec<_>>()
    };
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !left().is_empty() && std::time::Instant::now() < until {
        sleep(Duration::from_millis(200));
    }
    let left = left();
    for (id, _) in &left {
        _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    }
    assert!(left.is_empty(), "still there: {left:?}");
}

/// A program that the person opened from a shell is theirs, not the shell's.
#[test]
fn what_was_opened_from_a_shell_outlives_it() {
    use std::io::{Read, Write};
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    let mut pty = start(&Shell::of(Some("powershell -NoProfile"), None), Size { cols: 120, rows: 30 }).unwrap();
    let (says, said) = std::sync::mpsc::channel();
    let mut output = pty.output;
    std::thread::spawn(move || {
        let (mut all, mut some) = (vec![], [0; 4096]);
        while let Ok(n @ 1..) = output.read(&mut some) {
            all.extend_from_slice(&some[..n]);
            let words = String::from_utf8_lossy(&all).into_owned();
            let id = words.split("id=").skip(1).find_map(|it| it.split_once(';')?.0.parse::<u32>().ok());
            id.into_iter().for_each(|id| _ = says.send(id));
        }
    });
    sleep(BEGINS + Duration::from_secs(1));
    let line = "'id=' + (Start-Process ping -ArgumentList '-n 30 127.0.0.1' -WindowStyle Hidden -PassThru).Id + ';'\r";
    pty.input.write_all(line.as_bytes()).unwrap();
    let id = said.recv_timeout(Duration::from_secs(20)).expect("the number of what was opened");
    // One in the job could start nothing that asks to be in none: Windows says no to that.
    let mut inside = -1;
    // SAFETY: the handle is checked and owned here, and the job is open as long as `pty.hold`.
    unsafe {
        let opened = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        assert!(!opened.is_null());
        let opened = OwnedHandle::from_raw_handle(opened);
        done(IsProcessInJob(opened.as_raw_handle(), pty.hold._job.as_raw_handle(), &raw mut inside)).unwrap();
    }
    pty.hold.hang_up();
    pty.wait.done();
    drop(pty.hold);
    sleep(Duration::from_secs(1));
    let lives = nova_first::programs().unwrap().iter().any(|it| it.0 == id);
    _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    assert_eq!((lives, inside), (true, 0), "it lives, and is in no job of the shell");
}
