//! Where a browser is, as the system knows it by its own name for it, and the sign that lies in its bundle.

use std::path::{Path, PathBuf};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, ns_string};

use super::icon::painted;
use crate::programs::Sign;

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
    let path = NSString::from_str(&program.to_string_lossy());
    let about = NSBundle::bundleWithPath(&path)?;
    let says = |key: &NSString| about.objectForInfoDictionaryKey(key).is_some();
    if !says(ns_string!("CFBundleIconFile")) && !says(ns_string!("CFBundleIconName")) {
        return None;
    }
    let dots = painted(&NSWorkspace::sharedWorkspace().iconForFile(&path), side)?;
    let bytes = dots.bitmapData();
    let long = side as usize * side as usize * 4;
    // A smaller one would not fill the room.
    if bytes.is_null() || dots.pixelsWide() != side as isize || dots.bytesPerRow() != side as isize * 4 {
        return None;
    }
    // SAFETY: the room of the picture, which lives until the end of this.
    Some(Sign { side, dots: unsafe { std::slice::from_raw_parts(bytes, long) }.to_vec() })
}
