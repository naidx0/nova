//! A Mac orders threads by their class. One without a class stands beside every compiler. A program that another program
//! started, and not the Finder, has no role, and then its threads get no better class than that whatever they ask for:
//! so it is with the engine, which the window starts.

use std::ffi::{c_char, c_void};
use std::ptr::null_mut;
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};

use libc::qos_class_t::{self, QOS_CLASS_USER_INITIATED, QOS_CLASS_USER_INTERACTIVE};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString, ns_string};

#[path = "unix.rs"]
mod unix;
pub use unix::{behind, goes_behind};

pub fn draws() {
    class(QOS_CLASS_USER_INTERACTIVE);
}

pub fn brings() {
    class(QOS_CLASS_USER_INITIATED);
}

pub fn lifts() -> usize {
    0
}

pub fn covered(_: isize) -> bool {
    false
}

pub fn less_motion(system: bool) -> bool {
    system
}

pub fn saves_power() -> bool {
    NSProcessInfo::processInfo().isLowPowerModeEnabled()
}

pub fn remote() -> bool {
    false
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    /// Seconds until the battery is empty, or `UNLIMITED`.
    fn IOPSGetTimeRemainingEstimate() -> f64;
    fn IOPMAssertionCreateWithName(what: &NSString, level: u32, why: &NSString, id: &mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IORegisterForSystemPower(of: *mut c_void, port: *mut *mut c_void, hears: Power, ends: *mut u32) -> u32;
    fn IONotificationPortSetDispatchQueue(port: *mut c_void, queue: *mut c_void);
    fn IOAllowPowerChange(root: u32, what: isize) -> i32;
}

unsafe extern "C" {
    fn dispatch_queue_create(name: *const c_char, how: *mut c_void) -> *mut c_void;
}

type Power = extern "C" fn(*mut c_void, u32, u32, *mut c_void);

/// What sleep is allowed at.
static ROOT: AtomicU32 = AtomicU32::new(0);

extern "C" fn power(_: *mut c_void, _: u32, what: u32, it: *mut c_void) {
    /// `kIOMessageCanSystemSleep`, `kIOMessageSystemWillSleep` and `kIOMessageSystemHasPoweredOn` of `IOKit/IOMessage.h`.
    const MAY: u32 = 0xe000_0270;
    const GOES: u32 = 0xe000_0280;
    const BACK: u32 = 0xe000_0300;
    match what {
        GOES => crate::turned(crate::Turn::Goes),
        BACK => crate::turned(crate::Turn::Back),
        _ => {}
    }
    if matches!(what, MAY | GOES) {
        // SAFETY: the number that this was called with, to the one who called. Without it the system waits half a minute.
        unsafe { IOAllowPowerChange(ROOT.load(Ordering::Relaxed), it as isize) };
    }
}

pub fn turns() {
    unix::ends();
    let (mut port, mut ends) = (null_mut(), 0);
    // SAFETY: both are filled in, and all of it stays until the program ends. Nothing is heard before the queue is set, and
    // then the number for the answer is there.
    unsafe {
        let root = IORegisterForSystemPower(null_mut(), &mut port, power, &mut ends);
        if root == 0 {
            return;
        }
        ROOT.store(root, Ordering::Relaxed);
        IONotificationPortSetDispatchQueue(port, dispatch_queue_create(c"nova.power".as_ptr(), null_mut()));
    }
}

pub fn on_power() -> bool {
    /// `kIOPSTimeRemainingUnlimited` of `ps/IOPowerSources.h`.
    const UNLIMITED: f64 = -2.0;
    // SAFETY: it takes nothing.
    unsafe { IOPSGetTimeRemainingEstimate() == UNLIMITED }
}

pub struct Awake(u32);

pub fn awake() -> Option<Awake> {
    /// `kIOPMAssertionLevelOn` of `pwr_mgt/IOPMLib.h`.
    const ON: u32 = 255;
    let mut id = 0;
    // SAFETY: both words live until the call returns, and an `NSString` is a `CFString`.
    let no = unsafe {
        let what = ns_string!("PreventUserIdleSystemSleep");
        IOPMAssertionCreateWithName(what, ON, ns_string!("An agent is working in Nova"), &mut id)
    };
    (no == 0).then_some(Awake(id))
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: a number that the call above gave, and it ends once.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

fn class(class: qos_class_t) {
    static ROLE: Once = Once::new();
    ROLE.call_once(role);
    // SAFETY: sets the class of the calling thread, from numbers.
    unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
}

/// Gives this program the role of an app that may or may not be in front, unless it has one. After `uncap` in
/// `lib/thread/src/lib.rs` of Tern (MIT).
fn role() {
    /// `TASK_CATEGORY_POLICY`, `TASK_UNSPECIFIED` and `TASK_DEFAULT_APPLICATION` of `mach/task_policy.h`.
    const CATEGORY: u32 = 1;
    const NONE: i32 = 0;
    const APP: i32 = 7;
    unsafe extern "C" {
        static mach_task_self_: libc::mach_port_t;
        fn task_policy_get(task: u32, flavor: u32, info: *mut i32, count: *mut u32, usual: *mut i32) -> i32;
        fn task_policy_set(task: u32, flavor: u32, info: *mut i32, count: u32) -> i32;
    }
    let (mut role, mut count, mut usual) = (NONE, 1, 0);
    // SAFETY: both read or write one number of this program's own, and `count` says that it is one.
    unsafe {
        let told = task_policy_get(mach_task_self_, CATEGORY, &raw mut role, &raw mut count, &raw mut usual);
        if told == libc::KERN_SUCCESS && role == NONE {
            role = APP;
            task_policy_set(mach_task_self_, CATEGORY, &raw mut role, 1);
        }
    }
}

pub struct Work(Retained<ProtocolObject<dyn NSObjectProtocol>>);

/// The system neither slows this program down nor puts its clocks together to save power. The computer may still sleep.
pub fn work() -> Work {
    let what = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep | NSActivityOptions::LatencyCritical;
    Work(
        NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(what, ns_string!("Something is moving in the window")),
    )
}

impl Drop for Work {
    fn drop(&mut self) {
        // SAFETY: it is what `beginActivityWithOptions_reason` gave, and it ends once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

/// This clock stands still while the computer sleeps, on a Mac as on Linux.
pub fn awake_for() -> std::time::Duration {
    static FROM: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    FROM.elapsed()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mac_stays_awake_as_long_as_it_is_held() {
        let held = || {
            let all = crate::output(std::process::Command::new("/usr/bin/pmset").args(["-g", "assertions"]));
            let all = String::from_utf8(all.expect("it says who holds it").stdout).expect("words");
            let own = format!("pid {}(", std::process::id());
            all.lines().any(|it| it.contains(&own) && it.contains("PreventUserIdleSystemSleep"))
        };
        assert!(!held());
        let awake = crate::awake();
        assert!(held());
        drop(awake);
        assert!(!held());
    }
}
