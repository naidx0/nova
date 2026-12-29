//! Taking Nova off this computer. One question from the system itself, because no window of ours stays for it.

use std::path::Path;

use nova_setup::Home;

const TOO: &str = "Delete my work too, with the keys and passwords that Nova keeps. This cannot be undone.";

/// For the settings: how much work there is, and what is lost with it.
pub(super) fn with_the_work(work: &Path) -> (String, String) {
    (
        size(work),
        format!(
            "With the keys and passwords that Nova keeps. This cannot be undone.{}",
            copies(work).replace("\n\n", " ")
        ),
    )
}

fn size(work: &Path) -> String {
    nova_desk::words::size(large(work))
}

fn copies(work: &Path) -> String {
    let copies = std::fs::read_dir(work.join("copies")).into_iter().flatten().count();
    match copies {
        0 => String::new(),
        1 => "\n\nIn it is a copy of a project that a helper worked in. What it changed may not be in the project yet."
            .into(),
        n => format!(
            "\n\nIn it are {n} copies of projects that helpers worked in. What they changed may not be in the projects yet."
        ),
    }
}

/// What goes, what stays and where, and what would be lost with the work.
fn asks_what(work: &Path) -> String {
    let (is, copies) = (size(work), copies(work));
    format!(
        "Nova goes from this computer, and what agents are doing now stops.\n\nYour work stays in {} ({is}), and so do the \
         keys and passwords that Nova keeps. All is there again if Nova comes back.{copies}",
        work.display()
    )
}

/// What lies outside of the folder of work, and goes with it.
pub fn keys(folder: &Path) -> std::io::Result<()> {
    nova_host::forget(folder, &super::sites()).map_err(std::io::Error::other)?;
    // There is only one for all of this computer.
    #[cfg(windows)]
    if !nova_setup::Places::is_try() {
        nova_pages::hello_goes();
    }
    #[cfg(target_os = "macos")]
    if let Some(library) =
        library(folder, std::env::home_dir().as_deref(), account().as_deref(), nova_setup::Places::is_try())
    {
        pages_go(&library)?;
    }
    Ok(())
}

/// The home of who is signed in, whatever this program was told is its home.
#[cfg(target_os = "macos")]
fn account() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: the system's own record, read before anybody asks for another one. Nothing else here asks.
    let dir = unsafe {
        let one = libc::getpwuid(libc::getuid()).as_ref()?;
        std::ffi::CStr::from_ptr(one.pw_dir.as_ref()?)
    };
    Some(std::ffi::OsStr::from_bytes(dir.to_bytes()).into())
}

/// Where the sign-ins of the pages lie that go with the work in `folder`. In the person's own home that is so for their
/// installed Nova alone. A try has a home beside its places, or it takes nothing.
#[cfg(target_os = "macos")]
fn library(folder: &Path, home: Option<&Path>, account: Option<&Path>, is_try: bool) -> Option<std::path::PathBuf> {
    let real = |it: &Path| it.canonicalize().ok();
    // One that this program may not even look at still has its name, and is not this home, which it may.
    let account = real(account?).unwrap_or(account?.into());
    let (home, around) = (real(home?)?, real(folder.parent()?)?);
    let library = home.join("Library");
    let its = if is_try {
        home != account && home.parent() == around.parent()
    } else {
        home == account && around == library.join("Application Support")
    };
    its.then_some(library)
}

/// All files in it. A link leads somewhere else and is not followed.
fn large(folder: &Path) -> u64 {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let of = |it: std::fs::DirEntry| match it.metadata() {
        Ok(is) if is.is_dir() => large(&it.path()),
        Ok(is) => is.len(),
        Err(_) => 0,
    };
    all.map(of).sum()
}

pub fn off(home: &Home, quiet: bool, work: bool) -> Result<(), String> {
    let work = if quiet { Some(work) } else { asks("Take Nova off?", &asks_what(&home.places.data)) };
    let Some(work) = work else { return Ok(()) };
    home.off(work, keys).map_err(|why| format!("Something stood in the way: {why}. You can try again."))?;
    crate::windows::forget();
    leave_only_work();
    Ok(())
}

pub(super) fn leave_only_work() {
    if let Some(shaders) = crate::start::shaders() {
        leave_nothing(&shaders);
    }
}

/// What a Mac keeps for the pages in Nova, their sign-ins among it, under the name of the packed app.
#[cfg(any(test, target_os = "macos"))]
fn pages_go(library: &Path) -> std::io::Result<()> {
    for of in ["WebKit", "Caches", "HTTPStorages"] {
        std::fs::remove_dir_all(library.join(of).join("app.trysequence.nova"))
            .or_else(|why| if why.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(why) })?;
    }
    Ok(())
}

