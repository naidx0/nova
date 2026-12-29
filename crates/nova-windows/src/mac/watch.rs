//! The thread that watches while a window is lent on a Mac: for the person's hand on it, for its end and for its time.
//!
//! It hears keys and presses only while an agent has a window, asks only which program they go to, and keeps nothing. What
//! Nova does itself goes straight to that program and never comes by here, so whatever does is the person.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::RecvTimeoutError::Timeout;
use std::sync::mpsc::TryRecvError::{Disconnected, Empty};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMachPort, CFRetained, CFRunLoop, CFString, CFType, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement as Place,
    CGEventTapProxy, CGEventType as Kind, CGSessionCopyCurrentDictionary,
};

use super::show::Show;
use super::{act, live, see};
use crate::lend::Inner;
use crate::line::Shared;
use crate::{End, Holder, News, WindowId};

/// A key, a press of any button, and the wheel. A test hears nothing of the person who sits there.
const HAND: [Kind; 5] =
    [Kind::KeyDown, Kind::LeftMouseDown, Kind::RightMouseDown, Kind::OtherMouseDown, Kind::ScrollWheel];
/// How often it looks while an agent has a window, and while none does.
const BEAT: f64 = 0.03;
const REST: Duration = Duration::from_millis(500);
/// So long an agent waits until the person is heard.
const HEARS: Duration = Duration::from_secs(10);

thread_local! {
    /// The windows that agents have now, with the programs they belong to.
    static HELD: RefCell<Vec<(i32, Arc<Shared>)>> = RefCell::default();
}

/// The way to the thread. It answers whether it hears the person.
pub struct Watch(Sender<Sender<bool>>);

impl Watch {
    pub fn start(inner: Weak<Inner>) -> Option<Self> {
        let (asks, asked) = channel();
        std::thread::spawn(move || live(&inner, &asked));
        Some(Self(asks))
    }

    pub fn look_again(&self) {
        let _ = self.0.send(channel().0);
    }

    pub fn ear(&self) -> Self {
        Self(self.0.clone())
    }

    /// Nothing may be done in a window before that.
    pub fn hears(&self) -> bool {
        let (tell, hears) = channel();
        self.0.send(tell).is_ok() && hears.recv_timeout(HEARS) == Ok(true)
    }
}

fn live(inner: &Weak<Inner>, asked: &Receiver<Sender<bool>>) {
    let (mut tap, mut show) = (None::<Tap>, Show::default());
    let (mut told, mut next) = (BTreeMap::new(), Instant::now());
    loop {
        let first = if tap.is_some() {
            // SAFETY: a name of the system. `heard` is called in this moment.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, BEAT, false);
            asked.try_recv()
        } else {
            asked.recv_timeout(REST).map_err(|no| if no == Timeout { Empty } else { Disconnected })
        };
        let Some(inner) = inner.upgrade().filter(|_| !matches!(first, Err(Disconnected))) else { return };
        inner.beats(|it| see::one(it).is_some());
        if is_locked() {
            inner.locks();
        }
        if Instant::now() >= next {
            told = inner.all().iter().filter_map(|it| Some((it.id, tells(it, told.remove(&it.id))?))).collect();
            next = Instant::now() + REST;
        }
        let agents = inner.all().into_iter().filter(|it| matches!(it.board().holder, Holder::Agent(_)));
        let held: Vec<_> = agents.filter_map(|it| Some((see::one(it.window)?, it))).collect();
        // Its pointer shows only where the window does: not on another desk.
        show.follow(held.iter().filter(|it| it.0.shown).map(|it| (&*it.1, it.0.room)));
        tap = if held.is_empty() { None } else { tap.or_else(Tap::new) };
        HELD.set(held.into_iter().map(|it| (it.0.process, it.1)).collect());
        let hears = tap.as_ref().is_some_and(Tap::hears);
        first.into_iter().chain(asked.try_iter()).for_each(|bell| _ = bell.send(hears));
    }
}

/// The name of a window, whether it was put into the Dock, whether Nova may not show it, and whether that is for all of them.
type Said = (String, bool, bool, bool);

