//! The Mac says when the person goes. Everything here happens on the main thread, where the system says it.

use std::ffi::c_void;
use std::ptr::{NonNull, null};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use objc2_app_kit::{NSWorkspace, NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillSleepNotification};
use objc2_core_foundation::{
    CFDictionary, CFNotificationCenter, CFNotificationName, CFNotificationSuspensionBehavior, CFString,
};
use objc2_foundation::NSNotification;

/// The system tells this to everybody, and has no name for it in its books.
const LOCKED: &str = "com.apple.screenIsLocked";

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

/// From now on what was opened closes when this Mac is locked or sleeps, or somebody else has the session. A dark screen alone
/// is no lock. `false`: nobody would say that it is locked, and the next one tries again.
pub fn hears() -> bool {
    static ONCE: Once = Once::new();
    static LISTENS: AtomicBool = AtomicBool::new(false);
    if !LISTENS.load(Ordering::SeqCst)
        && let Some(center) = CFNotificationCenter::distributed_center()
    {
        let (name, now) = (CFString::from_str(LOCKED), CFNotificationSuspensionBehavior::DeliverImmediately);
        // SAFETY: who hears is only a name here, and both it and the function stay as long as the program. At once, for else
        // a program that is not in front hears it only when it is again.
        unsafe { center.add_observer((&raw const US).cast(), Some(told), Some(&name), null(), now) };
        LISTENS.store(true, Ordering::SeqCst);
    }
    ONCE.call_once(|| {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: names of the system's.
        let names = unsafe { [NSWorkspaceWillSleepNotification, NSWorkspaceSessionDidResignActiveNotification] };
        for name in names {
            let does = RcBlock::new(|_: NonNull<NSNotification>| crate::closes());
            // SAFETY: the centre keeps the block, which holds nothing, as long as the program.
            _ = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &does) };
        }
    });
    LISTENS.load(Ordering::SeqCst)
}