/// What lies outside of Nova's own places and can be made again: the shaders, and what the kit writes down for whoever
/// looks for a fault. It names that folder `Nova`, as an earlier program may have done, so only its own files go.
fn leave_nothing(shaders: &Path) {
    let _ = std::fs::remove_dir_all(shaders);
    let mac = shaders.ancestors().nth(2).filter(|_| cfg!(target_os = "macos"));
    let logs = mac.map_or_else(|| shaders.with_file_name("Nova").join("Logs"), |library| library.join("Logs/Nova"));
    for it in std::fs::read_dir(&logs).into_iter().flatten().flatten() {
        if it.file_name() == "crashes" {
            let _ = std::fs::remove_dir_all(it.path());
        } else if it.file_name().to_string_lossy().starts_with("nova-window") {
            let _ = std::fs::remove_file(it.path());
        }
    }
    // Both stay when something else is in them.
    let _ = std::fs::remove_dir(&logs).and_then(|()| logs.parent().map_or(Ok(()), std::fs::remove_dir));
}

#[cfg(windows)]
fn show(title: &str, words: &str, how: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IDOK, MB_SETFOREGROUND, MessageBoxW};
    use windows::core::HSTRING;
    // SAFETY: both texts end with a zero and live until it comes back.
    let said = unsafe { MessageBoxW(None, &HSTRING::from(words), &HSTRING::from(title), how | MB_SETFOREGROUND) };
    said == IDOK
}

/// Nothing: it stays. Else whether the work goes too. Enter alone takes nothing off.
#[cfg(windows)]
fn asks(title: &str, words: &str) -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{MB_DEFBUTTON2, MB_ICONWARNING, MB_OKCANCEL};
    // Where the newer question is missing nothing is offered.
    chosen(title, words)
        .unwrap_or_else(|| show(title, words, MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2).then_some(false))
}

/// The question with a choice of its own under it, which is off.
#[cfg(windows)]
fn chosen(title: &str, words: &str) -> Option<Option<bool>> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Controls::{
        TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_WARNING_ICON, TDCBF_CANCEL_BUTTON,
        TDF_ALLOW_DIALOG_CANCELLATION, TDF_SIZE_TO_CONTENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};
    use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, s, w};
    type Ask = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    let (title, words, too) = (HSTRING::from(title), HSTRING::from(words), HSTRING::from(TOO));
    let button = [TASKDIALOG_BUTTON { nButtonID: IDOK.0, pszButtonText: w!("Take off") }];
    let how = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: HWND::default(),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_WARNING_ICON },
        pszContent: PCWSTR(words.as_ptr()),
        cButtons: 1,
        pButtons: button.as_ptr(),
        nDefaultButton: IDCANCEL.0,
        pszVerificationText: PCWSTR(too.as_ptr()),
        ..Default::default()
    };
    let (mut said, mut work) = (0, BOOL(0));
    // SAFETY: the function has this shape since Windows Vista, all texts end with a zero, and all of it lives until it
    // comes back. It is looked up because only a program with our manifest finds it.
    unsafe {
        let ask = GetProcAddress(LoadLibraryW(w!("comctl32.dll")).ok()?, s!("TaskDialogIndirect"))?;
        let ask: Ask = std::mem::transmute(ask);
        ask(&how, &mut said, std::ptr::null_mut(), &mut work).ok().ok()?;
    }
    Some((said == IDOK.0).then(|| work.as_bool()))
}

/// Why there is no window. Whoever pressed an icon reads nothing else.
#[cfg(windows)]
pub fn trouble(words: &str) {
    eprintln!("{words}");
    show("Nova", words, windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR);
}

/// Elsewhere the system takes programs off by itself, and only a terminal comes here.
#[cfg(not(windows))]
fn asks(title: &str, words: &str) -> Option<bool> {
    eprintln!("{title} {words}\n\nSay it again with --quiet to do it, and with --quiet --work for this as well: {TOO}");
    None
}

#[cfg(not(windows))]
pub fn trouble(words: &str) {
    eprintln!("{words}");
    // What a walk opens stands in front of nobody.
    #[cfg(all(target_os = "macos", not(any(test, feature = "harness"))))]
    nova_windows::says(words);
}

