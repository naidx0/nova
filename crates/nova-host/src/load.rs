//! How busy this computer is, for the windows that show it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nova_model::{Down, Lacks, health::Load};
use tokio::time::sleep;

use crate::Host;

/// No window hears it more often than this.
const EVERY: Duration = Duration::from_secs(2);
/// From the first look, which only asks where the clocks stand, to the second. A Mac counts on once in a second.
pub(crate) const FIRST: Duration = Duration::from_millis(if cfg!(target_os = "macos") { 1100 } else { 250 });

/// As many bytes as a gigabyte has.
#[cfg(any(windows, target_os = "macos"))]
const GIGA: f32 = (1u64 << 30) as f32;

/// Idle and whole processor time until now, in steps of the system's own.
#[derive(Clone, Copy, Default)]
pub struct Clock {
    idle: u64,
    all: u64,
    net: [u64; 2],
    /// When that was.
    at: Option<Instant>,
}

impl Clock {
    /// What happened since the last call. Nothing on the first, and on systems that Nova cannot ask yet.
    pub fn since_last(&mut self) -> Option<Load> {
        let (clock, used, all) = system::now()?;
        let clock = Self { net: system::net().unwrap_or_default(), at: Some(Instant::now()), ..clock };
        let was = std::mem::replace(self, clock);
        let passed = clock.all.checked_sub(was.all).filter(|_| was.all > 0 && clock.all > was.all)?;
        let idle = clock.idle.saturating_sub(was.idle);
        let time = clock.at?.duration_since(was.at?).as_secs_f32().max(0.001);
        // A cable that was pulled out takes its count along.
        let net = [0, 1].map(|way| clock.net[way].saturating_sub(was.net[way]) as f32 / time);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        Some(Load { busy: 1.0 - (idle as f32 / passed as f32).min(1.0), cores, used, all, net, disk: disk() })
    }
}

fn disk() -> Option<[f32; 2]> {
    crate::health::disk(&std::env::home_dir()?).ok().map(|it| it.map(|it| it as f32 / 1e9))
}

/// Whether there is room for a program that perhaps nobody needs: a gigabyte is free, and no battery runs low.
pub fn spare() -> bool {
    system::now().is_none_or(|(_, used, all)| all - used >= 1.0) && system::battery().is_none_or(|full| full >= 20)
}

/// Whether this computer runs short of memory. `was`: it did at the last look. Where nobody can say it does not.
pub fn short(was: bool) -> bool {
    system::memory().is_some_and(|it| runs_short(was, it))
}

/// What is free and all there is, in bytes, and whether the system itself warns, where it has a word for that.
type Memory = (u64, u64, Option<bool>);

/// It begins at a tenth or 2 GB, whatever is less, or with the word of the system. It is over only with twice as much, for
/// what goes makes room, and nothing is to come and go at the edge.
fn runs_short(was: bool, (free, all, warns): Memory) -> bool {
    let low = (all / 10).min(2 << 30);
    warns.unwrap_or(free < low) || was && free < 2 * low
}

/// So many gigabytes and so much of the processor stay free when another helper begins.
const FREE: (f32, f32) = (1.5, 0.1);
/// What one will take, until that is seen: gigabytes, and processors.
const TAKES: (f32, f32) = (0.3, 0.5);
/// So long it is not seen yet.
const NEW: Duration = Duration::from_secs(5);
/// Where nobody can say how full the computer is.
const BLIND: usize = 8;

/// How much of this computer is free for helpers. It is measured from one look to the next.
#[derive(Default)]
pub struct Room {
    clock: Clock,
    seen: Option<Load>,
    new: Vec<Instant>,
}

impl Room {
    /// How many more fit beside so many. Nothing: ask again in a moment, it takes two looks.
    pub fn fits(&mut self, beside: usize) -> Option<usize> {
        if system::now().is_none() {
            return Some(BLIND.saturating_sub(beside));
        }
        let since = self.clock.at.map(|at| at.elapsed());
        if since.is_none_or(|since| since >= FIRST) {
            let load = self.clock.since_last();
            // One look long ago says nothing about now.
            let near = since.is_some_and(|since| since < 3 * NEW);
            self.seen = load.filter(|_| near);
        }
        self.new.retain(|at| at.elapsed() < NEW);
        self.seen.as_ref().map(|load| more(load, beside, self.new.len()))
    }

