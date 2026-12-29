//! Which programs take this computer, and which folders of Nova its disk. Only somebody who looks at it lets this look.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nova_agents::runs;
use nova_model::{
    ThingId,
    health::{By, Takes},
};

use crate::{Host, lock};

/// The first question needs two looks, and they are so far apart.
const APART: Duration = Duration::from_millis(250);
/// What was seen longer ago says nothing about now.
const OLD: Duration = Duration::from_secs(10);
/// So many other programs have a name of their own, those that take most.
const NAMED: usize = 8;
/// So long a folder counts as large as it was.
const HOLDS: Duration = Duration::from_secs(300);
const GIGA: f32 = (1u64 << 30) as f32;

/// One program as it is now.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub id: u32,
    pub parent: u32,
    /// Only to tell two apart that had the same number, one after the other.
    pub born: u64,
    pub name: String,
    /// Time of processors that it had until now.
    pub time: Duration,
    pub bytes: u64,
}

/// When that was, and the time that each program had by then.
type Look = (Instant, HashMap<(u32, u64), Duration>);

#[derive(Default)]
pub struct Seen {
    last: Mutex<Option<Look>>,
    folders: Mutex<Option<(Instant, Vec<Takes>)>>,
}

impl Host {
    /// `named`: with the names of other programs. They stay on this computer.
    pub fn takes(self: &Arc<Self>, named: bool) -> Vec<Takes> {
        let mut last = lock(&self.takes.last);
        if last.as_ref().is_none_or(|it| it.0.elapsed() > OLD) {
            *last = Some(looked(&(self.limits.programs)()));
        }
        let (at, was) = last.as_ref().expect("looked just now");
        std::thread::sleep(APART.saturating_sub(at.elapsed()));
        let all = (self.limits.programs)();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let time = at.elapsed().as_secs_f32() * cores;
        let mut marks: HashMap<u32, By> = HashMap::from([(std::process::id(), By::Nova)]);
        marks.extend(self.terminals.shells().into_iter().map(|it| (it.program.0, By::Session(it.thing))));
        for (session, ids) in runs::programs() {
            marks.extend(ids.into_iter().map(|id| (id, By::Session(ThingId(session)))));
        }
        for (thing, job, ids) in self.job_programs() {
            marks.extend(ids.into_iter().map(|id| (id, By::Job { thing, job })));
        }
        let takes = sums(&all, was, time, &marks, named);
        // Two windows that ask at once do not make the time between two looks too short.
        if at.elapsed() >= APART * 4 {
            *last = Some(looked(&all));
        }
        takes
    }

    /// How much the folders of Nova hold. One question at a time walks through them.
    pub fn folders(&self) -> Vec<Takes> {
        let mut known = lock(&self.takes.folders);
        if let Some((_, all)) = known.as_ref().filter(|it| it.0.elapsed() < HOLDS) {
            return all.clone();
        }
        let all = folders(&self.folder);
        *known = Some((Instant::now(), all.clone()));
        all
    }

    /// Takes away what is made again when it is needed. The next question counts anew.
    pub fn clear(&self) {
        let mut known = lock(&self.takes.folders);
        previews(&self.folder).iter().for_each(|it| _ = std::fs::remove_dir_all(it));
        *known = None;
    }
}

fn looked(all: &[Program]) -> Look {
    (Instant::now(), all.iter().map(|it| ((it.id, it.born), it.time)).collect())
}

