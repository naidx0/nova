//! Where a browser is, as the system knows it by its own name for it, and the round sign that lies in its bundle. What the
//! system itself shows for a program is that sign, small, on a white tile.

use std::path::{Path, PathBuf};

use objc2::AnyThread;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::NSString;

use super::icon::painted;
use crate::programs::{Sign, logo};

pub fn usual() -> Option<String> {
    super::page::program_for("https://nova.invalid/")
}

pub fn place(browser: &str) -> Option<PathBuf> {
    let its = match browser {
        "Chrome" => "com.google.Chrome",
        "Arc" => "company.thebrowser.Browser",
        "Edge" => "com.microsoft.edgemac",
        "Brave" => "com.brave.Browser",
        _ => return None,
    };
    let at = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(its))?;
    Some(PathBuf::from(at.path()?.to_string()))
}

pub fn sign(program: &Path, side: u32) -> Option<Sign> {
    let file = NSString::from_str(&logo(program)?.to_string_lossy());
    let dots = painted(&*NSImage::initWithContentsOfFile(NSImage::alloc(), &file)?, side)?;
    let bytes = dots.bitmapData();
    // One that has less than was asked for comes as it is: larger it would only be a blurred one.
    let side = u32::try_from(dots.pixelsWide()).ok()?;
    let long = side as usize * side as usize * 4;
    if bytes.is_null() || dots.pixelsHigh() != side as isize || dots.bytesPerRow() != side as isize * 4 {
        return None;
    }
    // SAFETY: the room of the picture, which lives until the end of this.
    Some(Sign { side, dots: unsafe { std::slice::from_raw_parts(bytes, long) }.to_vec() })
}