/// How it is now. What is different from before is said.
fn tells(shared: &Shared, before: Option<Said>) -> Option<Said> {
    let it = see::one(shared.window)?;
    let (name, small, unseen, blind) = before.unwrap_or_else(|| (it.name.clone(), false, false, false));
    let now = !see::may_see();
    if now != blind {
        live::looks(shared.window);
    }
    // Without the word of the person the system tells no name.
    let new = (
        if now { name.clone() } else { it.name.clone() },
        !it.shown && act::is_small(&it),
        now || live::is_shut(it.id),
        now,
    );
    let news = [
        (new.0 != name).then(|| News::Name(new.0.clone())),
        (new.1 != small).then_some(News::Small(new.1)),
        (new.2 != unseen).then_some(News::Unseen(new.2)),
    ];
    news.into_iter().flatten().for_each(|it| shared.tell(it));
    Some(new)
}

/// While it lives the person's keys and presses are told to this thread. It cannot change or keep one.
struct Tap(CFRetained<CFMachPort>);

impl Tap {
    fn new() -> Option<Self> {
        let which = HAND.iter().filter(|_| !cfg!(test)).fold(1, |all, it| all | 1 << it.0);
        // Where it is known already to which program each of them goes, behind all others, and only to listen.
        let (at, how) = (CGEventTapLocation::AnnotatedSessionEventTap, CGEventTapOptions::ListenOnly);
        // SAFETY: `heard` lives as long as the program and is given nothing.
        let it = unsafe { CGEvent::tap_create(at, Place::TailAppendEventTap, how, which, Some(heard), null_mut()) }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&it), 0);
        // SAFETY: a name of the system.
        CFRunLoop::current()?.add_source(source.as_deref(), unsafe { kCFRunLoopDefaultMode });
        Some(Self(it))
    }

    /// The system switches it off when this thread came late once.
    fn hears(&self) -> bool {
        CGEvent::tap_enable(&self.0, true);
        CGEvent::tap_is_enabled(&self.0)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}

unsafe extern "C-unwind" fn heard(
    _: CGEventTapProxy,
    kind: Kind,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    // What it says of itself, that it was switched off for example, has no event.
    if HAND.contains(&kind) {
        // SAFETY: the system hands in a live one.
        let it = Some(unsafe { event.as_ref() });
        let get = |which| CGEvent::integer_value_field(it, which);
        let key = (kind == Kind::KeyDown).then(|| (get(CGEventField::KeyboardEventKeycode), CGEvent::flags(it)));
        let under = || see::one(WindowId(get(CGEventField::MouseEventWindowUnderMousePointer) as usize));
        let under = if key.is_none() { under().map(|it| it.process) } else { None };
        let to = get(CGEventField::EventTargetUnixProcessID) as i32;
        HELD.with_borrow(|held| {
            let touched = held.iter().filter(|it| touches(it.0, to, under, key));
            touched.for_each(|it| _ = it.1.hold(Holder::Person, End::Taken));
        });
    }
    event.as_ptr()
}

/// Whether the person's hand is on this program: a key that goes `to` it, or a press that does or has its window `under` it.
/// Tab or Space with Command or Control goes to the system, or calls Nova, and does nothing in a window.
fn touches(process: i32, to: i32, under: Option<i32>, key: Option<(i64, CGEventFlags)>) -> bool {
    let calls = CGEventFlags::MaskCommand | CGEventFlags::MaskControl;
    let other = key.is_some_and(|(key, with)| matches!(key, 48 | 49) && with.intersects(calls));
    !other && (to == process || under == Some(process))
}

/// Then nobody could see what is done, or stop it.
pub fn is_locked() -> bool {
    let now = CGSessionCopyCurrentDictionary();
    // SAFETY: its keys are words, and what stands there is looked at before it is taken.
    let now = now.map(|it| unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(it) });
    let locked = now.and_then(|it| it.get(&CFString::from_static_str("CGSSessionScreenIsLocked")));
    locked.is_some_and(|it| it.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_or_a_press_in_its_program_takes_it_back_and_calling_nova_does_not() {
        const NONE: CGEventFlags = CGEventFlags(0);
        let (control, command, shift) = (CGEventFlags::MaskControl, CGEventFlags::MaskCommand, CGEventFlags::MaskShift);
        let types = |to, key, with| touches(7, to, None, Some((key, with)));
        assert!(types(7, 0, NONE), "a letter");
        assert!(types(7, 53, NONE), "Escape");
        assert!(types(7, 9, command), "Command and V");
        assert!(types(7, 48, NONE) && types(7, 49, shift), "Tab and Space alone");
        assert!(touches(7, 0, Some(7), None) && touches(7, 7, None, None), "a press in one of its windows");
        assert!(!types(7, 49, control | shift), "the keys that call Nova");
        assert!(!types(7, 48, command), "to another program");
        assert!(!types(8, 0, NONE) && !touches(7, 8, Some(8), None), "what one does in another program");
    }
}
