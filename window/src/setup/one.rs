//! Only one window for each folder of work. Whoever opens a second one gets the first: it comes to the front and hears what
//! the second was started for.
//!
//! The kit hands that over, but it cannot stop again to be the one, and a program that opens a newer version has to. So a
//! locked file says who it is, and a second one that this one can be told something. The kit also gives a name back only when
//! the program has ended, which can take seconds after its window went. So there are several names, a window takes the first
//! that is free, and a third file says which.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

use nova_setup::Only;

/// How long the window before this one may take to be gone, or one that opens to hear something.
const LEAVES: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_millis(20);
/// So many windows of one folder can be on their way out at the same time.
const NAMES: u8 = 9;

pub struct One {
    folder: PathBuf,
    args: Vec<String>,
}

/// What came of asking for the place of the only window.
pub enum Place<T> {
    Mine,
    /// Another one is it, and heard what this one was started for.
    Told,
    /// Another one is it, and is not told anything because of this.
    Not(T),
}

/// What this program holds. Free again when it ends, however it ends.
static HELD: Mutex<Held> = Mutex::new(Held { window: None, hears: None, told: false, closes: false });

struct Held {
    /// This is the one window.
    window: Option<File>,
    /// And it can be told something.
    hears: Option<File>,
    /// The kit gave this program the name of the one before already, because that one answered nobody.
    told: bool,
    closes: bool,
}

fn held() -> MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// This window is closing. It can be told nothing any more, so who opens Nova now waits until all is kept and opens then.
/// Else that one asks here, hears nothing, and opens beside.
pub fn closes() {
    let mut held = held();
    (held.closes, held.hears) = (true, None);
}

pub fn leaves() {
    *held() = Held { window: None, hears: None, told: false, closes: true };
}

/// Check the old process before its exit can release the lock for it.
#[cfg(all(windows, feature = "harness"))]
pub fn report_release(when: &str) {
    if crate::pages::asks("one") && held().window.is_none() {
        eprintln!("{} released {when}", std::process::id());
    }
}

impl One {
    /// `args`: what the other window hears when there is one.
    pub fn of(data: &Path, args: &[String]) -> Self {
        let _ = std::fs::create_dir_all(data);
        Self { folder: std::fs::canonicalize(data).unwrap_or_else(|_| data.into()), args: args.into() }
    }

    fn file(&self, name: &str) -> std::io::Result<File> {
        File::options().write(true).create(true).truncate(false).open(self.folder.join(name))
    }

    /// The same for the same folder in every version of Nova, and short: a socket is called so.
    pub(super) fn id(&self, name: u8) -> String {
        let hash = self.folder.as_os_str().as_encoded_bytes().iter();
        let hash = hash.fold(0xcbf2_9ce4_8422_2325_u64, |all, b| (all ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
        if name == 0 { format!("nova-{hash:016x}") } else { format!("nova-{hash:016x}-{name}") }
    }

    /// Whether some window can be told something, and what stands there about it: its name, and which program it is.
    fn who(&self) -> Option<String> {
        // Shared: several look at the same time, and none of them may take another one for the window.
        self.file("hears.lock")
            .ok()?
            .try_lock_shared()
            .is_err()
            .then(|| std::fs::read_to_string(self.folder.join("hears")).unwrap_or_default())
    }

    /// Takes a name. True when it can be told something from now on.
    fn named(&self) -> bool {
        let Some(name) = (0..NAMES).find(|name| stencil_platform::claim_instance(&self.id(*name))) else {
            return false;
        };
        std::fs::write(self.folder.join("hears"), format!("{name} {}", std::process::id())).is_ok()
    }

    /// From now on this one can be told something.
    pub fn hears(self) {
        std::thread::spawn(move || {
            // It opened in the stead of one that answered nobody. When that one is gone, this is the one.
            let beside = held().window.is_none();
            if beside
                && let Ok(window) = self.file("window.lock")
                && window.lock().is_ok()
            {
                let mut held = held();
                held.window = (!held.closes).then_some(window);
            }
            let until = Instant::now() + LEAVES;
            while Instant::now() < until {
                let mut held = held();
                if held.closes {
                    return;
                }
                if held.told || self.named() {
                    held.hears = self.file("hears.lock").ok().filter(|file| file.lock().is_ok());
                    return;
                }
                drop(held);
                sleep(AGAIN);
            }
        });
    }
}

impl One {
    /// Whether a window of this folder is open, also when only the small one is left. That one hears nothing of it.
    pub fn is_there(&self) -> bool {
        self.file("window.lock").is_ok_and(|it| matches!(it.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    }

    /// `not`: gets the number of the program that is the window now, before that one is told anything.
    pub fn place<T>(&self, mut not: impl FnMut(u32) -> Option<T>) -> Place<T> {
        let until = Instant::now() + LEAVES;
        // Better two windows than none.
        let Ok(one) = self.file("window.lock") else { return Place::Mine };
        while Instant::now() < until {
            if one.try_lock().is_ok() {
                *held() = Held { window: Some(one), hears: None, told: false, closes: false };
                return Place::Mine;
            }
            if let Some(who) = self.who() {
                let (name, pid) = who.split_once(' ').unwrap_or_default();
                if let Some(it) = pid.parse().ok().and_then(&mut not) {
                    return Place::Not(it);
                }
                if !stencil_platform::single_instance(&self.id(name.parse().unwrap_or(0)), self.args.clone()) {
                    return Place::Told;
                }
                // Nobody took it. Either that window went while it was asked, and there is a place or another one to ask, or it
                // hangs, and this one opens in its stead.
                if self.who() == Some(who) {
                    *held() = Held { window: None, hears: None, told: true, closes: false };
                    return Place::Mine;
                }
            }
            sleep(AGAIN);
        }
        Place::Mine
    }
}

impl Only for One {
    fn claim(&self) -> bool {
        !matches!(self.place(|_| None::<()>), Place::Told)
    }

    fn release(&self) {
        leaves();
    }
}