/// What each takes, Nova's own first. `time`: so many seconds all processors had since `was`.
fn sums(
    all: &[Program],
    was: &HashMap<(u32, u64), Duration>,
    time: f32,
    marks: &HashMap<u32, By>,
    named: bool,
) -> Vec<Takes> {
    let by_id: HashMap<u32, &Program> = all.iter().map(|it| (it.id, it)).collect();
    let me = by_id.get(&std::process::id()).map(|it| it.name.as_str());
    let whose = |it: &Program| {
        let mut at = it;
        for _ in 0..64 {
            let own = marks.get(&at.id).cloned().or_else(|| (Some(at.name.as_str()) == me).then_some(By::Nova));
            match own {
                Some(By::Nova) if web(&it.name) => return By::Pages,
                Some(by) => return by,
                None => {}
            }
            // A number is given again: nobody was started by one that is younger.
            match by_id.get(&at.parent) {
                Some(up) if up.id != at.id && up.born <= at.born => at = up,
                _ => break,
            }
        }
        By::Other(if named { it.name.clone() } else { String::new() })
    };
    let (mut ours, mut others): (Vec<Takes>, BTreeMap<String, Takes>) = Default::default();
    for it in all {
        let by = whose(it);
        // One that began since then had all of its time since then.
        let passed = it.time.saturating_sub(was.get(&(it.id, it.born)).copied().unwrap_or_default());
        let (busy, size) = ((passed.as_secs_f32() / time.max(0.001)).min(1.0), it.bytes as f32 / GIGA);
        let one = match &by {
            By::Other(name) => {
                Some(others.entry(name.clone()).or_insert_with(|| Takes { by: by.clone(), busy: 0.0, size: 0.0 }))
            }
            _ => ours.iter_mut().find(|it| it.by == by),
        };
        match one {
            Some(one) => (one.busy, one.size) = (one.busy + busy, one.size + size),
            None => ours.push(Takes { by, busy, size }),
        }
    }
    let order = |it: &Takes| match it.by {
        By::Nova => 0,
        By::Pages => 1,
        _ => 2,
    };
    ours.sort_by_key(order);
    // A program that takes much of either is worth its name.
    let whole = |all: &BTreeMap<String, Takes>, of: fn(&Takes) -> f32| all.values().map(of).sum::<f32>().max(0.001);
    let (busy, size) = (whole(&others, |it| it.busy), whole(&others, |it| it.size));
    let weight = |it: &Takes| (it.busy / busy).max(it.size / size);
    let mut others: Vec<Takes> = others.into_values().collect();
    others.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    let rest = others.split_off(NAMED.min(others.len()));
    let rest = rest.into_iter().reduce(|a, b| Takes {
        by: By::Other(String::new()),
        busy: a.busy + b.busy,
        size: a.size + b.size,
    });
    ours.into_iter().chain(others).chain(rest.map(|it| Takes { by: By::Other(String::new()), ..it })).collect()
}

/// The programs that draw web pages for whoever started them.
fn web(name: &str) -> bool {
    name == "msedgewebview2" || name.starts_with("com.apple.WebKit")
}

/// The copies of helpers, what the web keeps, and the rest: the sessions with their files.
fn folders(data: &Path) -> Vec<Takes> {
    let one = |by, bytes: u64| Takes { by, busy: 0.0, size: bytes as f32 / 1e9 };
    let [copies, pages] = ["copies", "pages"].map(|name| bytes(&data.join(name)));
    let again = previews(data).iter().map(|it| bytes(it)).sum();
    let all = [
        (By::Nova, bytes(data).saturating_sub(copies + pages + again)),
        (By::Pages, pages),
        (By::Copies, copies),
        (By::Previews, again),
    ];
    all.into_iter().filter(|it| it.1 > 0).map(|(by, it)| one(by, it)).collect()
}

/// The models that Blender made for the window. How a page looked before an agent worked on it lies beside them, and in
/// `small` how one looked when a turn ended: nobody can make those again.
fn previews(data: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(data.join("previews")).into_iter().flatten().flatten().map(|it| it.path());
    all.filter(|it| it.is_dir() && it.file_name().is_some_and(|it| it != "both")).collect()
}

/// All below it. A link is not followed, and what cannot be read is left out. Of a file that is open, as our own work is,
/// the folder says on Windows how large it was when somebody closed it last: there the file itself is asked.
fn bytes(folder: &Path) -> u64 {
    let (mut left, mut sum) = (vec![folder.to_owned()], 0);
    while let Some(at) = left.pop() {
        for it in std::fs::read_dir(at).into_iter().flatten().flatten() {
            match if cfg!(windows) { it.path().symlink_metadata() } else { it.metadata() } {
                Ok(about) if about.is_dir() => left.push(it.path()),
                Ok(about) if about.is_file() => sum += about.len(),
                _ => {}
            }
        }
    }
    sum
}

pub use system::programs;

#[cfg(windows)]
mod system {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::time::Duration;

    use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
    use windows_sys::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

    use super::Program;

