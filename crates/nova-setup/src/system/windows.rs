use crate::{
    Made, Places, Version,
    now::{patient, taken},
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HWND, LPARAM, WPARAM},
        Storage::{EnhancedStorage::PKEY_AppUserModel_ID, FileSystem::GetDiskFreeSpaceExW},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
                IPersistFile, STGM_READ, StructuredStorage::PROPVARIANT,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentProcessId, OpenProcess,
                PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                PROCESS_TERMINATE, QueryFullProcessImageNameW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                IShellLinkW, PropertiesSystem::IPropertyStore, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
                SetCurrentProcessExplicitAppUserModelID, ShellLink,
            },
            WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE},
        },
    },
    core::{BOOL, HSTRING, Interface, PWSTR},
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

pub const PROGRAM: &str = "Nova.exe";
/// The entry in the list of installed programs. An earlier Nova has other names there.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\app.trysequence.nova";
const LINKS: &str = r"Software\Classes\nova";
/// Which one is taken when another program already has a shortcut of that name.
const SHORTCUTS: [&str; 2] = ["Nova.lnk", "Nova (new).lnk"];
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;

/// Whatever the person does goes first.
pub fn behind(run: &mut Command) {
    run.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
}

/// The file that runs.
pub fn exe(program: &Path) -> PathBuf {
    program.into()
}

/// A program here says only its version.
pub fn made(_: &Path) -> Option<Made> {
    None
}

/// Here the door lies inside Nova's own folder.
pub fn ours(_: &Path) -> bool {
    false
}

/// The program that a running file belongs to.
pub fn program(exe: &Path) -> PathBuf {
    exe.into()
}

/// What was fetched is the program itself.
pub fn unpack(file: &Path) -> io::Result<PathBuf> {
    Ok(file.into())
}

/// Only the bytes: a copy by the system would carry along the mark "came from the internet", and the system would ask
/// again about what the person has just allowed.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let part = to.with_extension("part");
    taken(File::open(from)?, &part)?;
    patient(|| fs::rename(&part, to))
}

/// A program that Nova itself fetched or made goes to its place: it is on the disk before it has its name there.
pub fn moves(from: &Path, to: &Path) -> io::Result<()> {
    patient(|| OpenOptions::new().write(true).open(from)?.sync_all())?;
    patient(|| fs::rename(from, to))
}

/// Nothing here says of a file that it runs but its name.
pub fn runs(_: &fs::Metadata) -> bool {
    false
}

/// How many bytes this person may still write to the disk that has this folder.
pub fn room(folder: &Path) -> Option<u64> {
    let mut free = 0;
    // SAFETY: a text that ends with a zero, and a number that lives longer than the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&raw mut free), None, None) }.ok()?;
    Some(free)
}

/// Makes `to` the same program, in one step. Fails while the one that is there runs.
pub fn same(program: &Path, to: &Path) -> io::Result<()> {
    let part = to.with_extension("part");
    remove(&part)?;
    // Two names for one file take the space of one.
    if fs::hard_link(program, &part).is_err() {
        return copy(program, to);
    }
    fs::rename(&part, to)
}

/// A program, or the folder that one was made in.
pub fn remove(program: &Path) -> io::Result<()> {
    let gone = if program.is_dir() { fs::remove_dir_all(program) } else { fs::remove_file(program) };
    gone.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Windows and pins with this name are one program, whichever version is open.
pub fn known_as(places: &Places) {
    // SAFETY: a text that ends with a zero.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(&*places.name)) };
}

/// The system and its version, as one tells it to who looks for a fault. Windows 11 still calls itself 10, its build does not.
pub fn runs_on() -> String {
    let build = LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|it| it.get_string("CurrentBuildNumber"))
        .unwrap_or_default();
    format!("Windows {build}").trim_end().to_owned()
}

