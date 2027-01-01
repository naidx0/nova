//! What one of Nova's programs has on Windows outside of its job. Windows puts a program of its Store, PowerShell 7 and Python
//! among them, into a job of its own and not into that of whoever starts it, and ours neither names nor ends it.
//!
//! Notepad and the Windows Terminal are of the Store too. What an agent opened there is the person's from then on, with all
//! that they do in it, and nobody ends that. They share the word of the session, so the word alone says little. Nova ends only
//! what it knows to be the agent's own: whoever started it was in the job or is known like this itself, it is made for a
//! console, and it was started so that somebody else hears it or sees it. All else is at most named, and the person can end it.
//!
//! By number and birth, as a number is given again. Nobody makes a list of all programs for it alone before the end.

use super::*;
use nova_first::{Joins, Start};
use std::fs;

pub struct Beside {
    session: Uuid,
    /// When the program itself began.
    born: i64,
    joins: Arc<Joins>,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    /// In the job now, and when each began.
    inside: HashMap<u32, i64>,
    /// Gone from there, or gone from `found`: when each began, and when it was heard that it went. Between the two the number
    /// was its own. Nothing: it was gone before anybody could ask when it began.
    past: HashMap<u32, (Option<i64>, i64)>,
    found: Vec<Proc>,
    /// Looked at, and it is not the agent's.
    others: HashSet<(u32, i64)>,
}

static ALL: Mutex<Vec<Weak<Beside>>> = Mutex::new(vec![]);

/// What is beside the jobs now, as of the last look: what the next engine ends when this one is killed.
pub fn beside() -> Vec<(u32, i64)> {
    every().iter().flat_map(|it| it.known().found.iter().map(|it| (it.id, it.born)).collect::<Vec<_>>()).collect()
}

/// Ends those that an engine before this one wrote down, but for what has come to have a window.
pub fn end_those(all: &[(u32, i64)]) {
    let procs = system::procs();
    let there: Vec<&Proc> = procs.iter().filter(|it| all.contains(&(it.id, it.born))).collect();
    let theirs = persons(&procs, |id| there.iter().any(|it| it.id == id));
    there.into_iter().filter(|it| !theirs.contains(&it.id)).for_each(|it| system::end(it, true));
}

pub(super) fn look(procs: &[Proc]) {
    every().iter().for_each(|it| _ = it.sees(procs));
}

/// All that Nova knows to be its own commands' or an agent's: in a job, or beside one.
pub(super) fn owned(procs: &[Proc]) -> HashSet<u32> {
    look(procs);
    let mut all = HashSet::new();
    for it in every() {
        let known = it.known();
        let inside = |it: &&Proc| known.inside.get(&it.id) == Some(&it.born) || known.found.contains(it);
        all.extend(procs.iter().filter(inside).map(|it| it.id));
    }
    all
}

fn every() -> Vec<Arc<Beside>> {
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|it| it.strong_count() > 0);
    all.iter().filter_map(Weak::upgrade).collect()
}

impl Beside {
    /// `joins`: of its job, from before it was in there.
    pub fn of(session: Uuid, program: u32, joins: Arc<Joins>) -> Arc<Self> {
        let born = system::birth(program).unwrap_or_else(now);
        let it = Arc::new(Self { session, born, joins, known: Mutex::default() });
        ALL.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(&it));
        it
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is there now, and it is known from then on.
    pub(crate) fn sees(&self, procs: &[Proc]) -> Vec<Proc> {
        let (mut all, mut again) = self.looks(procs, false);
        for more in [2, 1, 0] {
            if !again {
                break;
            }
            sleep(Duration::from_millis(3));
            (all, again) = self.looks(&system::procs(), more == 0);
        }
        all
    }

    /// And whether only a later list can say whose one of them is. `last`: there is none.
    fn looks(&self, procs: &[Proc], last: bool) -> (Vec<Proc>, bool) {
        let known = &mut *self.known();
        known.hears(&self.joins.news());
        if procs.is_empty() {
            return (known.found.clone(), false);
        }
        let there: HashMap<u32, i64> = procs.iter().map(|it| (it.id, it.born)).collect();
        let (stay, gone) = known.found.iter().partition(|it| there.get(&it.id) == Some(&it.born));
        known.found = stay;
        known.past.extend(Vec::<Proc>::from_iter(gone).iter().map(|it| (it.id, (Some(it.born), now()))));
        known.others.retain(|it| there.get(&it.0) == Some(&it.1));
        let windows = std::cell::LazyCell::new(windows);
        let mut ours: HashSet<u32> = known.found.iter().map(|it| it.id).collect();
        ours.extend(known.inside.iter().filter(|it| there.get(it.0) == Some(it.1)).map(|it| *it.0));
        let mut again = false;
        loop {
            let mut more = false;
            for it in procs.iter().filter(|it| it.born >= self.born && it.id != std::process::id()) {
                // A list from a moment ago does not know yet who is in the job.
                if ours.contains(&it.id)
                    || known.inside.contains_key(&it.id)
                    || known.others.contains(&(it.id, it.born))
                {
                    continue;
                }
                if it.parent != 0 && !known.may_start(it.parent, &ours) {
                    continue;
                }
                let Some(start) = nova_first::start(it.id, SESSION) else { continue };
                // Nobody stands there when somebody younger has that number by now.
                let by = if it.parent == 0 { start.by } else { it.parent };
                match known.started(by, it.born, &ours, &there) {
                    Some(true) => {}
                    // It came and went since the last look, and this list is from before that.
                    None if !last => {
                        again = true;
                        continue;
                    }
                    _ => {
                        known.looked_at(it);
                        continue;
                    }
                }
                let shows = windows.contains(&it.id) || windows.contains(&it.parent);
                if !shows && self.is_its_own(it, &start, procs, &ours, known) {
                    ours.insert(it.id);
                    known.found.push(*it);
                    more = true;
                } else {
                    known.looked_at(it);
                }
            }
            if !more {
                break;
            }
        }
        if !known.found.is_empty() {
            let theirs = persons(procs, |id| known.found.iter().any(|it| it.id == id));
            known.others.extend(procs.iter().filter(|it| theirs.contains(&it.id)).map(|it| (it.id, it.born)));
            known.found.retain(|it| !theirs.contains(&it.id));
        }
        (known.found.clone(), again)
    }

