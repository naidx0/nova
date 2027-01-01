//! Where a browser is, as Windows itself starts it by its name, the sign that lies in its program, and the folder that it
//! saves into.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_SUCCESS, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::{
    ExtractIconExW, FOLDERID_Downloads, IShellItemImageFactory, KF_FLAG_DONT_VERIFY, SHCreateItemFromParsingName,
    SHGetKnownFolderPath, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, PCWSTR};

use crate::programs::Sign;

/// Also one that the person has put on another disk.
pub fn downloads() -> Option<PathBuf> {
    // SAFETY: the words are read before they are given back, once.
    unsafe {
        let says = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, None).ok()?;
        let folder = says.to_hstring().to_os_string();
        CoTaskMemFree(Some(says.as_ptr().cast()));
        Some(folder.into())
    }
}

pub fn usual() -> Option<String> {
    super::page::program_for("https://nova.invalid/")
}

pub fn place(browser: &str) -> Option<PathBuf> {
    let program = match browser {
        "Chrome" => "chrome.exe",
        "Edge" => "msedge.exe",
        "Brave" => "brave.exe",
        _ => return None,
    };
    let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{program}"));
    // What the person put there for themselves goes before what everybody here has.
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let mut says = [0u16; 1024];
        let mut long = size_of_val(&says) as u32;
        // SAFETY: the room and its size belong together, and both outlive the call.
        let had = unsafe {
            RegGetValueW(
                root,
                &key,
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(says.as_mut_ptr().cast()),
                Some(&mut long),
            )
        };
        let words = says.get(..long as usize / 2).filter(|_| had == ERROR_SUCCESS)?;
        let words = String::from_utf16_lossy(words);
        let at = PathBuf::from(words.trim_end_matches('\0').trim_matches('"'));
        at.is_absolute().then_some(at)
    })
}

/// The system's own things need to be told that this thread uses them, and that it is over.
struct Shell(bool);

impl Shell {
    fn new() -> Self {
        // SAFETY: undone below, when it was done.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: once for the one time above.
            unsafe { CoUninitialize() };
        }
    }
}

pub fn sign(program: &Path, side: u32) -> Option<Sign> {
    let wide = i32::try_from(side).ok().filter(|it| (1..=256).contains(it))?;
    let path = HSTRING::from(program);
    // SAFETY: with -1 it only counts, and writes nowhere.
    if unsafe { ExtractIconExW(&path, -1, None, None, 0) } == 0 {
        return None;
    }
    let _shell = Shell::new();
    // SAFETY: the path outlives the calls, and the picture is ours until it is given back below.
    unsafe {
        let its: IShellItemImageFactory = SHCreateItemFromParsingName(&path, None).ok()?;
        let picture = its.GetImage(SIZE { cx: wide, cy: wide }, SIIGBF_ICONONLY).ok()?;
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            // From the top.
            biHeight: -wide,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut dots = vec![0u8; side as usize * side as usize * 4];
        let memory = CreateCompatibleDC(None);
        let lines = GetDIBits(memory, picture, 0, side, Some(dots.as_mut_ptr().cast()), &mut about, DIB_RGB_COLORS);
        let _ = DeleteDC(memory);
        let _ = DeleteObject(picture.into());
        // Of some pictures it gives the colours whole, and then one of them is more than what covers.
        let whole = dots.as_chunks::<4>().0.iter().any(|dot| dot[..3].iter().any(|it| *it > dot[3]));
        if whole {
            for dot in dots.as_chunks_mut::<4>().0 {
                let covers = u16::from(dot[3]);
                dot[..3].iter_mut().for_each(|it| *it = (u16::from(*it) * covers / 255) as u8);
            }
        }
        // It says blue, green, red.
        dots.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot.swap(0, 2));
        (lines == wide).then_some(Sign { side, dots })
    }
}