/// Tells the system about the door. A shortcut is made only the first time: who threw it away does not want it back.
pub fn place(places: &Places, door: &Path, version: Version, first: bool) -> io::Result<()> {
    if first && let Some(link) = shortcut(places, door) {
        fs::create_dir_all(&places.shortcuts)?;
        write_shortcut(&link, door, &places.name)?;
    }
    let to = |key: &str| format!("{}{key}", places.branch);
    let door_text = door.display();
    let root = places.root.display();
    let size = fs::metadata(door)?.len() / 1024;
    let entry = CURRENT_USER.create(to(ENTRY))?;
    for (name, value) in [
        ("DisplayName", "Nova".to_string()),
        ("DisplayVersion", version.to_string()),
        ("Publisher", "Nova".into()),
        ("DisplayIcon", format!("{door_text}")),
        ("InstallLocation", format!("{root}")),
        ("QuietUninstallString", format!("\"{door_text}\" off --quiet")),
        ("UninstallString", format!("\"{door_text}\" off")),
    ] {
        entry.set_string(name, value)?;
    }
    for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", u32::try_from(size).unwrap_or(u32::MAX))]
    {
        entry.set_u32(name, value)?;
    }
    // Links that belong to another program stay with it.
    let links = to(LINKS);
    let command = format!("\"{door_text}\" \"%1\"");
    let own = format!(r"{links}\shell\open\command");
    if opens(&own).is_none_or(|now| now == command) {
        let key = CURRENT_USER.create(&links)?;
        key.set_string("", "Nova")?;
        key.set_string("URL Protocol", "")?;
        key.create("DefaultIcon")?.set_string("", format!("{door_text}"))?;
        CURRENT_USER.create(own)?.set_string("", command)?;
    }
    if places.branch.is_empty() {
        // SAFETY: this one takes no pointers.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
    Ok(())
}

/// The opposite of `place`. Only what is ours goes.
pub fn displace(places: &Places, door: &Path) -> io::Result<()> {
    for name in SHORTCUTS {
        let link = places.shortcuts.join(name);
        if target(&link).is_some_and(|t| same_path(&t, door)) {
            patient(|| remove(&link))?;
        }
    }
    let to = |key: &str| format!("{}{key}", places.branch);
    let links = to(LINKS);
    if opens(&format!(r"{links}\shell\open\command")) == Some(format!("\"{}\" \"%1\"", door.display())) {
        clear(&links)?;
    }
    clear(&to(ENTRY))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// Where ours goes. Nothing when both names belong to others.
fn shortcut(places: &Places, door: &Path) -> Option<PathBuf> {
    SHORTCUTS
        .iter()
        .map(|name| places.shortcuts.join(name))
        .find(|link| !link.exists() || target(link).is_some_and(|t| same_path(&t, door)))
}

/// COM on this thread for as long as this lives.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: undone by `drop` on this same thread when it was done here.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: see `new`.
            unsafe { CoUninitialize() };
        }
    }
}

fn write_shortcut(link: &Path, door: &Path, name: &str) -> io::Result<()> {
    let _com = Com::new();
    // SAFETY: every text ends with a zero and lives longer than the call; the objects are released before COM is.
    unsafe {
        let it: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        it.SetPath(&HSTRING::from(door))?;
        it.SetDescription(&HSTRING::from("Your agents, pages and terminals in one window"))?;
        let store: IPropertyStore = it.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(name))?;
        store.Commit()?;
        it.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)?;
    }
    Ok(())
}

/// What a shortcut opens.
pub fn target(link: &Path) -> Option<PathBuf> {
    if !link.is_file() {
        return None;
    }
    let _com = Com::new();
    let mut path = [0; 1024];
    // SAFETY: as in `write_shortcut`; the system writes no more than fits into `path`, and ends it with a zero.
    unsafe {
        let it: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        it.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        it.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
    }
    let length = path.iter().position(|c| *c == 0)?;
    Some(OsString::from_wide(&path[..length]).into())
}

/// What a link of this kind starts.
fn opens(key: &str) -> Option<String> {
    CURRENT_USER.open(key).ok()?.get_string("").ok()
}

/// Takes a key away with everything in it.
fn clear(key: &str) -> io::Result<()> {
    match CURRENT_USER.remove_tree(key) {
        Err(e) if e.code().0 != ERROR_FILE_NOT_FOUND.to_hresult().0 => Err(e.into()),
        _ => Ok(()),
    }
}