    fn is_its_own(&self, it: &Proc, start: &Start, procs: &[Proc], ours: &HashSet<u32>, known: &Known) -> bool {
        let told = start.told.as_ref().and_then(|it| it.parse().ok());
        if start.opens_a_console || told != Some(self.session) || kind(it.id) != Some(CONSOLE) {
            return false;
        }
        let console = start.console;
        // Whoever has it in a console of ours stands in none that the person sees.
        let by = |id: u32| procs.iter().find(|it| it.id == id).map(|it| it.parent);
        let shares =
            console.is_some_and(|id| known.inside.contains_key(&id) || by(id).is_some_and(|it| ours.contains(&it)));
        let terminal =
            || console.and_then(system::file).is_some_and(|it| it.to_lowercase().ends_with("openconsole.exe"));
        shares || start.heard && !terminal()
    }

    /// Those that were found and are there still. Nobody else is looked at.
    pub(crate) fn there(&self) -> Vec<u32> {
        self.known().found.iter().filter(|it| system::birth(it.id) == Some(it.born)).map(|it| it.id).collect()
    }

    /// Ends them, once the job itself was ended.
    pub fn end(&self) {
        for _ in 0..4 {
            let all = self.sees(&system::procs());
            if all.is_empty() {
                return;
            }
            all.iter().for_each(|it| system::end(it, true));
        }
    }
}

impl Known {
    fn may_start(&self, id: u32, ours: &HashSet<u32>) -> bool {
        ours.contains(&id) || self.past.contains_key(&id) || self.inside.contains_key(&id)
    }

    /// Whether one that is known has started this. The number of whoever did it may be another's by now: nobody was started
    /// by one that is younger.
    fn started(&self, by: u32, born: i64, ours: &HashSet<u32>, there: &HashMap<u32, i64>) -> Option<bool> {
        let gone = self.past.get(&by);
        match there.get(&by).filter(|it| **it <= born) {
            Some(_) if ours.contains(&by) => Some(true),
            // One that has just ended is in the list for a moment yet.
            Some(it) => gone.map_or(Some(false), |gone| gone.0.map(|gone| gone == *it)),
            // And out of it a moment before anybody is told.
            None => {
                let before = |it: &i64| *it <= born;
                let gone = gone.is_some_and(|(began, went)| began.as_ref().is_none_or(before) && born <= *went);
                Some(gone || self.inside.get(&by).is_some_and(before))
            }
        }
    }

    /// Not the agent's. It could be about to become something else when it has just begun.
    fn looked_at(&mut self, it: &Proc) {
        if now() - it.born > 2_000 {
            self.others.insert((it.id, it.born));
        }
    }

    fn hears(&mut self, news: &[(u32, bool)]) {
        let went: HashMap<u32, usize> =
            news.iter().enumerate().filter(|it| !it.1.1).map(|(at, it)| (it.0, at)).collect();
        for (at, (id, came)) in news.iter().enumerate() {
            // Somebody else can have the number of one that has gone again.
            let there = *came && went.get(id).is_none_or(|went| *went < at);
            if let Some(born) = there.then(|| system::birth(*id)).flatten() {
                self.inside.insert(*id, born);
                self.past.remove(id);
            } else {
                let born = self.inside.remove(id);
                self.past.insert(*id, (born, now()));
            }
        }
    }
}

/// Those `beside` a job that are the person's: each that is made for windows, has one on the screen or had one when somebody
/// looked, with all under it.
pub(crate) fn persons(procs: &[Proc], beside: impl Fn(u32) -> bool) -> HashSet<u32> {
    static SHOWN: Mutex<Vec<Proc>> = Mutex::new(vec![]);
    let windows = windows();
    let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    shown.retain(|it| procs.iter().any(|now| now.is(it)));
    let shows = |it: &&Proc| beside(it.id) && (windows.contains(&it.id) || kind(it.id) == Some(WINDOWS));
    shown.extend(procs.iter().filter(shows));
    let mut all: HashSet<u32> = shown.iter().map(|it| it.id).collect();
    let more = below(procs, |id| all.contains(&id));
    all.extend(more.iter().map(|it| it.id));
    shown.extend(more);
    shown.sort_by_key(|it| (it.id, it.born));
    shown.dedup();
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

/// What its file says that it is made for.
const WINDOWS: u16 = 2;
const CONSOLE: u16 = 3;

pub(crate) fn kind(id: u32) -> Option<u16> {
    let (mut start, file) = (vec![], fs::File::open(system::file(id)?).ok()?);
    std::io::Read::read_to_end(&mut std::io::Read::take(file, 4096), &mut start).ok()?;
    let at = u32::from_le_bytes(start.get(0x3c..0x40)?.try_into().ok()?) as usize;
    Some(u16::from_le_bytes(start.get(at + 0x5c..at + 0x5e)?.try_into().ok()?))
}