    /// The beginning of what the system says of each: the headers of Windows name only a few of these.
    #[repr(C)]
    struct One {
        next: u32,
        threads: u32,
        /// What belongs to it alone, as the Task Manager counts it.
        private: i64,
        faults: [u32; 2],
        cycles: u64,
        born: i64,
        user: i64,
        kernel: i64,
        name: UNICODE_STRING,
        priority: i32,
        id: usize,
        parent: usize,
    }

    /// So much room the last answer took. The system goes through all of them before it says that there is too little.
    static ROOM: AtomicUsize = AtomicUsize::new(128 << 10);

    /// One question for all of them, so that no program is opened.
    pub fn programs() -> Vec<Program> {
        let mut room = vec![0u64; ROOM.load(Relaxed)];
        for _ in 0..6 {
            let (bytes, mut needs) = (size_of_val(&*room) as u32, 0);
            // SAFETY: the size is that of the room, in bytes.
            let said = unsafe {
                NtQuerySystemInformation(SystemProcessInformation, room.as_mut_ptr().cast(), bytes, &raw mut needs)
            };
            match said {
                0 => return read(&room),
                STATUS_INFO_LENGTH_MISMATCH => {
                    room = vec![0; (needs.max(bytes) as usize / 8) * 5 / 4];
                    ROOM.store(room.len(), Relaxed);
                }
                _ => break,
            }
        }
        vec![]
    }