#[test]
fn only_our_own_goes_out_of_a_folder_that_others_may_have() {
    let base = tempfile::tempdir().unwrap();
    let shaders = base.path().join(if cfg!(target_os = "macos") { "Caches/nova-shaders" } else { "nova-shaders" });
    let logs = base.path().join(if cfg!(target_os = "macos") { "Logs/Nova" } else { "Nova/Logs" });
    std::fs::create_dir_all(shaders.join("0.1.0")).unwrap();
    std::fs::create_dir_all(logs.join("crashes")).unwrap();
    std::fs::write(logs.join("nova-window.log"), "").unwrap();
    std::fs::write(logs.join("theirs.log"), "").unwrap();
    leave_nothing(&shaders);
    let left: Vec<_> = std::fs::read_dir(&logs).unwrap().map(|it| it.unwrap().file_name()).collect();
    assert_eq!(left, ["theirs.log"]);
    assert!(!shaders.exists());
    std::fs::remove_file(logs.join("theirs.log")).unwrap();
    leave_nothing(&shaders);
    assert!(!logs.exists());
}

#[test]
fn with_the_work_goes_what_a_mac_keeps_for_our_pages_and_for_nobody_else() {
    let library = tempfile::tempdir().unwrap();
    let there = |name: &str| library.path().join(name);
    for name in ["WebKit/app.trysequence.nova", "Caches/app.trysequence.nova", "WebKit/another"] {
        std::fs::create_dir_all(there(name).join("in")).unwrap();
    }
    pages_go(library.path()).unwrap();
    assert!(
        !there("WebKit/app.trysequence.nova").exists()
            && !there("Caches/app.trysequence.nova").exists()
            && there("WebKit/another/in").exists()
    );
    pages_go(library.path()).unwrap();
}

/// The person's own Nova keeps its sign-ins there.
#[cfg(target_os = "macos")]
#[test]
fn a_try_never_reaches_into_the_home_of_the_person() {
    let base = tempfile::tempdir().unwrap();
    let base = base.path().canonicalize().unwrap();
    let (me, own) = (base.join("Users/me"), base.join("walk"));
    let folders = [
        me.join("Library/Application Support"),
        me.join("try"),
        me.join("dev/try"),
        base.join("Users/try"),
        own.join("mac"),
        own.join("home"),
        base.join("elsewhere"),
    ];
    folders.iter().for_each(|it| std::fs::create_dir_all(it).unwrap());
    std::os::unix::fs::symlink(&me, base.join("Users/also-me")).unwrap();
    let of = |places: &Path, home: &Path, is_try| {
        library(&places.join("app.trysequence.nova-goes"), Some(home), Some(&me), is_try)
    };
    for is_try in [true, false] {
        for places in &folders[1..] {
            for home in [&me, &base.join("Users/also-me")] {
                assert_eq!(of(places, home, is_try), None, "{places:?} {is_try}");
            }
        }
    }
    assert_eq!(of(&folders[0], &me, true), None);
    assert_eq!(of(&base.join("elsewhere"), &own.join("home"), true), None, "a home that is not its own");
    assert_eq!(of(&folders[0], &own.join("home"), false), None, "a real one that was told of another home");
    assert_eq!(of(&own.join("mac"), &own.join("home"), true), Some(own.join("home/Library")));
    assert_eq!(of(&folders[0], &me, false), Some(me.join("Library")));
    // A walk is kept out of the person's home, so that one cannot even be looked at.
    let kept_out = base.join("Users/nobody-may-look");
    assert_eq!(
        library(&own.join("mac/app.trysequence.nova"), Some(&own.join("home")), Some(&kept_out), true),
        Some(own.join("home/Library"))
    );
    // This very test, with the home that it was started with.
    let mine = account().unwrap();
    assert_eq!(
        library(&own.join("mac/app.trysequence.nova"), std::env::home_dir().as_deref(), Some(&mine), false),
        None
    );
}

#[test]
fn it_says_where_the_work_stays_and_how_much_it_is() {
    let work = tempfile::tempdir().unwrap();
    assert!(asks_what(work.path()).contains("(under 1 MB)"));
    std::fs::create_dir(work.path().join("pages")).unwrap();
    std::fs::write(work.path().join("nova.db"), vec![0; 2_000_000]).unwrap();
    std::fs::write(work.path().join("pages/one"), vec![0; 1_400_000]).unwrap();
    let says = asks_what(work.path());
    assert!(says.contains(&format!("stays in {} (3 MB)", work.path().display())), "{says}");
    assert!(!says.contains("copies"), "{says}");
    for name in ["one", "two"] {
        std::fs::create_dir_all(work.path().join("copies").join(name)).unwrap();
    }
    assert!(asks_what(work.path()).contains("2 copies of projects"));
}
