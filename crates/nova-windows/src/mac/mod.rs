//! What a Mac has for Nova as a program among others, and lending there.

mod act;
mod ear;
mod live;
mod plays;
mod rights;
mod see;
mod show;
mod start;
#[cfg(test)]
mod tests;
mod watch;

use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, ffi, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationWillTerminateNotification, NSEvent, NSEventMask,
    NSEventModifierFlags as Held, NSRunningApplication,
};
use objc2_core_foundation::{CFString, CFUserNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSRunLoop};

use crate::hand::work;
use crate::line::Line;
use crate::{End, Want, WindowId};

pub use ear::{holds, listen};
pub use live::{Live, Stage};
pub use plays::Plays;
pub use rights::{
    allowed, allowed_anew, asks_again, asks_for, asks_for_messages, cannot_ask, messages, opens_page, page_of_messages,
    shut,
};
pub use see::open;
pub use show::moves;
pub use start::{installed, is_of, starts};
pub use watch::{Watch, is_locked};

pub fn picture(line: Line) -> Result<Vec<u8>, String> {
    Ok(see::picture(line.shared.window)?.small().0.png()?)
}

pub fn lends(window: WindowId) -> Result<(), String> {
    let it = see::one(window).ok_or("This window is closed.")?;
    if it.ours() { Err("This is a window of Nova itself.".into()) } else { Ok(()) }
}

/// The first time that an agent wants to do something in another program the system asks the person, and never before.
pub fn may_work() -> Result<(), &'static str> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if act::may(false) || act::may(!ASKED.swap(true, Ordering::Relaxed)) {
        return Ok(());
    }
    Err(
        "Nothing was done: this Mac does not let Nova work in other programs yet. Its person was asked just now. Answer from \
         the picture when that is enough. Else tell them to switch on Nova in System Settings, Privacy & Security, \
         Accessibility, and to say it once more.",
    )
}

pub fn works(line: Line, want: &Want) {
    match act::Mac::new(line.clone()) {
        Ok((it, about)) => work(line, it, about.name, about.program, want),
        Err(no) => _ = line.shared.finish(line.run, End::Failed, &String::from(no)),
    }
}

/// Asks another program to end, as Cmd+Q in it does. False when there is none.
pub fn quits(process: u32) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(process as i32).is_some_and(|it| it.terminate())
}

/// A plain press on Nova's sign in the bar of the system does this. Its menu, which is the kit's, comes with the right button or
/// with Ctrl. Where the system does not say that it was pressed, any press brings the menu.
pub fn on_sign(does: impl Fn() + 'static) {
    static ONCE: Once = Once::new();
    let Some(here) = MainThreadMarker::new() else { return };
    ONCE.call_once(|| {
        let press = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: the system gives a live event for as long as this runs.
            let it = unsafe { event.as_ref() };
            let on = it.window(here).is_some_and(|it| it.class().name().to_string_lossy().contains("StatusBarWindow"));
            if !on || it.modifierFlags().contains(Held::Control) {
                return event.as_ptr();
            }
            does();
            std::ptr::null_mut()
        });
        // SAFETY: it gives back the event it got, or none.
        std::mem::forget(unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown, &press)
        });
    });
}

/// The key that is heard now is for the menu of the system, as Cmd+H and Cmd+M are. It gets it when the window is done with it.
pub fn to_menu() {
    let Some(here) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(here);
    let Some(event) = app.currentEvent() else { return };
    let does = RcBlock::new(move || _ = app.mainMenu().is_some_and(|menu| menu.performKeyEquivalent(&event)));
    // SAFETY: the block runs on this thread, whose loop this is.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&does) };
}

/// Cmd+Q ends Nova from wherever the keyboard is. A page would keep that key, and a question that lies over a window would
/// not let it end. However it ends, by the Dock too, each window closes first and keeps what was typed.
pub fn ends_whole() {
    static ONCE: Once = Once::new();
    let Some(here) = MainThreadMarker::new() else { return };
    ONCE.call_once(|| {
        let app = NSApplication::sharedApplication(here);
        let its = app.clone();
        let key = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: the system gives a live event for as long as this runs.
            let it = unsafe { event.as_ref() };
            let held = it.modifierFlags() & (Held::Command | Held::Control | Held::Option | Held::Shift);
            // The letter with the key held, so it is the one that stands there also where people write in other letters.
            let letter = it.charactersByApplyingModifiers(Held::Command);
            if held != Held::Command || letter.is_none_or(|it| it.to_string() != "q") {
                return event.as_ptr();
            }
            its.windows().iter().for_each(|it| it.setPreventsApplicationTerminationWhenModal(false));
            its.terminate(None);
            std::ptr::null_mut()
        });
        let ends = RcBlock::new(move |_: NonNull<NSNotification>| {
            // The sign in the bar of the system is a window too.
            app.windows().iter().filter(|it| it.canBecomeKeyWindow()).for_each(|it| it.close());
        });
        // SAFETY: both are called on this thread, and what they are given has the kind that is written here.
        let both = unsafe {
            let end = Some(NSApplicationWillTerminateNotification);
            (
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &key),
                NSNotificationCenter::defaultCenter()
                    .addObserverForName_object_queue_usingBlock(end, None, None, &ends),
            )
        };
        // For as long as the program runs.
        std::mem::forget(both);
    });
}

/// One line from the system itself, for a program that has no window. It waits until it was read.
pub fn says(words: &str) {
    let (title, words) = (CFString::from_static_str("Nova"), CFString::from_str(words));
    // SAFETY: both texts live until it comes back, and nothing else is given.
    unsafe {
        let nothing = std::ptr::null_mut();
        CFUserNotification::display_alert(
            0.0,
            1,
            None,
            None,
            None,
            Some(&title),
            Some(&words),
            None,
            None,
            None,
            nothing,
        );
    }
}

/// Whether it stands in the Dock. Without a place there it goes on when its last window closes.
pub fn in_dock(on: bool) {
    let Some(here) = MainThreadMarker::new() else { return };
    let how = if on { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory };
    NSApplication::sharedApplication(here).setActivationPolicy(how);
}

thread_local! {
    static OPENS: RefCell<Option<Box<dyn Fn()>>> = RefCell::default();
}

/// From now on this happens when somebody opens Nova while it runs, in the Dock, the Finder or a search. The kit does not
/// hear of it, so its own delegate gets that one answer.
pub fn on_dock(does: impl Fn() + 'static) {
    extern "C-unwind" fn opens(_: &AnyObject, _: Sel, _: &AnyObject, seen: Bool) -> Bool {
        if !seen.as_bool() {
            OPENS.with_borrow(|does| does.iter().for_each(|does| does()));
        }
        Bool::YES
    }
    let Some(here) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(here);
    let Some(delegate) = app.delegate() else { return };
    if OPENS.replace(Some(Box::new(does))).is_some() {
        return;
    }
    let object: &AnyObject = (*delegate).as_ref();
    let class = std::ptr::from_ref(object.class()).cast_mut();
    // SAFETY: the method is new to that class and has the form that its name promises. The system asks a delegate once what
    // it answers, so it is given again.
    unsafe {
        let does: Imp = std::mem::transmute(opens as extern "C-unwind" fn(_, _, _, _) -> _);
        ffi::class_addMethod(class, sel!(applicationShouldHandleReopen:hasVisibleWindows:), does, c"B@:@B".as_ptr());
    }
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}