/// Every other program that runs from this folder: its number and its file.
pub fn running(root: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(root) = fs::canonicalize(root) else { return vec![] };
    let mut all: Vec<u32> = vec![];
    // SAFETY: the list is closed once; `entry` says its own size, as the system wants.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry);
        while more.is_ok() {
            all.push(entry.th32ProcessID);
            more = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    // SAFETY: only asks for a number.
    let me = unsafe { GetCurrentProcessId() };
    let others = all.into_iter().filter(|process| *process != me);
    others.filter_map(|process| Some((process, file_of(process)?))).filter(|(_, exe)| exe.starts_with(&root)).collect()
}

fn file_of(process: u32) -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the handle is closed once; the system writes at most `length` letters.
    unsafe {
        let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let got = QueryFullProcessImageNameW(it, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(it);
        got.ok()?;
    }
    fs::canonicalize(OsString::from_wide(&path[..length as usize])).ok()
}

/// Asks their windows to close, and ends what is still there after `patience`. The engine has no window, so only those
/// that have one are worth waiting for.
pub fn end(root: &Path, patience: Duration) {
    /// Who runs, and who of them has a window.
    type Asked = (Vec<u32>, Vec<u32>);
    unsafe extern "system" fn ask(window: HWND, all: LPARAM) -> BOOL {
        let mut process = 0;
        // SAFETY: `all` is what `end` holds during the whole call.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            let (runs, seen) = &mut *(all.0 as *mut Asked);
            if runs.contains(&process) {
                let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                if IsWindowVisible(window).as_bool() {
                    seen.push(process);
                }
            }
        }
        true.into()
    }
    let mut all: Asked = (running(root).into_iter().map(|it| it.0).collect(), vec![]);
    // SAFETY: `all` lives until the call is over.
    let _ = unsafe { EnumWindows(Some(ask), LPARAM(&raw mut all as isize)) };
    let until = std::time::Instant::now() + patience;
    let mut left = running(root);
    while left.iter().any(|it| all.1.contains(&it.0)) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        left = running(root);
    }
    for (process, _) in left {
        // SAFETY: the handle is closed once, and used only while it is open.
        unsafe {
            if let Ok(it) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, process) {
                let _ = TerminateProcess(it, 1);
                WaitForSingleObject(it, 2000);
                let _ = CloseHandle(it);
            }
        }
    }
}

/// What the door is called while it goes.
pub const GOES: &str = "Nova.gone";

/// A program cannot take its own file away while it runs, but it can give it another name. The system's shell takes
/// that one away a moment later, and the folder if it is empty. Only that name: by then Nova may be here again.
pub fn last(door: &Path, root: &Path) -> io::Result<()> {
    const WORDS: &str = "for /l %i in (1,1,100) do @(if exist \"%NOVA_GOES%\" (del /f /q \"%NOVA_GOES%\") & if exist \"%NOVA_GOES%\" (ping -n 2 127.0.0.1) else (rd \"%NOVA_ROOT%\" & exit))";
    let windows = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let system = Path::new(&windows).join("System32");
    let goes = root.join(GOES);
    patient(|| remove(&goes))?;
    patient(|| fs::rename(door, &goes))?;
    // A null stdout still passes on the caller's other inheritable handles, including its pipes. Pass none.
    let mut env = OsString::from("NOVA_GOES=");
    env.push(goes);
    env.push("\0NOVA_ROOT=");
    env.push(root);
    env.push("\0SystemRoot=");
    env.push(windows);
    let env: Vec<_> = env.encode_wide().chain([0, 0]).collect();
    let mut line: Vec<_> = format!("cmd.exe /d /v:off /c {WORDS}\0").encode_utf16().collect();
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: the command is writable, all strings are terminated and live through the call. Both handles are ours.
    unsafe {
        CreateProcessW(
            &HSTRING::from(system.join("cmd.exe").as_path()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            Some(env.as_ptr().cast()),
            &HSTRING::from(system.as_path()),
            &start,
            &mut process,
        )?;
        let _ = CloseHandle(process.hThread);
        let _ = CloseHandle(process.hProcess);
    }
    Ok(())
}
