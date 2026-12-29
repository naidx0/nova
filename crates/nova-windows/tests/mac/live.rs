use std::cell::Cell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use nova_windows::{Live, Room, WindowId};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{NSDate, NSNotificationCenter, NSPoint, NSRect, NSRunLoop, NSSize};
use objc2_quartz_core::CALayer;

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceLock(it: &AnyObject, how: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(it: &AnyObject, how: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(it: &AnyObject) -> *const u8;
    fn IOSurfaceGetBytesPerRow(it: &AnyObject) -> usize;
    fn IOSurfaceGetWidth(it: &AnyObject) -> usize;
    fn IOSurfaceGetHeight(it: &AnyObject) -> usize;
    fn IOSurfaceGetSeed(it: &AnyObject) -> u32;
}

define_class!(
    // SAFETY: a window of a test that says itself whether it is seen, because below the desktop it never is.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<bool>]
    struct Below;

    impl Below {
        #[unsafe(method(occlusionState))]
        fn is_seen(&self) -> NSWindowOcclusionState {
            if self.ivars().get() { NSWindowOcclusionState::Visible } else { NSWindowOcclusionState(0) }
        }
    }
);

fn here() -> MainThreadMarker {
    MainThreadMarker::new().expect("the window test runs on the main thread")
}

fn below(wide: f64, high: f64) -> Retained<Below> {
    let this = Below::alloc(here()).set_ivars(Cell::new(true));
    let room = NSRect::new(NSPoint::new(40.0, 40.0), NSSize::new(wide, high));
    // SAFETY: made on the first thread and kept by the test alone.
    let it: Retained<Below> = unsafe {
        let style = NSWindowStyleMask::Borderless;
        msg_send![super(this), initWithContentRect: room, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    // SAFETY: as above.
    unsafe { it.setReleasedWhenClosed(false) };
    // Below the picture of the desktop.
    it.setLevel(i32::MIN as isize + 20);
    it.setIgnoresMouseEvents(true);
    it.orderBack(None);
    it
}

fn paint(it: &NSWindow, [red, green, blue]: [f64; 3]) {
    it.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)));
    it.display();
}

fn run(ms: u64) {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(ms as f64 / 1000.0));
}

fn until(what: &str, mut so: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(6);
    while !so() {
        assert!(Instant::now() < end, "never: {what}");
        run(10);
    }
}

/// The layers that lie over everything in this window: the place, and the picture in it.
fn layers(it: &NSWindow) -> Option<(Retained<CALayer>, Retained<CALayer>)> {
    // SAFETY: the tree of layers of a window of ours, on its thread.
    unsafe {
        let all = it.contentView()?.layer()?.sublayers()?;
        let place = all.iter().find(|it| it.zPosition() == 1.0)?;
        let picture = place.sublayers()?.firstObject()?;
        Some((place, picture))
    }
}

/// The memory that the picture shows now.
fn surface(it: &NSWindow) -> Option<Retained<AnyObject>> {
    // SAFETY: a question.
    unsafe { layers(it)?.1.contents() }
}

/// Blue, green and red in the middle of it.
fn middle(it: &NSWindow) -> Option<[u8; 3]> {
    let it = surface(it)?;
    // SAFETY: it is locked while it is read, and the middle lies in it.
    unsafe {
        IOSurfaceLock(&it, 1, std::ptr::null_mut());
        let (x, y) = (IOSurfaceGetWidth(&it) / 2, IOSurfaceGetHeight(&it) / 2);
        let at = IOSurfaceGetBaseAddress(&it).add(y * IOSurfaceGetBytesPerRow(&it) + x * 4);
        let dot = [*at, *at.add(1), *at.add(2)];
        IOSurfaceUnlock(&it, 1, std::ptr::null_mut());
        Some(dot)
    }
}

fn is(it: &NSWindow, wanted: [u8; 3]) -> bool {
    middle(it).is_some_and(|dot| dot.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 80))
}

