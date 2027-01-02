//! What the system says when the person goes, said here by the test: no Mac is locked for it.

use std::time::{Duration, Instant};

use nova_pages::{closings, hears_them_go};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillSleepNotification,
};
use objc2_core_foundation::{CFNotificationCenter, CFString};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};

pub const ALL: &[(&str, fn())] = &[(
    "what_was_opened_closes_when_the_mac_says_that_the_person_goes",
    what_was_opened_closes_when_the_mac_says_that_the_person_goes,
)];

/// Whether it closed for what `says` tells, in so long a time.
fn closes(long: Duration, says: impl Fn()) -> bool {
    let (before, ends) = (closings(), Instant::now() + long);
    says();
    while closings() == before && Instant::now() < ends {
        let soon = NSDate::dateWithTimeIntervalSinceNow(0.05);
        // SAFETY: the plain loop of this thread, for a moment.
        unsafe { NSRunLoop::currentRunLoop().runMode_beforeDate(NSDefaultRunLoopMode, &soon) };
    }
    closings() != before
}

fn what_was_opened_closes_when_the_mac_says_that_the_person_goes() {
    assert!(hears_them_go());
    let (long, short) = (Duration::from_secs(20), Duration::from_secs(1));
    let tells = |name: &'static str| {
        move || {
            let center = CFNotificationCenter::distributed_center().expect("a centre for all programs");
            // SAFETY: a name and nothing beside it.
            unsafe { center.post_notification(Some(&CFString::from_str(name)), std::ptr::null(), None, true) };
        }
    };
    assert!(closes(long, tells("com.apple.screenIsLocked")));
    // What the screen shows when nobody is there is no lock.
    for name in ["com.apple.screenIsUnlocked", "com.apple.screensaver.didstart"] {
        assert!(!closes(short, tells(name)), "{name}");
    }
    // SAFETY: names of the system's.
    let (goes, stays) = unsafe {
        (
            [NSWorkspaceWillSleepNotification, NSWorkspaceSessionDidResignActiveNotification],
            [NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification],
        )
    };
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    for name in goes {
        // SAFETY: as above, and nothing goes with it.
        assert!(closes(long, || unsafe { center.postNotificationName_object(name, None) }), "{name}");
    }
    for name in stays {
        // SAFETY: as above.
        assert!(!closes(short, || unsafe { center.postNotificationName_object(name, None) }), "{name}");
    }
}
