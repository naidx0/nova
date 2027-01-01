//! The Mac says when the person goes. Everything here happens on the main thread, where the system says it.

use std::ffi::c_void;
use std::ptr::{NonNull, null};
use std::sync::Once;

use block2::RcBlock;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceScreensDidSleepNotification, NSWorkspaceSessionDidResignActiveNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_core_foundation::{
    CFDictionary, CFNotificationCenter, CFNotificationName, CFNotificationSuspensionBehavior, CFString,
};
use objc2_foundation::NSNotification;

/// The system tells these to everybody, and has no names for them in its books: the screen is locked, and what it shows
/// when nobody was there for as long as the person set.
const TOLD: [&str; 2] = ["com.apple.screenIsLocked", "com.apple.screensaver.didstart"];

static US: u8 = 0;

unsafe extern "C-unwind" fn told(
    _: *mut CFNotificationCenter,
    _: *mut c_void,
    _: *const CFNotificationName,
    _: *const c_void,
    _: *const CFDictionary,
) {
    crate::closes();
}

/// From now on what was opened closes when the person goes: also when the screen went dark, the computer sleeps or somebody
/// else has the session.
pub fn hears() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Some(center) = CFNotificationCenter::distributed_center() {
            for name in TOLD {
                let (name, now) = (CFString::from_str(name), CFNotificationSuspensionBehavior::DeliverImmediately);
                // SAFETY: who hears is only a name here, and both it and the function stay as long as the program. At once,
                // for else a program that is not in front hears it only when it is again.
                unsafe { center.add_observer((&raw const US).cast(), Some(told), Some(&name), null(), now) };
            }
        }
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: names of the system's.
        let names = unsafe {
            [
                NSWorkspaceWillSleepNotification,
                NSWorkspaceScreensDidSleepNotification,
                NSWorkspaceSessionDidResignActiveNotification,
            ]
        };
        for name in names {
            let does = RcBlock::new(|_: NonNull<NSNotification>| crate::closes());
            // SAFETY: the centre keeps the block, which holds nothing, as long as the program.
            _ = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &does) };
        }
    });
}