fn locked() -> bool {
    let now = CGSessionCopyCurrentDictionary();
    // SAFETY: its keys are words, and what stands there is looked at before it is taken.
    let now = now.map(|it| unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(it) });
    let locked = now.and_then(|it| it.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
    locked.is_some_and(|it| it.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

/// Seconds of the processor that this program had so far.
fn worked() -> f64 {
    unsafe extern "C" {
        fn clock() -> u64;
    }
    let _: *const c_void = std::ptr::null();
    // SAFETY: a question.
    unsafe { clock() as f64 / 1e6 }
}

fn a_window_is_shown_as_it_is_and_only_while_one_can_see_it() {
    let (nova, other) = (below(800.0, 600.0), below(400.0, 200.0));
    paint(&other, [1.0, 0.0, 0.0]);
    run(200);
    let into = Retained::as_ptr(&nova) as usize;
    let live = Live::new(WindowId(other.windowNumber() as usize), into).expect("a live view of the test window");
    assert_eq!(live.size(), Some((400, 200)));
    run(300);
    assert!(surface(&nova).is_none(), "without a place nothing is looked at");
    let dots = nova.backingScaleFactor();
    let room = |[x, y, w, h]: [f64; 4]| {
        let at = |v: f64| (v * dots) as i32;
        Room { left: at(x), top: at(y), right: at(x + w), bottom: at(y + h) }
    };
    let (whole, seen) = (room([100.0, 50.0, 200.0, 100.0]), room([0.0, 0.0, 800.0, 120.0]));
    live.place(whole, seen);
    until("its first picture", || is(&nova, [0, 0, 255]));
    let (place, picture) = layers(&nova).expect("both layers of the live view");
    let (frame, inside) = (place.frame(), picture.frame());
    assert_eq!([frame.origin.x, frame.origin.y, frame.size.width, frame.size.height], [100.0, 480.0, 200.0, 70.0]);
    assert_eq!([inside.origin.y, inside.size.width, inside.size.height], [-30.0, 200.0, 100.0], "the foot is cut off");
    paint(&other, [0.0, 0.0, 1.0]);
    until("what changed in it", || is(&nova, [255, 0, 0]));

    // At rest nothing new comes, and it costs next to nothing.
    run(1500);
    // SAFETY: a question.
    let seed = |it: &NSWindow| surface(it).map(|it| (Retained::as_ptr(&it) as usize, unsafe { IOSurfaceGetSeed(&it) }));
    let (before, from, since) = (seed(&nova), worked(), Instant::now());
    run(5000);
    let rests = (worked() - from) / since.elapsed().as_secs_f64();
    assert_eq!(seed(&nova), before, "nothing new came");
    let (mut new, mut last, from, since) = (0, seed(&nova), worked(), Instant::now());
    let mut n = 0u32;
    while since.elapsed() < Duration::from_secs(5) {
        n += 1;
        paint(&other, [0.0, f64::from(n % 50) / 50.0, 0.0]);
        run(16);
        let now = seed(&nova);
        new += u32::from(now != last);
        last = now;
    }
    let moves = (worked() - from) / since.elapsed().as_secs_f64();
    println!(
        "rests {:.2}% of a core, moves {:.2}% with {new} pictures of {n} (it paints the other one itself)",
        rests * 100.0,
        moves * 100.0
    );
    // A small one comes ten times in a second at most.
    assert!((5..=60).contains(&new) && rests < 0.01, "{new} pictures, {rests}");

    // Nova's window is covered: nothing is looked at, and it goes on when that is over.
    let tells = |seen: bool| {
        nova.ivars().set(seen);
        // SAFETY: a name of the system.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(NSWindowDidChangeOcclusionStateNotification, Some(&nova))
        };
    };
    tells(false);
    paint(&other, [1.0, 1.0, 1.0]);
    run(1000);
    assert!(!is(&nova, [255, 255, 255]), "nobody can see it, so nothing came");
    tells(true);
    until("it is there again", || is(&nova, [255, 255, 255]));
    live.hide();
    assert!(layers(&nova).expect("the layers remain after hiding the view").0.isHidden());
    // Another size of the window.
    other.setContentSize(NSSize::new(300.0, 300.0));
    live.place(whole, seen);
    until("its new shape", || live.size() == Some((300, 300)));
    drop(live);
    run(100);
    assert!(layers(&nova).is_none(), "nothing of it is left");
}

pub fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let name = "a_window_is_shown_as_it_is_and_only_while_one_can_see_it";
    let (list, ignored) = (words.iter().any(|it| it == "--list"), words.iter().any(|it| it == "--ignored"));
    // By hand, as all that looks at a window through the real system: behind a locked screen there are no pictures.
    if list {
        return println!("{name}: test");
    }
    if !ignored && words.iter().any(|it| it == "--exact")
        || words.iter().any(|it| !it.starts_with("--") && !name.contains(it.as_str()))
    {
        return;
    }
    if locked() {
        println!("NOT RUN: the screen is locked");
        std::process::exit(3);
    }
    NSApplication::sharedApplication(here()).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    a_window_is_shown_as_it_is_and_only_while_one_can_see_it();
    println!("test {name} ... ok");
}
