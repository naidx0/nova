//! The programs of the start menu, and opening one of them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ELEVATION_REQUIRED, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IPersistFile, STGM_READ,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW, WaitForInputIdle,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, LSFW_LOCK, LSFW_UNLOCK, LockSetForegroundWindow, SW_SHOWNOACTIVATE, SetForegroundWindow,
};
use windows::core::{HSTRING, Interface, Owned, PWSTR};

use super::list::{path, process, window};
use crate::{Installed, WindowId, one_by_one};

/// Folders in the start menu that are deeper hold nothing that a person opens.
const DEEP: usize = 4;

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

pub fn installed() -> Vec<Installed> {
    let folders = [&FOLDERID_Programs, &FOLDERID_CommonPrograms];
    inside(&folders.into_iter().filter_map(known).collect::<Vec<_>>())
}

fn known(folder: &windows::core::GUID) -> Option<PathBuf> {
    // SAFETY: the words are the system's until they are given back here.
    unsafe {
        let it = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let words = it.to_string().ok();
        CoTaskMemFree(Some(it.as_ptr().cast()));
        Some(words?.into())
    }
}

/// Each program once. That of the person comes before that of everybody.
fn inside(folders: &[PathBuf]) -> Vec<Installed> {
    let _com = Com::new();
    let mut files = vec![];
    folders.iter().for_each(|it| links(it, DEEP, &mut files));
    let mut all: Vec<Installed> = vec![];
    for file in files {
        let Some(link) = read(&file) else { continue };
        let runs = link.runs.to_string_lossy().to_lowercase();
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let exe = link.runs.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        // What takes a program away stands beside it, and Nova is open.
        let not = exe.starts_with("unins") || name.to_lowercase().contains("uninstall") || exe == "nova.exe";
        let known = |it: &Installed| {
            it.name.eq_ignore_ascii_case(&name) && it.runs.to_string_lossy().eq_ignore_ascii_case(&runs)
        };
        if runs.ends_with(".exe") && !not && link.runs.is_file() && !all.iter().any(known) {
            all.push(Installed { name, file, runs: link.runs, whole: !one_by_one(&exe) });
        }
    }
    all
}

fn links(folder: &Path, deep: usize, into: &mut Vec<PathBuf>) {
    let mut there: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|it| it.path()).collect();
    there.sort();
    for it in there {
        if it.extension().is_some_and(|it| it.eq_ignore_ascii_case("lnk")) {
            into.push(it);
        } else if deep > 0 && it.is_dir() {
            links(&it, deep - 1, into);
        }
    }
}

struct Link {
    runs: PathBuf,
    with: String,
    at: String,
}

/// COM has to be on this thread.
fn read(file: &Path) -> Option<Link> {
    let words = |it: &[u16]| String::from_utf16_lossy(it.split(|it| *it == 0).next().unwrap_or_default());
    let (mut runs, mut with, mut at) = ([0; 1024], [0; 4096], [0; 1024]);
    // SAFETY: an object of this thread, and buffers of ours whose length goes along with them.
    unsafe {
        let it: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        it.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(file), STGM_READ).ok()?;
        it.GetPath(&mut runs, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0).ok()?;
        it.GetArguments(&mut with).ok()?;
        it.GetWorkingDirectory(&mut at).ok()?;
    }
    Some(Link { runs: words(&runs).into(), with: words(&with), at: words(&at) })
}

/// Not through the shell: that would put the question for admin rights before the person. This says that it needs them.
pub fn starts(it: &Installed) -> Result<(), String> {
    let link = {
        let _com = Com::new();
        read(&it.file)
    };
    // It may have changed since the person read its name.
    let link = link.filter(|link| link.runs == it.runs).ok_or_else(|| format!("{} is not there any more.", it.name))?;
    let mut line: Vec<_> = format!("\"{}\" {}\0", link.runs.display(), link.with).encode_utf16().collect();
    let at = Some(PathBuf::from(link.at)).filter(|it| it.is_dir());
    let at = at.or_else(|| link.runs.parent().map(Path::to_owned)).unwrap_or_default();
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        // Behind what the person does. A program can come to the front by itself all the same.
        wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
        ..Default::default()
    };
    let mut made = PROCESS_INFORMATION::default();
    let front = Front::new();
    // SAFETY: the line can be written to, all words end and live through the call, nothing is handed down, and both handles
    // are ours to close.
    let done = unsafe {
        let done = CreateProcessW(
            &HSTRING::from(link.runs.as_path()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            &HSTRING::from(at.as_path()),
            &start,
            &mut made,
        );
        if done.is_ok() {
            let _both = [made.hThread, made.hProcess].map(|it: HANDLE| Owned::new(it));
            front.stays(made.hProcess, made.dwProcessId);
        }
        done
    };
    done.map_err(|why| {
        if why.code() == ERROR_ELEVATION_REQUIRED.to_hresult() {
            format!("{} runs with admin rights, so Nova cannot reach it.", it.name)
        } else {
            format!("{} did not open: {}", it.name, why.message())
        }
    })
}

/// What the person had in front of them when a program was opened for an agent.
struct Front {
    window: HWND,
    since: u32,
}

impl Front {
    fn new() -> Self {
        // SAFETY: two questions, and a wish that Windows grants to the program in front. That is Nova when they pressed there.
        unsafe {
            let _ = LockSetForegroundWindow(LSFW_LOCK);
            Self { window: GetForegroundWindow(), since: GetTickCount() }
        }
    }

