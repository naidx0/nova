//! Who comes first when the computer is busy: the picture and the person's keys, then the engine that hands words to the
//! window, then what agents and terminals run. That uses all that is left, and everything when nobody else wants it.
//!
//! The plan and its numbers: `docs/plans/load.md`. What a system has no way for does nothing there.

#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "other.rs")]
mod system;

mod alone;
mod disk;
mod lean;
#[cfg(windows)]
mod seen;
pub use alone::{alone, output, status};
pub use disk::{clears, patient, puts, whole};
pub use lean::{gives_back, heap, heard, lean};

#[cfg(windows)]
pub use seen::{Seen, seen};
#[cfg(windows)]
mod joins;
#[cfg(windows)]
mod told;
#[cfg(windows)]
pub use joins::Joins;
#[cfg(windows)]
pub use system::{programs, started};
#[cfg(windows)]
pub use told::{Start, start, told};

/// Once the window of this thread is small for so long, others may have the memory that `draws` keeps for it. When it comes
/// back it has its share again.
#[cfg(windows)]
pub use system::lends;

/// A program that was just started, and all that it starts, stands behind the window. On a Mac and on Linux `pid` leads
/// a group of its own. Nothing is lost when it cannot be done: the program runs as any other.
pub fn behind(pid: u32) {
    system::behind(pid);
}

/// The same for the program that calls it, between its fork and its exec: then nothing that it starts was ever in front.
#[cfg(unix)]
pub fn goes_behind() {
    system::goes_behind();
}

/// The thread that calls this makes the picture and hears the keys. First thing in it.
pub fn draws() {
    system::draws();
}

/// The thread that calls this hands words on to a window: each thread of the engine, and those that listen to it.
pub fn brings() {
    system::brings();
}

/// Threads of this program that stand below everything else on the computer stand as any other from now on. The driver of the
/// graphics card starts such ones and waits for them, and beside a busy build they had no turn for half a minute. How many there were.
pub fn lifts() -> usize {
    system::lifts()
}

/// The person told the system to save power. A battery alone is not that.
pub fn saves_power() -> bool {
    system::saves_power()
}

/// Whoever sits here sees this computer from another one, by Remote Desktop. It can begin and end while a program runs. A
/// Mac does not tell.
pub fn remote() -> bool {
    system::remote()
}

/// The computer runs on the wall and not on a battery.
pub fn on_power() -> bool {
    system::on_power()
}

/// The computer does not go to sleep by itself as long as this is held, whoever sits there. Its screen may go dark, and
/// closing the lid still sends it to sleep. The system lets go of it when this program ends in any way.
#[must_use = "it ends when this is dropped"]
pub struct Awake(#[allow(dead_code, reason = "held for its end")] Option<system::Awake>);

pub fn awake() -> Awake {
    Awake(system::awake())
}

/// What the system says of the whole computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// It goes to sleep, or this program is told to end, as when somebody shuts the computer down.
    Goes,
    /// It is awake again.
    Back,
}

/// So long the system waits for what was said when it goes. Nobody sees that, and a few packets need less.
const LEAVES: std::time::Duration = std::time::Duration::from_millis(200);

type Hears = Box<dyn Fn(Turn) + Send + Sync>;
static HEARS: std::sync::OnceLock<Hears> = std::sync::OnceLock::new();

/// Hears each turn from now on, on a thread of its own. Only the first one that asks does. While it hears `Goes` the
/// computer still has its net.
pub fn turns(hears: impl Fn(Turn) + Send + Sync + 'static) {
    if HEARS.set(Box::new(hears)).is_ok() {
        system::turns();
    }
}

fn turned(turn: Turn) {
    let Some(hears) = HEARS.get() else { return };
    hears(turn);
    if turn == Turn::Goes {
        std::thread::sleep(LEAVES);
    }
}

/// How long this computer was awake, from some moment on. It stands still while the computer sleeps, as the clock on the wall
/// does not.
pub fn awake_for() -> std::time::Duration {
    system::awake_for()
}

/// Nobody can see this window, because it is small or others lie over all of it. `window` is its `HWND`. On a Mac the
/// kit hears that from the system, so there it is always no.
pub fn covered(window: isize) -> bool {
    system::covered(window)
}

/// Whether the person wants less movement, where the system says so in this session. Remote Desktop switches the animations of
/// a session off by itself, whatever the person chose.
pub fn less_motion(system: bool) -> bool {
    system::less_motion(system)
}

/// Something moves in a window that can be seen, as long as this is held, also when another window is in front.
#[must_use = "it ends when this is dropped"]
pub struct AtWork(#[allow(dead_code, reason = "held for its end")] system::Work);

pub fn at_work() -> AtWork {
    AtWork(system::work())
}
