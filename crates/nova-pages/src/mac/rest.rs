//! A page nobody looks at sleeps, one that sleeps long is put away, and one that dies comes back.

use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2_web_kit::{WKFullscreenState, WKMediaPlaybackState};

use super::both::{Page, Timer};
use crate::times::{FIRST_SEEN, Worked};
use crate::{End, Free, Memory, News};

/// So often a page that still loads is let go on. Some sites never end.
const LOADS: u8 = 2;
/// So often one whose site has not said a word yet: five minutes.
const AWAITS: u8 = 20;
/// And one that waits for an answer: its sleep would throw that away, and the page hears that the net broke. Some always wait
/// for one.
const WAITS: u8 = 8;

/// Until a page has answered for its last picture the engine has its clock of the screen run, and wakes the window with each of
/// the ticks. What Nova asks before the sleep brings one more picture, and asleep a page answers nothing. So it says what it
/// was asked so many milliseconds later, and sleeps at once then.
const SETTLES: u32 = 250;
/// Where the computer has much to do that is too short now and then. After this Nova looks whether the clock runs on, and gives
/// the page twice as long, so often.
const LOOKS: Duration = Duration::from_secs(1);
const AGAIN: u8 = 5;

<<<<<<< the-base
const STOPPED: &str = "This page stopped.";

