//! A Mac orders threads by their class. One without a class stands beside every compiler. A program that another program
//! started, and not the Finder, has no role, and then its threads get no better class than that whatever they ask for:
//! so it is with the engine, which the window starts.

use std::sync::Once;

use libc::qos_class_t::{self, QOS_CLASS_USER_INITIATED, QOS_CLASS_USER_INTERACTIVE};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};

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

pub fn saves_power() -> bool {
    NSProcessInfo::processInfo().isLowPowerModeEnabled()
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
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(what, ns_string!("Something moves in the window")),
    )
}

impl Drop for Work {
    fn drop(&mut self) {
        // SAFETY: it is what `beginActivityWithOptions_reason` gave, and it ends once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