    /// Many come to the front by themselves with their first window, whatever they are told. Then what was there comes back,
    /// unless the person touched something meanwhile: it can be that they want it.
    fn stays(&self, runs: HANDLE, process_of: u32) {
        const OPENS: u32 = 10_000;
        // SAFETY: questions, and a wish.
        unsafe {
            WaitForInputIdle(runs, OPENS);
            for _ in 0..40 {
                let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
                let _ = GetLastInputInfo(&mut last);
                if self.window.is_invalid()
                    || last.dwTime.wrapping_sub(self.since) < u32::MAX / 2 && last.dwTime != self.since
                {
                    break;
                }
                if process(GetForegroundWindow()) == process_of {
                    let _ = LockSetForegroundWindow(LSFW_UNLOCK);
                    let _ = SetForegroundWindow(self.window);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        // SAFETY: a wish.
        let _ = unsafe { LockSetForegroundWindow(LSFW_UNLOCK) };
    }
}

/// Many begin with a small program that opens the right one, which lies in a folder beside it.
pub fn is_of(id: WindowId, it: &Installed) -> bool {
    path(process(window(id))).is_some_and(|runs| belongs(Path::new(&runs), &it.runs))
}

fn belongs(runs: &Path, to: &Path) -> bool {
    let small = |it: &Path| PathBuf::from(it.to_string_lossy().to_lowercase());
    let (runs, to) = (small(runs), small(to));
    let system = std::env::var_os("SystemRoot").map(|it| small(Path::new(&it)));
    // The folder of the system has a hundred programs in it.
    let own = |it: &&Path| system.as_ref().is_none_or(|system| !it.starts_with(system));
    runs == to || to.parent().filter(own).is_some_and(|it| runs.starts_with(it))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE};
    use windows::core::w;

    use super::*;

    fn link(file: &Path, runs: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let _com = Com::new();
        // SAFETY: an object of this thread.
        unsafe {
            let it: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            it.SetPath(&HSTRING::from(runs)).unwrap();
            it.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(file), true).unwrap();
        }
    }

    #[test]
    fn a_program_of_the_start_menu_opens_behind_what_the_person_does_and_is_known_by_its_file() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let folder = tempfile::tempdir().unwrap();
        let mine = folder.path().join("mine");
        let all = folder.path().join("all");
        link(&mine.join("Tools").join("Letters.lnk"), &system.join("charmap.exe"));
        link(&all.join("Letters.lnk"), &system.join("charmap.exe"));
        link(&all.join("Prompt.lnk"), &system.join("cmd.exe"));
        link(&all.join("Uninstall Letters.lnk"), &system.join("charmap.exe"));
        link(&all.join("Read me.lnk"), &system.join("drivers\\etc\\hosts"));
        link(&all.join("Gone.lnk"), &folder.path().join("gone.exe"));
        let all = inside(&[mine, all]);
        assert_eq!(
            all.iter().map(|it| (&*it.name, it.whole)).collect::<Vec<_>>(),
            [("Letters", true), ("Prompt", false)]
        );

        // SAFETY: a plain window of this thread, which ends with it.
        let front = unsafe {
            let (more, style) = (WINDOW_EX_STYLE::default(), WS_OVERLAPPEDWINDOW | WS_VISIBLE);
            let it = CreateWindowExW(more, w!("STATIC"), w!("Mine"), style, 9, 9, 300, 200, None, None, None, None);
            let it = it.unwrap();
            let _ = SetForegroundWindow(it);
            it
        };
        // SAFETY: a question.
        assert_eq!(unsafe { GetForegroundWindow() }, front, "the person has something in front of them");
        let before: Vec<_> = crate::win::open().iter().map(|it| it.id).collect();
        starts(&all[0]).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let new = loop {
            let new = crate::win::open().into_iter().find(|it| !before.contains(&it.id) && is_of(it.id, &all[0]));
            if let Some(new) = new {
                break new;
            }
            assert!(Instant::now() < until, "it opened no window");
            std::thread::sleep(Duration::from_millis(100));
        };
        let of_other = is_of(new.id, &all[1]);
        // SAFETY: a question, and the end of a program that this test began.
        let now = unsafe {
            let now = GetForegroundWindow();
            let it = Owned::new(OpenProcess(PROCESS_TERMINATE, false, process(window(new.id))).unwrap());
            TerminateProcess(*it, 0).unwrap();
            now
        };
        assert!(new.of.is_some() && !of_other);
        assert!(now == front, "it lies behind");
    }

    #[test]
    fn what_a_small_program_opens_from_its_own_folder_belongs_to_it() {
        let is = |runs: &str, to: &str| belongs(Path::new(runs), Path::new(to));
        assert!(is(r"C:\Users\one\Chat\app-4.1\Chat.exe", r"C:\users\one\chat\Chat.exe"));
        assert!(is(r"C:\Office\EXCEL.EXE", r"C:\Office\excel.exe"));
        assert!(!is(r"C:\Users\one\Other\Chat.exe", r"C:\Users\one\Chat\Chat.exe"));
        let system = std::env::var("SystemRoot").unwrap();
        assert!(!is(&format!(r"{system}\System32\mmc.exe"), &format!(r"{system}\System32\charmap.exe")));
    }

    #[test]
    fn a_shortcut_that_goes_elsewhere_since_opens_nothing() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Letters.lnk");
        link(&file, &system.join("charmap.exe"));
        let it = inside(&[folder.path().into()]).remove(0);
        link(&file, &system.join("cmd.exe"));
        assert_eq!(starts(&it).unwrap_err(), "Letters is not there any more.");
    }
}
