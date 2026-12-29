//! Makes the extension and our program known to Chrome, only when the person asks for it. The folder of the extension
//! is loaded by hand; Chrome lets no program do that.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::{ID, room};

const FILES: [(&str, &[u8]); 3] = [
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("lend.js", include_bytes!("../extension/lend.js")),
    ("nova.png", include_bytes!("../extension/nova.png")),
];
/// What the extension calls us by.
pub const NAME: &str = "work.nova.chrome";

/// Writes the extension into Nova's folder and tells Chrome which program it may start. Gives the folder to load.
/// `name` is `NAME`, or a test's own: that one is told to Chromium, which the browsers of tests ask, and never to the
/// Chrome of the person.
pub fn introduce(folder: &Path, program: &Path, name: &str) -> io::Result<PathBuf> {
    let folder = std::path::absolute(folder)?;
    let extension = room(&folder).join("extension");
    std::fs::create_dir_all(&extension)?;
    for (file, words) in FILES {
        let words = if file == "lend.js" && name != NAME {
            String::from_utf8_lossy(words).replace(NAME, name).into_bytes()
        } else {
            words.to_vec()
        };
        std::fs::write(extension.join(file), words)?;
    }
    let host = json!({
        "name": name,
        "description": "Nova",
        "path": std::path::absolute(program)?,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{ID}/")],
    });
    let words = serde_json::to_vec_pretty(&host)?;
    system::tell(&room(&folder).join("host.json"), &words, name)?;
    Ok(extension)
}

/// Chrome knows our program.
pub fn is_known(name: &str) -> bool {
    system::is_told(name)
}

/// Chrome forgets our program. The extension stays until the person takes it out, and can do nothing.
pub fn forget(name: &str) -> io::Result<()> {
    system::forget(name)
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::path::Path;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
    };

    pub fn place(name: &str) -> String {
        let browser = if name == super::NAME { r"Google\Chrome" } else { "Chromium" };
        format!(r"Software\{browser}\NativeMessagingHosts\{name}")
    }

    fn key(name: &str) -> Vec<u16> {
        wide(&place(name))
    }

    fn wide(words: &str) -> Vec<u16> {
        words.encode_utf16().chain([0]).collect()
    }

    fn check(error: u32) -> io::Result<()> {
        if error == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(error as i32)) }
    }

    pub fn tell(place: &Path, words: &[u8], name: &str) -> io::Result<()> {
        nova_first::whole(place, words)?;
        let (key, place) = (key(name), wide(&place.to_string_lossy()));
        let long = size_of_val(&place[..]) as u32;
        // SAFETY: both texts end with a zero and live through the call; `long` is in bytes.
        check(unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), null_mut(), REG_SZ, place.as_ptr().cast(), long)
        })
    }

    pub fn is_told(name: &str) -> bool {
        let (key, none) = (key(name), null_mut());
        // SAFETY: the name ends with a zero, and nothing is asked for but whether it is there.
        let error = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), null_mut(), RRF_RT_REG_SZ, none, null_mut(), null_mut())
        };
        error == ERROR_SUCCESS
    }

    pub fn forget(name: &str) -> io::Result<()> {
        // SAFETY: the name ends with a zero. The key is ours alone.
        match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key(name).as_ptr()) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            error => check(error),
        }
    }
}

/// Chrome looks for a file of this name in its own folder.
#[cfg(not(windows))]
mod system {
    use std::io;
    use std::path::{Path, PathBuf};

    /// Under the home folder.
    pub fn place(name: &str) -> String {
        let browser = match (cfg!(target_os = "macos"), name == super::NAME) {
            (true, true) => "Library/Application Support/Google/Chrome",
            (true, false) => "Library/Application Support/Chromium",
            (false, true) => ".config/google-chrome",
            (false, false) => ".config/chromium",
        };
        format!("{browser}/NativeMessagingHosts/{name}.json")
    }

    fn file(name: &str) -> Option<PathBuf> {
        Some(std::env::home_dir()?.join(place(name)))
    }

    pub fn tell(_: &Path, words: &[u8], name: &str) -> io::Result<()> {
        let place = file(name).ok_or(io::ErrorKind::NotFound)?;
        place.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        nova_first::whole(&place, words)
    }

    pub fn is_told(name: &str) -> bool {
        file(name).is_some_and(|it| it.is_file())
    }

    pub fn forget(name: &str) -> io::Result<()> {
        match file(name).map(std::fs::remove_file) {
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No test leaves anything, not even for a moment, among the settings of the Chrome of whoever runs it.
    #[test]
    fn only_the_real_name_stands_where_the_persons_chrome_looks() {
        let place = |name: &str| system::place(name).replace(['\\', '/'], " ").to_lowercase();
        let of_the_person = |name: &str| place(name).contains("google");
        assert!(of_the_person(NAME), "{}", place(NAME));
        for name in ["work.nova.test1", "work.nova.demo1", "work.nova.chrome1", "work.nova", ""] {
            assert!(!of_the_person(name) && place(name).contains("chromium"), "{}", place(name));
        }
    }
}