    /// The same on a computer that is this full.
    pub fn fits_in(&mut self, load: Load, beside: usize) -> usize {
        self.seen = Some(load);
        self.new.retain(|at| at.elapsed() < NEW);
        more(&load, beside, self.new.len())
    }

    /// What there is too little of for one more beside so many.
    pub fn lacks(&self, beside: usize) -> Lacks {
        self.seen.as_ref().map_or(Lacks::Room, |load| lacks(load, beside, self.new.len()))
    }

    /// Another one begins.
    pub fn takes(&mut self) {
        self.new.push(Instant::now());
    }
}

/// How many more there is room for beside so many, when so many have begun that are not seen in this yet. Half as many as the
/// computer has cores work also when others keep all of it busy: most of the time they wait for their model, and the system
/// shares out the rest. Without memory nobody begins.
fn more(load: &Load, beside: usize, new: usize) -> usize {
    let [memory, processor] = each(load, beside, new);
    memory.min(processor)
}

/// Of the two the one that lets fewer begin.
fn lacks(load: &Load, beside: usize, new: usize) -> Lacks {
    let [memory, processor] = each(load, beside, new);
    if memory <= processor { Lacks::Memory } else { Lacks::Processor }
}

/// For how many more there is memory, and for how many the processor is free enough.
fn each(load: &Load, beside: usize, new: usize) -> [usize; 2] {
    let steps = |free: f32, least: f32, each: f32| {
        let left = free - new as f32 * each - least;
        if left < 0.0 { 0 } else { (left / each) as usize + 1 }
    };
    let least = (load.cores as usize / 2).saturating_sub(beside);
    let free = steps(1.0 - load.busy, FREE.1, TAKES.1 / load.cores.max(1) as f32);
    [steps(load.all - load.used, FREE.0, TAKES.0), free.max(least)]
}

/// How full the battery is that a Mac runs on, in its own words.
#[cfg(any(test, target_os = "macos"))]
fn battery_in(says: &str) -> Option<u8> {
    let (before, _) = says.split_once('%').filter(|_| says.contains("'Battery Power'"))?;
    before[before.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].parse().ok()
}

