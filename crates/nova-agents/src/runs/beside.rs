//! What one of Nova's programs has on Windows outside of its job. Windows puts a program of its Store, PowerShell 7 and Python
//! among them, into a job of its own and not into that of whoever starts it, and ours neither names nor ends it.
//!
//! It is found by whoever started it, and when that one is gone by the word of its session. Each by number and birth: a
//! number is given again. Nobody makes a list of all programs for it alone before the end.
//!
//! Notepad and the Windows Terminal are of the Store too. What an agent opened there in a window is the person's from then on,
//! with all that runs under it: nobody ends it.

use super::*;
use std::fs;

pub struct Beside {
    session: Uuid,
    /// When the program itself began.
    born: i64,
    found: Mutex<Vec<Proc>>,
}

impl Beside {
    pub fn of(session: Uuid, program: u32) -> Self {
        Self { session, born: system::birth(program).unwrap_or_else(now), found: Mutex::default() }
    }

    /// What is there now, and it is known from then on. `job`: what is ours without a question.
    pub(crate) fn sees(&self, procs: &[Proc], job: &[u32]) -> Vec<Proc> {
        let next = self.next();
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        found.retain(|it| procs.iter().any(|now| now.is(it)));
        let there: HashSet<u32> = procs.iter().map(|it| it.id).collect();
        let mut ours: HashSet<u32> = found.iter().map(|it| it.id).chain(job.iter().copied()).collect();
        let young = |it: &Proc| it.born >= self.born && it.id != std::process::id();
        let left = |it: &&Proc| {
            !there.contains(&it.parent)
                && !ours.contains(&it.id)
                && young(it)
                && next.is_none_or(|next| it.born < next)
                && system::mark(it, true) == Some(self.session)
        };
        let mut new: Vec<Proc> = procs.iter().filter(left).copied().collect();
        ours.extend(new.iter().map(|it| it.id));
        new.extend(below(procs, |id| ours.contains(&id)));
        // One with the rights of an administrator is not Nova's to end, so Nova does not say that it is.
        new.retain(|it| young(it) && system::may_end(it));
        found.extend(new);
        if !found.is_empty() {
            let theirs = persons(procs, |id| found.iter().any(|it| it.id == id));
            found.retain(|it| !theirs.contains(&it.id));
        }
        found.clone()
    }

    /// Those that were found and are there still. Nobody else is looked at.
    pub(crate) fn there(&self) -> Vec<u32> {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        found.iter().filter(|it| system::birth(it.id) == Some(it.born)).map(|it| it.id).collect()
    }

    /// Ends them. `job`: what was ours and has just been ended. One of those can be there for a moment yet, and then it stands
    /// between us and what it started.
    pub(crate) fn end(&self, job: &[Proc]) {
        for _ in 0..4 {
            let procs = system::procs();
            let job: Vec<u32> = procs.iter().filter(|it| job.iter().any(|old| old.is(it))).map(|it| it.id).collect();
            let all = self.sees(&procs, &job);
            if all.is_empty() {
                return;
            }
            all.iter().for_each(|it| system::end(it, true));
        }
    }

    /// The same for a command that Nova runs in a terminal. `lets_go` ends what the terminal holds.
    pub fn end_of(&self, program: u32, lets_go: impl FnOnce()) {
        let all = self.sees(&system::procs(), &[program]);
        lets_go();
        self.end(&all);
    }

    /// When the session got its next program. What is younger than that is not for this one.
    fn next(&self) -> Option<i64> {
        let all = trees().into_iter().filter(|it| it.0 == Some(self.session));
        all.filter_map(|it| Some(it.1.beside()?.born)).filter(|it| *it > self.born).min()
    }
}

/// With the birth of each, before they are ended.
pub(crate) fn with_births(ids: &[u32]) -> Vec<Proc> {
    ids.iter().filter_map(|id| Some(Proc { id: *id, parent: 0, group: *id, born: system::birth(*id)? })).collect()
}

/// So long a program may take until its window is there.
const OPENS: i64 = 10_000;

/// Those `beside` a job that are the person's: each that has a window on the screen, or had one when somebody looked, with all
/// under it. Also one that is made to have a window and has just begun.
pub(crate) fn persons(procs: &[Proc], beside: impl Fn(u32) -> bool) -> HashSet<u32> {
    if cfg!(all()) {
        return HashSet::new();
    }
    static SHOWN: Mutex<Vec<Proc>> = Mutex::new(vec![]);
    let windows = windows();
    let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    shown.retain(|it| procs.iter().any(|now| now.is(it)));
    shown.extend(procs.iter().filter(|it| beside(it.id) && windows.contains(&it.id)));
    let under = |tops: &HashSet<u32>| below(procs, |id| tops.contains(&id));
    let mut all: HashSet<u32> = shown.iter().map(|it| it.id).collect();
    let more = under(&all);
    all.extend(more.iter().map(|it| it.id));
    shown.extend(more);
    let opens = |it: &&Proc| beside(it.id) && !all.contains(&it.id) && now() - it.born < OPENS && makes_windows(it.id);
    let soon: HashSet<u32> = procs.iter().filter(opens).map(|it| it.id).collect();
    all.extend(under(&soon).iter().map(|it| it.id).chain(soon));
    all
}

/// Whose windows are on the screen.
pub(crate) fn windows() -> HashSet<u32> {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
    };
    unsafe extern "system" fn one(window: HWND, all: LPARAM) -> i32 {
        let mut id = 0;
        // SAFETY: `all` is the set below, which outlives the call and is used by nobody else meanwhile.
        unsafe {
            if IsWindowVisible(window) != 0 && GetWindowThreadProcessId(window, &raw mut id) != 0 {
                (*(all as *mut HashSet<u32>)).insert(id);
            }
        }
        1
    }
    let mut all = HashSet::new();
    // SAFETY: the function is called only until this returns.
    unsafe { EnumWindows(Some(one), &raw mut all as LPARAM) };
    all
}

/// The file says whether it is a program with windows or one for a console.
fn makes_windows(id: u32) -> bool {
    let kind = || {
        let mut start = vec![];
        std::io::Read::read_to_end(&mut std::io::Read::take(fs::File::open(system::file(id)?).ok()?, 4096), &mut start)
            .ok()?;
        let at = u32::from_le_bytes(start.get(0x3c..0x40)?.try_into().ok()?) as usize;
        Some(u16::from_le_bytes(start.get(at + 0x5c..at + 0x5e)?.try_into().ok()?))
    };
    // `IMAGE_SUBSYSTEM_WINDOWS_GUI`.
    kind() == Some(2)
}
