//! When the next picture is due. The kit asks Windows with `DwmFlush`, and that answers only once everything of the last
//! picture was put away: with others at work on the computer 48 to 92 times a second on a screen of 144, while Nova's own
//! work took 1 ms (`docs/proof/smooth-windows.md`). Windows 11 has a clock for this very thing that keeps the beat of the
//! screen. The kit's thread that waits for a picture gets that one where it asks for the other. Where there is none, or it
//! says nothing because the screen is off, it is as it was.
//!
//! After a rest there is no beat to keep: the last picture was shown long ago, and a key would wait for up to a whole refresh
//! and more before anything is done for it. So the first picture after one comes at once.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HRESULT, Result, s, w};

type Flush = unsafe extern "system" fn() -> HRESULT;
type Beat = unsafe extern "system" fn(u32, *const c_void, u32) -> u32;

/// What the kit calls the thread that waits for the next picture.
const WAITS: &str = "stencil-vsync";
/// Milliseconds after which a clock that does not strike is none.
const LOST: u32 = 100;

unsafe extern "C" {
    /// The line in this program that says where `DwmFlush` is.
    #[link_name = "__imp_DwmFlush"]
    static mut FLUSH: Flush;
}

static REAL: OnceLock<Flush> = OnceLock::new();
static BEAT: OnceLock<Beat> = OnceLock::new();
/// Of a refresh. An answer within a quarter counts for the kit as none, and it would sleep for the rest of a whole one.
const AT_ONCE: f64 = 0.3;

