#[path = "unix.rs"]
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::ends as turns;
#[cfg(unix)]
pub use unix::{behind, goes_behind};

#[cfg(not(unix))]
pub fn turns() {}

#[cfg(not(unix))]
pub fn behind(_: u32) {}
pub fn draws() {}
pub fn brings() {}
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
    false
}
pub fn remote() -> bool {
    false
}
pub struct Work;
pub fn work() -> Work {
    Work
}

pub fn on_power() -> bool {
    true
}
pub struct Awake;
pub fn awake() -> Option<Awake> {
    None
}

/// This clock stands still while the computer sleeps, on a Mac as on Linux.
pub fn awake_for() -> std::time::Duration {
    static FROM: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    FROM.elapsed()
}