/// How much the computer has, and how much of it is free. What nobody can say counts as little.
pub fn memory() -> Memory {
    fn says<T: Default>(what: &std::ffi::CStr) -> Option<T> {
        let (mut is, mut size) = (T::default(), size_of::<T>());
        // SAFETY: a name that ends, and room for the one number that each of these is, with its size.
        let told =
            unsafe { libc::sysctlbyname(what.as_ptr(), (&raw mut is).cast(), &mut size, std::ptr::null_mut(), 0) };
        (told == 0 && size == size_of::<T>()).then_some(is)
    }
    // 1 is as always, 2 a warning, and with 4 the system ends programs.
    let presses = says::<i32>(c"kern.memorystatus_vm_pressure_level");
    let free = match (presses, says::<i32>(c"kern.memorystatus_level")) {
        (Some(4..), _) => Free::Critical,
        (Some(1), Some(25..)) => Free::Enough,
        _ => Free::Little,
    };
    Memory { all: says::<u64>(c"hw.memsize").unwrap_or_default(), free }
||||||| 847d916c49
/// Whether a quarter of the memory is free and the system asks nobody for some.
pub fn has_room() -> bool {
    let says = |what: &std::ffi::CStr| {
        let (mut is, mut size) = (0i32, size_of::<i32>());
        // SAFETY: a name that ends, and room for the one number that both of these are.
        let told =
            unsafe { libc::sysctlbyname(what.as_ptr(), (&raw mut is).cast(), &mut size, std::ptr::null_mut(), 0) };
        (told == 0).then_some(is)
    };
    says(c"kern.memorystatus_vm_pressure_level") == Some(1)
        && says(c"kern.memorystatus_level").is_some_and(|free| free >= 25)
=======
/// One number that the system has under this name.
fn says(what: &std::ffi::CStr) -> Option<i32> {
    let (mut is, mut size) = (0i32, size_of::<i32>());
    // SAFETY: a name that ends, and room for the one number that each of these is.
    let told = unsafe { libc::sysctlbyname(what.as_ptr(), (&raw mut is).cast(), &mut size, std::ptr::null_mut(), 0) };
    (told == 0).then_some(is)
}

/// Whether the system is about to end programs for their memory.
pub fn is_short() -> bool {
    says(c"kern.memorystatus_vm_pressure_level") == Some(4)
}

/// Whether a quarter of the memory is free and the system asks nobody for some.
pub fn has_room() -> bool {
    says(c"kern.memorystatus_vm_pressure_level") == Some(1)
        && says(c"kern.memorystatus_level").is_some_and(|free| free >= 25)
>>>>>>> as-it-was
}

/// Whether the engine has its clock of the screen run, for any page. That has a thread, and nothing else here has one of its
/// name.
fn ticks() -> bool {
    // `PROC_PIDLISTTHREADS`
    const THREADS: i32 = 6;
    let (mut all, mut it) = ([0u64; 512], std::mem::MaybeUninit::<libc::proc_threadinfo>::zeroed());
    let its = size_of_val(&it) as i32;
    // SAFETY: of this program itself, with room for as much as is said. Numbers and a name, for which zeros are fine.
    let threads = unsafe { libc::proc_pidinfo(libc::getpid(), THREADS, 0, all.as_mut_ptr().cast(), 8 * 512) };
    all.iter().take(threads.max(0) as usize / 8).any(|thread| unsafe {
        libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTHREADINFO, *thread, it.as_mut_ptr().cast(), its) == its
            && it.assume_init_ref().pth_name.iter().map(|it| *it as u8).take(13).eq(*b"CVDisplayLink")
    })
}

impl Page {
    /// Someone sees it, or an agent works with it, also while that thinks.
    pub fn needed(&self) -> bool {
        self.in_sight() || self.brings() || self.at_hand()
    }

    /// The program that draws it. Pages that can talk to each other may have one together.
    pub fn program(&self) -> Option<i32> {
        self.view()?.program()
    }

    /// What the system says that its program takes.
    fn takes(&self) -> Option<libc::rusage_info_v2> {
        let id = self.program()?;
        // SAFETY: the numbers live until the call returns.
        unsafe {
            let mut takes: libc::rusage_info_v2 = std::mem::zeroed();
            (libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()) == 0).then_some(takes)
        }
    }

    /// What its program has in memory, as the Activity Monitor counts it.
    pub fn weighs(&self) -> u64 {
        self.takes().map_or(0, |it| it.ri_phys_footprint)
    }

    #[allow(deprecated, reason = "the other way is one more crate")]
    pub fn worked(&self) -> Option<Duration> {
        let mut step = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: it fills in two numbers.
        unsafe { libc::mach_timebase_info(&raw mut step) };
        let step = f64::from(step.numer.max(1)) / f64::from(step.denom.max(1));
        self.takes().map(|it| Duration::from_nanos(((it.ri_user_time + it.ri_system_time) as f64 * step) as u64))
    }

    pub fn has_program(&self) -> bool {
        self.program().is_some()
    }

    /// What its program has worked in all its life.
    pub fn work_so_far(self: &Rc<Self>, done: impl Fn(&Rc<Self>, Worked) + 'static) {
        let program = self.program().map_or(0, i32::cast_unsigned);
        done(self, Worked { program, time: self.worked().unwrap_or_default() });
    }

    /// When there was something to see, from the beginning of its document on.
    pub fn first_seen(self: &Rc<Self>, done: impl Fn(&Rc<Self>, Option<Duration>) + 'static) {
        let page = self.clone();
        self.evaluate(FIRST_SEEN, move |at| done(&page, at.as_f64().map(|at| Duration::from_secs_f64(at / 1000.0))));
    }

    pub fn wakes(&self, slept: bool) {
        self.waited.set(0);
        let Some(view) = self.view().filter(|_| slept) else { return };
        if self.lent() {
            view.counts_as_seen(true);
        }
        view.halt(false, || {});
        self.if_awake().iter().for_each(|view| self.settles(view));
    }

    pub fn sleep(self: &Rc<Self>) {
        let (Some(view), Some(told)) = (self.view(), self.if_awake()) else { return };
        if self.awake() {
            return;
        }
        // Its sleep would end what is on its way. Until its first word came there is nothing yet that could sleep.
        let times = self.waited.get();
        let loads = view.loads() && (self.is_awaited() && times < AWAITS || times < LOADS);
        let loads = loads || times < WAITS && self.shared.board().log.waits();
        if loads {
            self.waited.set(times.saturating_add(1));
        }
        // Over the whole screen, or in the small picture over other windows. Nobody tells when that ends, so it is asked
        // again after each rest.
        let seen = view.fills() != WKFullscreenState::NotInFullscreen || view.in_small();
        if view.hears_or_sees() || seen || loads {
            return self.rest();
        }
        let page = self.same_profile();
        let plays = RcBlock::new(move |how: WKMediaPlaybackState| {
            let Some(page) = page().filter(|page| !page.awake()) else { return };
            // The engine says that a film plays also when that has no sound.
            if how == WKMediaPlaybackState::Playing && page.view().is_some_and(|view| view.plays() != Some(false)) {
                return page.rest();
            }
            super::safely(|| page.keep());
        });
        // SAFETY: a live view on its own thread.
        unsafe { told.requestMediaPlaybackStateWithCompletionHandler(&plays) };
    }

    /// Remembers what a page would lose when it is put away, then lets it sleep.
    fn keep(self: &Rc<Self>) {
        let page = self.same_profile();
        let ask = "({ origin: location.origin, all: { ...sessionStorage }, unsaved: globalThis.nova?.unsaved() })";
        let Some(view) = self.roused() else { return };
        self.says_after(&view, SETTLES, ask, move |found| {
            let Some(page) = page().filter(|page| !page.awake()) else { return };
            // What stands in a frame of another site is not seen from here.
            if found["unsaved"] == false && !page.typed_inside.get() {
                page.typed.set((false, page.typed.get().1));
            }
            // The agent is in the middle of something there.
            if page.lent() && page.typed.get().0 {
                return page.rest();
            }
            page.keeps(found);
            // From here on the engine takes nothing but the end of it.
            page.asleep.set(Some(Instant::now()));
            if page.lent() {
                // As long as it counts as seen it draws on and on.
                page.view().iter().for_each(|view| view.counts_as_seen(false));
            }
            page.waited.set(0);
            page.falls_asleep(|page| page.sleeps());
        });
    }

    fn falls_asleep(self: &Rc<Self>, done: impl Fn(&Rc<Self>) + 'static) {
        let page = self.same_profile();
        let Some(view) = self.view() else { return };
        view.halt(true, move || {
            // Somebody may have come meanwhile, here and below.
            let Some(page) = page().filter(|page| page.asleep.get().is_some()) else { return };
            done(&page);
            page.up.upgrade().iter().for_each(|inner| inner.timer(page.id, Timer::Settled, LOOKS));
        });
    }

    /// A while after it fell asleep.
    pub fn settled(self: &Rc<Self>) {
        let times = self.waited.get();
        let Some(since) = self.asleep.get().filter(|_| times < AGAIN && ticks()) else { return };
        self.waited.set(times + 1);
        let Some(view) = self.resumed() else { return };
        let page = self.same_profile();
        self.says_after(&view, SETTLES << (times + 1), "0", move |_| {
            page().filter(|page| page.asleep.get() == Some(since)).iter().for_each(|page| page.falls_asleep(|_| {}));
        });
    }

    /// Ends the program that draws it. It stays where it is and loads again when someone wants it.
    pub fn put_away(&self) {
<<<<<<< the-base
        if self.may_be_put_away() {
            self.leaves_its_view();
||||||| 847d916c49
        if self.may_be_put_away()
            && let Some(view) = self.view()
        {
            // SAFETY: as above.
            *self.state.borrow_mut() = unsafe { view.interactionState() };
            self.away.set(true);
            self.shut();
=======
        if self.may_be_put_away()
            && let Some(view) = self.view()
        {
            // SAFETY: as above.
            *self.state.borrow_mut() = unsafe { view.interactionState() };
            self.loses();
            self.away.set(true);
            self.shut();
>>>>>>> as-it-was
        }
    }

    fn leaves_its_view(&self) {
        let Some(view) = self.view() else { return };
        *self.state.borrow_mut() = view.state();
        self.away.set(true);
        self.shut();
    }

    pub fn died(self: &Rc<Self>) {
        self.loses();
        self.answer(false, None);
        self.no_places();
        self.shared.note(|board| board.document += 1);
        if let Some(inner) = self.up.upgrade() {
            if inner.spare.get() == Some(self.id) {
                // It was not anybody's yet.
                inner.spare.set(None);
                return inner.close(self.id);
            }
            inner.finish(self, End::Gone);
        }
<<<<<<< the-base
        if self.asleep.get().is_some() {
            // The system took back the memory of a page that slept. For the engine such a view sleeps for good: it wakes
            // none without a program, and throws for whatever else it is told. So the next one who wants it gets a new view.
||||||| 847d916c49
        if !self.awake() && self.asleep.get().is_some() && self.loads_again() {
            // The system took back the memory of a page that slept.
=======
        if !self.awake() && self.asleep.get().is_some() && self.loads_again() {
            // The system took back the memory of a page that slept.
            self.did.set(false);
>>>>>>> as-it-was
            self.typed.set((false, false));
            self.leaves_its_view();
            if self.awake() {
                self.wake();
            } else if !self.loads_again() && self.address.borrow().is_some() {
                self.tell(News::Died { words: STOPPED.into(), back: false });
            }
            return;
        }
        self.comes_back(STOPPED);
    }
}