thread_local! {
    /// When this thread was last told to draw.
    static TOLD: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// How often the kit was given the better one.
static KEPT: AtomicU32 = AtomicU32::new(0);

/// Before the first window opens.
pub fn keep() -> Result<()> {
    if REAL.get().is_some() {
        return Ok(());
    }
    // SAFETY: the call has this shape in every version that has it. Nothing asks for a picture yet.
    unsafe {
        let Some(beat) = GetProcAddress(LoadLibraryW(w!("dcomp.dll"))?, s!("DCompositionWaitForCompositorClock"))
        else {
            return Ok(());
        };
        let _ = BEAT.set(std::mem::transmute::<unsafe extern "system" fn() -> isize, Beat>(beat));
        crate::pages::swap(&raw mut FLUSH, flush, &REAL)
    }
}

/// Stands where the system's own call stood.
unsafe extern "system" fn flush() -> HRESULT {
    // SAFETY: the system's own, which takes nothing.
    let real = || REAL.get().map_or(HRESULT(-1), |real| unsafe { real() });
    if std::thread::current().name() != Some(WAITS) {
        return real();
    }
    let one = apart();
    let said = if rested(one) {
        std::thread::sleep(Duration::from_secs_f64(one * AT_ONCE));
        HRESULT(0)
    } else if strikes() {
        KEPT.fetch_add(1, Ordering::Relaxed);
        HRESULT(0)
    } else {
        real()
    };
    TOLD.set(Some(Instant::now()));
    said
}

/// Nothing was drawn for longer than a refresh. While pictures follow each other the kit asks again at once.
/// Where Windows does not say how long that is, nobody can know, and the strike decides.
fn rested(one: f64) -> bool {
    one > 0.0 && TOLD.get().is_some_and(|told| told.elapsed().as_secs_f64() > one)
}

/// Waits for the next strike. One that comes at once counts for the kit as none, and it would sleep past the one after it
/// with a clock of its own. So then it is the one after it.
fn strikes() -> bool {
    let Some(beat) = BEAT.get() else { return false };
    let began = Instant::now();
    // SAFETY: it waits for nothing else, and for no longer than told.
    let struck = || unsafe { beat(0, std::ptr::null(), LOST) } == 0;
    struck() && (began.elapsed().as_secs_f64() >= apart() / 4.0 || struck())
}

/// Seconds from one picture of the screen to the next, as the kit counts them.
pub fn apart() -> f64 {
    let mut it = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    // SAFETY: it fills in what we gave it, which says how large it is.
    let _ = unsafe { DwmGetCompositionTimingInfo(Default::default(), &mut it) };
    f64::from(it.rateRefresh.uiDenominator) / f64::from(it.rateRefresh.uiNumerator.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dwm::DwmFlush;

    /// Red without the line in `keep`: the kit's thread then waits for `DwmFlush` itself.
    #[test]
    fn the_thread_that_waits_for_a_picture_gets_the_clock_of_the_screen() {
        keep().unwrap();
        if BEAT.get().is_none() {
            return;
        }
        let asks = |name: &str| {
            let asks = || (0..5).map(|_| unsafe { DwmFlush() }).filter(Result::is_ok).count();
            let before = KEPT.load(Ordering::Relaxed);
            let answers = std::thread::Builder::new().name(name.into()).spawn(asks).unwrap().join().unwrap();
            (answers, KEPT.load(Ordering::Relaxed) - before)
        };
        // Where no screen is on the clock says nothing, and the old way has to answer. Without any screen neither does, and
        // the kit has to hear that too.
        let (on, answers) = (strikes(), if crate::tests::has_screen() { 5 } else { 0 });
        if answers == 0 {
            println!("NOT CHECKED: there is no screen here whose beat one could keep");
        }
        assert_eq!(asks(WAITS), (answers, if on { 5 } else { 0 }));
        assert_eq!(asks("another"), (answers, 0), "who wants to know that all is on the screen gets what it asked for");
    }

    /// Windows does not always say how often the screen is drawn. An answer at once is none for the kit, which then slept a
    /// whole refresh by its own clock at every picture, though the clock of the screen still struck.
    #[test]
    fn without_a_refresh_rate_no_picture_is_the_first_after_a_rest() {
        TOLD.set(Instant::now().checked_sub(Duration::from_secs(1)));
        assert!(rested(1.0 / 60.0));
        assert!(!rested(0.0));
    }

    /// Somebody types into a window that stands still. The picture before is long shown, and yet the key waited for the next
    /// strike, and for the one after it when that came at once: one refresh of the screen and more, before any work.
    #[test]
    fn the_first_picture_after_a_rest_waits_for_no_strike() {
        keep().unwrap();
        if !crate::tests::has_screen() || !strikes() {
            println!("NOT CHECKED: there is no screen here whose beat one could keep");
            return;
        }
        let one = apart();
        let asks = move || {
            // Each time at another moment between two strikes.
            let takes = |n: u32, waits: &dyn Fn()| {
                std::thread::sleep(Duration::from_secs_f64(one * (3.0 + f64::from(n) / 41.0)));
                let began = Instant::now();
                waits();
                began.elapsed().as_secs_f64() / one
            };
            let (mut struck, mut waits): (Vec<_>, Vec<_>) = (0..41)
                .map(|n| (takes(n, &|| assert!(strikes())), takes(n, &|| unsafe { DwmFlush() }.unwrap())))
                .unzip();
            struck.sort_by(f64::total_cmp);
            waits.sort_by(f64::total_cmp);
            // And the one right after it keeps the beat: never two in one refresh.
            let again = Instant::now();
            let then: Vec<_> = (0..20).map(|_| unsafe { DwmFlush() }).collect();
            assert!(then.iter().all(Result::is_ok));
            (struck[20], waits[20], again.elapsed().as_secs_f64() / one)
        };
        let (strike, middle, twenty) =
            std::thread::Builder::new().name(WAITS.into()).spawn(asks).unwrap().join().unwrap();
        assert!(twenty > 18.0, "20 pictures in the time of {twenty:.1}");
        // The kit takes less than a quarter for no answer. And no fixed time: one is held against the other on this computer.
        assert!(middle >= 0.25 && middle < strike * 0.75, "{middle:.2} of a refresh, and {strike:.2} until a strike");
    }
}
