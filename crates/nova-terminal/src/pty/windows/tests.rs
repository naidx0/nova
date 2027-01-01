use super::*;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        JobObjects::IsProcessInJob,
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

#[test]
fn cmd_reads_a_quoted_command_and_its_second_part() {
    let shell = Shell::of(Some(r#"cmd /d /c echo "one  two" && exit /b 42"#), None);
    let pty = start(&shell, Size { cols: 80, rows: 24 }).unwrap();
    assert_eq!(pty.wait.done(), Some(42));
}

/// PowerShell 7 comes from the Store of Windows on many computers. There the first terminal opened, and as long as it was open
/// no other one: "Access is denied".
#[test]
fn a_second_program_of_the_store_opens_beside_the_first() {
    let store = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Microsoft/WindowsApps");
    // How winget ends is its own matter: two at once can get in each other's way.
    let known: [(_, &[&str], _); 2] =
        [("pwsh.exe", &["-NoProfile", "-Command", "exit 42"], Some(42)), ("winget.exe", &["--version"], None)];
    let mut tried = 0;
    for (name, args, code) in known {
        let (program, args) = (store.join(name), args.iter().map(OsString::from).collect());
        if !program.is_file() {
            continue;
        }
        let shell = Shell { program, args, login: false, folder: None, word: None };
        let opens = || start(&shell, Size { cols: 80, rows: 24 }).unwrap_or_else(|no| panic!("{name}: {no}"));
        let (first, second) = (opens(), opens());
        let within = |it: &Pty, of: &Pty| {
            let mut inside = -1;
            let (process, job) = (it.hold.process.as_raw_handle(), of.hold._job.as_raw_handle());
            // SAFETY: both handles are open as long as the two are borrowed.
            done(unsafe { IsProcessInJob(process, job, &raw mut inside) }).unwrap();
            inside
        };
        let each = [within(&first, &first), within(&second, &second), within(&first, &second), within(&second, &first)];
        assert_eq!(each, [1, 1, 0, 0], "{name}: each is in its own job");
        for pty in [first, second] {
            let mut output = pty.output;
            std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
            let ended = pty.wait.done();
            assert!(code.is_none() || ended == code, "{name} ended with {ended:?}");
        }
        tried += 1;
    }
    assert!(tried > 0 || std::env::var_os("CI").is_none(), "nothing of the Store is on this computer");
}

/// Only those begin asleep. A folder can have that name without being one of Windows.
#[test]
fn what_lies_in_a_folder_of_that_name_is_not_of_the_store_by_that() {
    let folder = std::env::temp_dir().join(format!("nova-store-{}/WindowsApps", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (own, name) = (folder.join("cmd.exe"), folder.join("name.exe"));
    std::fs::copy(std::env::var_os("COMSPEC").unwrap(), &own).unwrap();
    std::fs::write(&name, "").unwrap();
    let packed = PathBuf::from("C:/Program Files/windowsapps/Microsoft.PowerShell_7.7.1.0_x64__8wekyb3d8bbwe/pwsh.exe");
    let each = [&own, &name, &packed].map(|it| of_the_store(it));
    std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    assert_eq!(each, [false, true, true]);
}

/// Not a test: the program that `a_shell_that_only_begins_ends_with_nova` ends in the middle.
#[test]
fn begins_shells_and_is_killed() {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let Some(begun) = std::env::var("NOVA_BEGINS_SHELLS").ok().and_then(|it| it.parse().ok()) else {
        return;
    };
    let (says, said) = std::sync::mpsc::channel();
    for says in std::iter::repeat_n(says, 12) {
        std::thread::spawn(move || {
            says.send(start(&Shell::of(Some("cmd /d /q"), None), Size { cols: 152, rows: 33 }).unwrap())
        });
    }
    let all: Vec<_> = said.iter().take(begun).collect();
    assert_eq!(all.len(), begun);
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
    // The first ones when all twelve have begun, the others in the middle of that.
    let kills = |n| {
        let mut nova = std::process::Command::new(&me)
            .args(["--exact", "pty::windows::tests::begins_shells_and_is_killed"])
            .env("NOVA_BEGINS_SHELLS", if n < 8 { "12" } else { "1" })
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert_eq!(nova.wait().unwrap().code(), Some(7), "it was killed in the middle");
        nova
    };
    // As long as these are held, nobody else gets the number of one. But it can have had one before, and what that
    // started and left behind still names it: a helper of the compiler was counted here. That is older than ours.
    let ended: Vec<_> = (0..16).map(kills).collect();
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