    fn read(room: &[u64]) -> Vec<Program> {
        let (mut all, mut at) = (vec![], 0);
        while at + size_of::<One>() <= size_of_val(room) {
            // SAFETY: it lies whole in the room, where the system wrote one, and each begins at a multiple of eight.
            let it = unsafe { &*room.as_ptr().byte_add(at).cast::<One>() };
            // The first one is no program: it has the time in which nobody did anything.
            if it.id != 0 {
                let name = if it.name.Buffer.is_null() {
                    String::new()
                } else {
                    // SAFETY: the name lies in the same room, as long as it says.
                    String::from_utf16_lossy(unsafe {
                        std::slice::from_raw_parts(it.name.Buffer, usize::from(it.name.Length) / 2)
                    })
                };
                let bare = name
                    .len()
                    .checked_sub(4)
                    .filter(|end| name.is_char_boundary(*end) && name[*end..].eq_ignore_ascii_case(".exe"));
                all.push(Program {
                    id: it.id as u32,
                    parent: it.parent as u32,
                    born: it.born as u64,
                    name: bare.map_or(name.as_str(), |end| &name[..end]).into(),
                    time: Duration::from_nanos((it.user + it.kernel).max(0) as u64 * 100),
                    bytes: it.private.max(0) as u64,
                });
            }
            if it.next == 0 {
                break;
            }
            at += it.next as usize;
        }
        all
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{CStr, c_int};
    use std::time::Duration;

    use super::Program;

    /// What belongs to somebody else says nothing, and is left out.
    #[allow(deprecated, reason = "the other crate that has the clock is a dependency for two numbers")]
    pub fn programs() -> Vec<Program> {
        let mut ids = vec![0 as c_int; 8 << 10];
        // SAFETY: the size is that of the row, in bytes, and it says how many it wrote.
        let many = unsafe { libc::proc_listallpids(ids.as_mut_ptr().cast(), size_of_val(&*ids) as c_int) };
        ids.truncate(usize::try_from(many).unwrap_or(0));
        let mut step = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: it fills in two numbers.
        unsafe { libc::mach_timebase_info(&raw mut step) };
        let step = f64::from(step.numer.max(1)) / f64::from(step.denom.max(1));
        ids.into_iter().filter_map(|id| one(id, step)).collect()
    }

    unsafe extern "C" {
        /// Whom the system asks for a yes when this program wants one. The Activity Monitor puts them together by it, too.
        fn responsibility_get_pid_responsible_for_pid(id: libc::pid_t) -> libc::pid_t;
    }

    /// For whom this program works.
    pub fn works_for(id: c_int) -> u32 {
        // SAFETY: it takes a number and gives one, also for a program that is gone.
        unsafe { responsibility_get_pid_responsible_for_pid(id) as u32 }
    }

    fn one(id: c_int, step: f64) -> Option<Program> {
        // SAFETY: plain rows of numbers, for which zeros are right as well.
        let (mut about, mut takes): (libc::proc_bsdinfo, libc::rusage_info_v2) = unsafe { std::mem::zeroed() };
        let size = size_of_val(&about) as c_int;
        // SAFETY: both live until the calls return, and are as large as was said.
        let told = unsafe {
            libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut about).cast(), size) == size
                && libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()) == 0
        };
        let name = |letters: &[libc::c_char]| {
            let bytes: Vec<u8> = letters.iter().map(|it| *it as u8).chain([0]).collect();
            CStr::from_bytes_until_nul(&bytes).map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
        };
        told.then(|| {
            let name = Some(name(&about.pbi_name)).filter(|it| !it.is_empty()).unwrap_or_else(|| name(&about.pbi_comm));
            Program {
                id: id as u32,
                // The system itself starts those that draw web pages, for the window that shows them.
                parent: if super::web(&name) { works_for(id) } else { about.pbi_ppid },
                born: about.pbi_start_tvsec * 1_000_000 + about.pbi_start_tvusec,
                name,
                time: Duration::from_nanos(((takes.ri_user_time + takes.ri_system_time) as f64 * step) as u64),
                bytes: takes.ri_phys_footprint,
            }
        })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    pub fn programs() -> Vec<super::Program> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::JobId;
    use uuid::Uuid;

    fn program(id: u32, parent: u32, name: &str, ms: u64, giga: f32) -> Program {
        Program {
            id,
            parent,
            born: id.into(),
            name: name.into(),
            time: Duration::from_millis(ms),
            bytes: (giga * GIGA) as u64,
        }
    }

    /// One second on one core: its milliseconds are thousandths of the computer.
    fn takes(all: &[Program], marks: &[(u32, By)], named: bool) -> Vec<(By, u32, f32)> {
        let marks = marks.iter().cloned().collect();
        let all = sums(all, &HashMap::new(), 1.0, &marks, named);
        all.into_iter().map(|it| (it.by, (it.busy * 1000.0).round() as u32, (it.size * 10.0).round() / 10.0)).collect()
    }

    #[test]
    fn a_program_belongs_to_whoever_started_it_and_strangers_have_a_name_only_here() {
        let (thing, job) = (ThingId(Uuid::from_u128(1)), JobId(Uuid::from_u128(2)));
        let all = [
            program(10, 1, "nova", 20, 0.1),
            program(11, 10, "msedgewebview2", 30, 0.2),
            program(12, 11, "msedgewebview2", 10, 0.2),
            program(20, 10, "claude", 100, 0.5),
            program(21, 20, "node", 50, 0.1),
            program(30, 20, "npm", 200, 0.3),
            program(40, 1, "msedgewebview2", 5, 0.4),
            program(41, 1, "Mail", 300, 1.0),
            // Its parent's number was given again to one that is younger.
            program(5, 20, "clock", 1, 0.0),
        ];
        let marks = [(10, By::Nova), (20, By::Session(thing)), (30, By::Job { thing, job })];
        let ours = [
            (By::Nova, 20, 0.1),
            (By::Pages, 40, 0.4),
            (By::Session(thing), 150, 0.6),
            (By::Job { thing, job }, 200, 0.3),
        ];
        let here = takes(&all, &marks, true);
        assert_eq!(here[..4], ours);
        let other = |name: &str| By::Other(name.into());
        assert_eq!(here[4..], [(other("Mail"), 300, 1.0), (other("msedgewebview2"), 5, 0.4), (other("clock"), 1, 0.0)]);
        let far = takes(&all, &marks, false);
        assert_eq!(
            (&far[..4], &far[4..]),
            (&ours[..], &[(other(""), 306, 1.4)][..]),
            "another computer hears only the sum"
        );
    }

    #[test]
    fn of_many_programs_the_largest_have_a_name_and_the_rest_is_one() {
        let all: Vec<_> = (1..=20).map(|n| program(n, 0, &format!("p{n}"), u64::from(n), 0.0)).collect();
        let said = takes(&all, &[], true);
        assert_eq!((said.len(), &said[0].0), (NAMED + 1, &By::Other("p20".into())));
        assert_eq!(said[NAMED], (By::Other(String::new()), (1..=12).sum(), 0.0));
    }

    #[test]
    fn only_what_it_did_since_the_last_look_counts() {
        let was = HashMap::from([((1, 1), Duration::from_millis(900)), ((2, 7), Duration::from_millis(500))]);
        let said =
            sums(&[program(1, 0, "a", 1000, 0.0), program(2, 0, "b", 300, 0.0)], &was, 1.0, &HashMap::new(), true);
        let busy = |name: &str| said.iter().find(|it| it.by == By::Other(name.into())).unwrap().busy;
        assert!(
            (busy("a") - 0.1).abs() < 0.001 && (busy("b") - 0.3).abs() < 0.001,
            "the second one is new under an old number"
        );
    }

    #[test]
    fn folders_are_counted_apart_and_a_folder_that_is_not_there_is_not_said() {
        let room = tempfile::tempdir().unwrap();
        let put = |at: &str, bytes: usize| {
            let at = room.path().join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, vec![0; bytes]).unwrap();
        };
        put("work.db", 3_000_000);
        put("copies/one/deep/file", 5_000_000);
        put("previews/both/one-0.png", 1_000_000);
        put("previews/ab12/state.glb", 4_000_000);
        put("small/cd34", 2_000_000);
        let said: Vec<_> = folders(room.path()).into_iter().map(|it| (it.by, (it.size * 1000.0).round())).collect();
        assert_eq!(said, [(By::Nova, 6.0), (By::Copies, 5.0), (By::Previews, 4.0)]);
        // Our own work is open as long as Nova runs.
        let mut open = std::fs::File::create(room.path().join("work.db-wal")).unwrap();
        std::io::Write::write_all(&mut open, &vec![0; 7_000_000]).unwrap();
        assert_eq!((folders(room.path())[0].size * 1000.0).round(), 13.0);
        // How a page looked stays: nobody can make that again.
        assert_eq!(previews(room.path()), [room.path().join("previews").join("ab12")]);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_system_says_what_this_program_takes() {
        let find = || system::programs().into_iter().find(|it| it.id == std::process::id()).expect("this one is there");
        let was = find();
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            std::hint::black_box(0);
        }
        let now = find();
        let took = (now.time - was.time).as_secs_f32();
        assert!((0.1..=30.0).contains(&took) && now.born == was.born, "{took} s");
        assert!((1 << 20..8u64 << 30).contains(&now.bytes), "{} bytes", now.bytes);
        let name = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
        assert!(!now.name.is_empty() && name.starts_with(&now.name), "{} is {name}", now.name);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "the next one starts it, under another name"]
    fn waits_for_a_line() {
        _ = std::io::stdin().read_line(&mut String::new());
    }

    /// On a Mac the web pages of Nova were programs of others, and the card over the memory did not have them.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_draws_web_pages_belongs_to_the_window_that_shows_them() {
        use std::process::{Command, Stdio};
        let room = tempfile::tempdir().unwrap();
        let parent = |name: &str| {
            let program = room.path().join(name);
            std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
            let mut run = Command::new(program);
            run.args(["--ignored", "--exact", "takes::tests::waits_for_a_line"]);
            let mut runs = run.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
            let it = system::programs().into_iter().find(|it| it.id == runs.id());
            drop(runs.stdin.take());
            runs.wait().unwrap();
            it.expect("it waits for a line").parent
        };
        // The system says the same of this test and of all that it starts.
        let me = std::process::id();
        assert_eq!([parent("com.apple.WebKit.Test"), parent("another")], [system::works_for(me as i32), me]);
    }

    /// `cargo nextest run -p nova-host --run-ignored only -E 'test(what_one_look_costs)' --no-capture`
    #[test]
    #[ignore = "a number to read"]
    fn what_one_look_costs() {
        let time = || system::programs().into_iter().find(|it| it.id == std::process::id()).unwrap().time;
        let all = system::programs();
        let (_, times) = looked(&all);
        let cost = |does: &dyn Fn()| {
            let was = time();
            (0..200).for_each(|_| does());
            (time() - was) / 200
        };
        let asks = cost(&|| _ = std::hint::black_box(system::programs()));
        let adds = cost(&|| _ = std::hint::black_box((sums(&all, &times, 1.0, &HashMap::new(), true), looked(&all))));
        println!("{} programs, one look: {asks:?} to ask the system, {adds:?} to add it up", all.len());
    }
}