/// Tells the windows that asked, and looks at nothing while none does.
pub(crate) async fn tell(host: Arc<Host>) {
    loop {
        host.looked_at.notified().await;
        let mut clock = Clock::default();
        clock.since_last();
        sleep(FIRST).await;
        // It ends only when the pause after the last one is over, so that asking again brings none sooner.
        while host.core().windows.values().any(|w| w.busy) {
            if let Some(load) = clock.since_last() {
                host.core().send(&Down::Busy(load), |w| w.busy);
            }
            sleep(EVERY).await;
        }
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    use super::GIGA;

    pub fn now() -> Option<(super::Clock, f32, f32)> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: all of them live until the calls return, and `memory` says how large it is.
        let told =
            unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 && GlobalMemoryStatusEx(&mut memory) != 0 };
        if !told {
            return None;
        }
        let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        // The time of the kernel holds that of being idle.
        let clock = super::Clock { idle: ticks(idle), all: ticks(kernel) + ticks(user), ..Default::default() };
        let all = memory.ullTotalPhys;
        Some((clock, all.saturating_sub(memory.ullAvailPhys) as f32 / GIGA, all as f32 / GIGA))
    }

    pub fn memory() -> Option<super::Memory> {
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: it lives until the call returns, and says how large it is.
        let told = unsafe { GlobalMemoryStatusEx(&mut memory) != 0 };
        told.then_some((memory.ullAvailPhys, memory.ullTotalPhys, None))
    }

    /// How full the battery is, in hundredths. Nothing while the computer does not run on one.
    pub fn battery() -> Option<u8> {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut now = SYSTEM_POWER_STATUS::default();
        // SAFETY: `now` lives until the call returns.
        let told = unsafe { GetSystemPowerStatus(&mut now) != 0 };
        (told && now.ACLineStatus == 0 && now.BatteryLifePercent <= 100).then_some(now.BatteryLifePercent)
    }

    /// What every real network card counted since it is there: in, out.
    pub fn net() -> Option<[u64; 2]> {
        use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        // SAFETY: the system fills in where its table lies. It holds as many rows as it says, and is given back once.
        unsafe {
            if GetIfTable2(&raw mut table) != 0 {
                return None;
            }
            let all = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
            // The first bit: a card, and nothing made up on top of one.
            let real = all.iter().filter(|it| it.InterfaceAndOperStatusFlags._bitfield & 1 == 1);
            let sum = real.fold([0, 0], |[a, b], it| [a + it.InOctets, b + it.OutOctets]);
            FreeMibTable(table.cast());
            Some(sum)
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::sync::OnceLock;

    use super::GIGA;

    /// The kernel counts how often one asks for it, so it is asked for once.
    #[allow(deprecated)]
    fn host() -> libc::mach_port_t {
        static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
        // SAFETY: it takes nothing and always answers.
        *HOST.get_or_init(|| unsafe { libc::mach_host_self() })
    }

    /// So many numbers about its memory the system is asked for: up to the last that is read here, and that one closes with the
    /// eight bytes behind it. `HOST_VM_INFO64_COUNT` names more than macOS knows, and it wrote a warning for each time.
    pub const PAGES: libc::mach_msg_type_number_t =
        (std::mem::offset_of!(libc::vm_statistics64, swapped_count) / size_of::<libc::integer_t>()) as _;

    /// How many of them it gave. Nothing when it does not say it.
    pub fn asks(pages: &mut libc::vm_statistics64) -> Option<libc::mach_msg_type_number_t> {
        let mut count = PAGES;
        // SAFETY: there is room for at least `PAGES` numbers in `pages`.
        let told =
            unsafe { libc::host_statistics64(host(), libc::HOST_VM_INFO64, (&raw mut *pages).cast(), &mut count) };
        (told == libc::KERN_SUCCESS).then_some(count)
    }

    pub fn now() -> Option<(super::Clock, f32, f32)> {
        let mut ticks = [0u32; libc::HOST_CPU_LOAD_INFO_COUNT as usize];
        let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
        // SAFETY: `count` says how many numbers fit, and there are that many.
        let told =
            unsafe { libc::host_statistics64(host(), libc::HOST_CPU_LOAD_INFO, ticks.as_mut_ptr().cast(), &mut count) };
        // SAFETY: a plain row of numbers, for which nothing but zeros is right as well.
        let mut pages: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        if told != libc::KERN_SUCCESS || asks(&mut pages).is_none() {
            return None;
        }
        // SAFETY: both only read a number.
        let (page, whole) = unsafe { (libc::sysconf(libc::_SC_PAGESIZE), libc::sysconf(libc::_SC_PHYS_PAGES)) };
        let (page, whole) = (u64::try_from(page).ok()?, u64::try_from(whole).ok()?);
        // What programs hold, what cannot leave, and what is pressed together: as the system's own monitor counts it.
        let used = u64::from(pages.internal_page_count).saturating_sub(u64::from(pages.purgeable_count))
            + u64::from(pages.wire_count)
            + u64::from(pages.compressor_page_count);
        let clock = super::Clock {
            idle: u64::from(ticks[libc::CPU_STATE_IDLE as usize]),
            all: ticks.iter().copied().map(u64::from).sum(),
            ..Default::default()
        };
        Some((clock, (used * page) as f32 / GIGA, (whole * page) as f32 / GIGA))
    }

    pub fn memory() -> Option<super::Memory> {
        fn says<T: Default>(what: &std::ffi::CStr) -> Option<T> {
            let (mut is, mut size) = (T::default(), size_of::<T>());
            // SAFETY: a name that ends, and room for the one number that each of these is, with its size.
            let told =
                unsafe { libc::sysctlbyname(what.as_ptr(), (&raw mut is).cast(), &mut size, std::ptr::null_mut(), 0) };
            (told == 0 && size == size_of::<T>()).then_some(is)
        }
        // 1 is as always, 2 a warning, and with 4 the system ends programs. The other says how many hundredths are free.
        let warns = says::<i32>(c"kern.memorystatus_vm_pressure_level")? > 1;
        let (level, all) = (says::<i32>(c"kern.memorystatus_level")?, says::<u64>(c"hw.memsize")?);
        Some((all / 100 * u64::try_from(level).ok()?, all, Some(warns)))
    }

    /// How full the battery is, in hundredths. Nothing while the computer does not run on one.
    pub fn battery() -> Option<u8> {
        let says = nova_first::output(std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"])).ok()?;
        super::battery_in(&String::from_utf8_lossy(&says.stdout))
    }

    /// What every real network card counted since it is there: in, out.
    pub fn net() -> Option<[u64; 2]> {
        /// Ethernet, and Wi-Fi which counts as that.
        const CARD: u8 = 6;
        let mut name = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
        let mut bytes: Vec<u8> = vec![];
        let mut size = 0;
        // SAFETY: first it says how much room it needs, then it fills in no more than `size`, which is as long as `bytes`.
        unsafe {
            let ask = |name: &mut [i32; 6], to: *mut libc::c_void, size: &mut usize| {
                libc::sysctl(name.as_mut_ptr(), 6, to, size, std::ptr::null_mut(), 0) == 0
            };
            if !ask(&mut name, std::ptr::null_mut(), &mut size) {
                return None;
            }
            bytes.resize(size, 0);
            if !ask(&mut name, bytes.as_mut_ptr().cast(), &mut size) {
                return None;
            }
        }
        let (mut sum, mut at) = ([0, 0], 0);
        while let Some(head) = bytes[..size].get(at..at + 4) {
            let long = usize::from(u16::from_ne_bytes([head[0], head[1]]));
            if long == 0 {
                break;
            }
            let one = bytes[..size].get(at..at + long)?;
            if i32::from(head[3]) == libc::RTM_IFINFO2 && long >= size_of::<libc::if_msghdr2>() {
                // SAFETY: there are as many bytes as it takes, and any of them make a plain row of numbers.
                let it = unsafe { std::ptr::read_unaligned(one.as_ptr().cast::<libc::if_msghdr2>()) };
                if it.ifm_data.ifi_type == CARD {
                    sum = [sum[0] + it.ifm_data.ifi_ibytes, sum[1] + it.ifm_data.ifi_obytes];
                }
            }
            at += long;
        }
        Some(sum)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    pub fn now() -> Option<(super::Clock, f32, f32)> {
        None
    }

    pub fn memory() -> Option<super::Memory> {
        let says = std::fs::read_to_string("/proc/meminfo").ok()?;
        let of = |name: &str| {
            let line = says.lines().find_map(|line| line.strip_prefix(name))?;
            Some(line.split_whitespace().next()?.parse::<u64>().ok()? << 10)
        };
        Some((of("MemAvailable:")?, of("MemTotal:")?, None))
    }

    pub fn battery() -> Option<u8> {
        None
    }

    pub fn net() -> Option<[u64; 2]> {
        None
    }
}

#[cfg(test)]
mod short_tests {
    use super::*;

    /// How it stands after each of these looks, in tenths of a gigabyte that are free.
    fn stands(all: u64, warns: Option<bool>, looks: &[u64]) -> Vec<bool> {
        let mut was = false;
        let mut look = |free: &u64| {
            was = runs_short(was, ((*free << 30) / 10, all << 30, warns));
            was
        };
        looks.iter().map(&mut look).collect()
    }

    #[test]
    fn memory_is_short_from_a_tenth_and_no_more_from_two() {
        assert_eq!(stands(8, None, &[40, 9, 7, 9, 15, 17, 9, 7]), [false, false, true, true, true, false, false, true]);
        // A large one has much left at a tenth.
        assert_eq!(stands(64, None, &[60, 21, 19, 39, 41]), [false, false, true, true, false]);
    }

    #[test]
    fn a_mac_says_itself_when_memory_is_short() {
        assert_eq!(stands(16, Some(false), &[10, 1]), [false, false], "it presses what it can");
        assert_eq!(stands(16, Some(true), &[60]), [true]);
        assert!(
            runs_short(true, (3 << 30, 16 << 30, Some(false))) && !runs_short(true, (4 << 30, 16 << 30, Some(false)))
        );
    }

    #[test]
    fn what_is_missing_is_what_lets_fewer_begin() {
        let load = |used, busy| Load { busy, cores: 10, used, all: 16.0, net: [0.0; 2], disk: None };
        assert_eq!(lacks(&load(14.6, 0.2), 9, 0), Lacks::Memory);
        assert_eq!(lacks(&load(4.0, 1.0), 9, 0), Lacks::Processor);
        assert_eq!(
            lacks(&load(14.6, 1.0), 9, 0),
            Lacks::Memory,
            "without memory nobody begins, whatever else there is"
        );
        assert_eq!(lacks(&load(14.4, 0.2), 9, 1), Lacks::Memory, "the one that has just begun took the last of it");
        assert_eq!(Room::default().lacks(9), Lacks::Room, "nobody looked");
    }

    #[test]
    fn this_computer_says_how_much_is_free() {
        let (free, all, _) = system::memory().unwrap();
        assert!(free > 0 && free < all && all > 1 << 30, "{free} of {all}");
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn a_mac_says_how_full_the_battery_is_that_it_runs_on() {
        let says = |from: &str| {
            format!(
                "Now drawing from '{from}'\n -InternalBattery-0 (id=1)\t17%; discharging; 1:02 remaining present: true\n"
            )
        };
        assert_eq!(battery_in(&says("Battery Power")), Some(17));
        assert_eq!(battery_in(&says("AC Power")), None, "it does not run on it");
        assert_eq!(battery_in("Now drawing from 'AC Power'\n"), None, "it has none");
    }

    #[test]
    fn another_helper_needs_a_gigabyte_and_a_half_and_a_tenth_of_the_processor() {
        let load = |used, busy| Load { busy, cores: 10, used, all: 16.0, net: [0.0; 2], disk: None };
        assert_eq!(more(&load(14.6, 0.0), 9, 0), 0, "1.4 GB are too little");
        assert_eq!(more(&load(14.4, 0.0), 9, 0), 1);
        assert_eq!(more(&load(2.0, 0.91), 9, 0), 0, "the processor is full");
        assert_eq!(
            (more(&load(2.0, 0.89), 9, 0), more(&load(2.0, 0.89), 9, 1)),
            (1, 0),
            "one that has just begun counts before it is seen"
        );
        assert_eq!(more(&load(12.0, 0.2), 9, 0), 9, "2.5 GB are left for them");
    }

    /// Five were ordered beside a build, and three of them waited for it.
    #[test]
    fn half_as_many_as_there_are_cores_work_beside_a_computer_that_others_keep_busy() {
        let load = |used, cores| Load { busy: 1.0, cores, used, all: 16.0, net: [0.0; 2], disk: None };
        let more = |used, cores, beside| super::more(&load(used, cores), beside, 0);
        assert_eq!([2, 4, 5, 9].map(|beside| more(8.0, 10, beside)), [3, 1, 0, 0]);
        assert_eq!((more(8.0, 4, 2), more(8.0, 1, 0)), (0, 0), "a small one");
        assert_eq!((more(14.6, 10, 2), more(14.4, 10, 2)), (0, 1), "memory counts all the same");
    }

    #[test]
    fn room_takes_two_looks_and_then_a_number() {
        let mut room = Room::default();
        assert_eq!((room.fits(0), room.fits(0)), (None, None), "nobody guesses");
        std::thread::sleep(FIRST + Duration::from_millis(200));
        assert!(room.fits(0).is_some());
    }

    /// It was asked for more than it knows, and wrote a line about that into its own log every two seconds.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_is_asked_only_for_numbers_that_it_knows() {
        // SAFETY: a plain row of numbers, for which nothing but zeros is right as well.
        let mut pages: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        assert_eq!(system::asks(&mut pages), Some(system::PAGES));
        assert!(pages.wire_count > 0 && pages.internal_page_count > 0, "what is read of them is among them");
    }

    #[test]
    fn it_says_numbers_that_can_be() {
        let mut clock = Clock::default();
        assert_eq!(clock.since_last(), None, "it takes two looks");
        // Something to count. A Mac that was asked a few times says the same numbers until the second is over.
        let until = Instant::now() + std::time::Duration::from_secs(2);
        let it = loop {
            let soon = Instant::now() + std::time::Duration::from_millis(150);
            while Instant::now() < soon {
                std::hint::black_box(0);
            }
            if let Some(it) = clock.since_last() {
                break it;
            }
            assert!(Instant::now() < until, "it never said a number");
        };
        assert!(it.busy > 0.0 && it.busy <= 1.0 && it.used > 0.1 && it.used < it.all, "{it:?}");
        assert!(it.net.iter().all(|n| (0.0..1e11).contains(n)), "{it:?}");
        assert!(system::net().unwrap()[0] > 0, "no card ever got anything");
    }
}
