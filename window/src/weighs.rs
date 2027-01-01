//! What this window takes in memory, by owner, for whoever wonders why it is so much: the person, who can send the file, and
//! `window/tests/starts.py`. Kinds, how many and how large. Never a word of a person, a name or a path.

use std::fmt::Write;

use nova_desk::{Strip, Weight};
use nova_model::{Kind, Profile};
use stencil_ui::{Document, Node, NodeId, NodeKind};

use crate::nova::Nova;
use crate::{changes, files, pages, shown, talk};

const FILE: &str = "memory.txt";
const MB: f64 = 1e6;

/// What of the heap is in use, and what was given back and stays with the program all the same. In bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Heap {
    used: usize,
    free: usize,
}

#[cfg(target_os = "macos")]
fn heap() -> Option<Heap> {
    // SAFETY: it only counts.
    let all = unsafe { libc::mstats() };
    Some(Heap { used: all.bytes_used, free: all.bytes_free })
}

/// Of the first thread, which is the one that draws. The others have heaps of their own there.
#[cfg(target_os = "linux")]
fn heap() -> Option<Heap> {
    // SAFETY: it only counts.
    let all = unsafe { libc::mallinfo2() };
    Some(Heap { used: all.uordblks + all.hblkhd, free: all.fordblks })
}

#[cfg(windows)]
fn heap() -> Option<Heap> {
    use windows::Win32::System::Memory::{GetProcessHeap, HEAP_SUMMARY, HeapSummary};
    let mut all = HEAP_SUMMARY { cb: size_of::<HEAP_SUMMARY>() as u32, ..HEAP_SUMMARY::default() };
    // SAFETY: the heap of this program lives as long as it does, and the summary is as large as it says.
    unsafe { HeapSummary(GetProcessHeap().ok()?, Default::default(), &raw mut all) }.ok().ok()?;
    Some(Heap { used: all.cbAllocated, free: all.cbCommitted.saturating_sub(all.cbAllocated) })
}

/// What this program holds beside its heap, by what Windows knows of it: other heaps, which are those of the system and of the
/// graphics, code that was made while it runs, as the driver of a card does, and the rest, pictures above all.
#[cfg(windows)]
fn beside() -> Vec<Weight> {
    use std::collections::HashMap;
    use windows::Win32::System::Memory::{
        GetProcessHeap, GetProcessHeaps, HEAP_SUMMARY, HeapSummary, MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION,
        PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_GUARD, VirtualQuery,
    };
    let (mut at, mut one) = (0_usize, MEMORY_BASIC_INFORMATION::default());
    // Each piece that somebody asked for: how much of it is there, whether it is code, and whether it is the stack of a thread.
    let mut pieces: HashMap<usize, (usize, bool, bool)> = HashMap::new();
    // SAFETY: it only asks, and there is room for the answer.
    while unsafe { VirtualQuery(Some(at as *const _), &raw mut one, size_of_val(&one)) } > 0 {
        if one.State == MEM_COMMIT && one.Type == MEM_PRIVATE {
            let is = pieces.entry(one.AllocationBase as usize).or_default();
            is.0 += one.RegionSize;
            is.1 |= one.Protect.0 & (PAGE_EXECUTE.0 | PAGE_EXECUTE_READ.0 | PAGE_EXECUTE_READWRITE.0) != 0;
            is.2 |= one.Protect.0 & PAGE_GUARD.0 != 0;
        }
        let Some(next) = (one.BaseAddress as usize).checked_add(one.RegionSize) else { break };
        at = next;
    }
    let mut heaps = vec![Default::default(); 256];
    // SAFETY: it writes no more than there is room for, and says how many there are.
    let many = unsafe { GetProcessHeaps(&mut heaps) } as usize;
    heaps.truncate(many);
    // SAFETY: the heap of this program lives as long as it does.
    let ours = unsafe { GetProcessHeap() }.ok();
    let holds = |heap: &_| {
        let mut all = HEAP_SUMMARY { cb: size_of::<HEAP_SUMMARY>() as u32, ..HEAP_SUMMARY::default() };
        // SAFETY: the summary is as large as it says. A heap that went away meanwhile says no.
        let is = unsafe { HeapSummary(*heap, Default::default(), &raw mut all) }.ok().is_ok();
        if is { all.cbCommitted } else { 0 }
    };
    let main = ours.as_ref().map_or(0, holds);
    let others: Vec<usize> = heaps.iter().filter(|it| Some(**it) != ours).map(holds).collect();
    let all = |what, which: fn(&(usize, bool, bool)) -> bool| {
        let (many, bytes) = pieces.values().filter(|it| which(it)).fold((0, 0), |sum, it| (sum.0 + 1, sum.1 + it.0));
        Weight { what, many, bytes }
    };
    let others = Weight { what: "other heaps", many: others.len(), bytes: others.iter().sum() };
    let mut rest = all("memory that is in no heap", |it| !it.1 && !it.2);
    rest.bytes = rest.bytes.saturating_sub(main + others.bytes);
    let mut said = vec![
        others,
        all("code that was made while it runs", |it| it.1),
        all("room for work done side by side", |it| it.2 && !it.1),
        rest,
    ];
    #[cfg(feature = "measure")]
    said.extend(trial::all());
    said
}

/// Trial: the pieces of the heap by size and by who made them, and what of them our own code asked for.
#[cfg(feature = "measure")]
#[allow(dead_code, unused_imports)]
pub mod trial {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

    use nova_desk::Weight;

    const SIZES: [(usize, &str); 9] = [
        (64, "to 64 bytes"),
        (256, "to 256 bytes"),
        (1 << 10, "to 1 KB"),
        (4 << 10, "to 4 KB"),
        (16 << 10, "to 16 KB"),
        (64 << 10, "to 64 KB"),
        (256 << 10, "to 256 KB"),
        (1 << 20, "to 1 MB"),
        (usize::MAX, "over 1 MB"),
    ];

    fn size(bytes: usize) -> usize {
        SIZES.iter().position(|it| bytes <= it.0).unwrap_or(8)
    }

    /// How many of each size are ours now, and how large they are together.
    static OURS: [[AtomicIsize; 2]; 9] = [const { [const { AtomicIsize::new(0) }; 2] }; 9];

    pub struct Counts;

    /// All of ours now, and the most since the last mark.
    static NOW: AtomicIsize = AtomicIsize::new(0);
    static MOST: AtomicIsize = AtomicIsize::new(0);

    fn more(bytes: usize, one: isize) {
        let at = &OURS[size(bytes)];
        at[0].fetch_add(one, Relaxed);
        at[1].fetch_add(one * bytes as isize, Relaxed);
        let now = NOW.fetch_add(one * bytes as isize, Relaxed) + one * bytes as isize;
        if one > 0 {
            MOST.fetch_max(now, Relaxed);
        }
    }

    #[cfg(windows)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetEnvironmentVariableA(name: *const u8, to: *mut u8, most: u32) -> u32;
        fn HeapCreate(flags: u32, first: usize, most: usize) -> usize;
        fn HeapAlloc(heap: usize, flags: u32, bytes: usize) -> *mut u8;
        fn HeapReAlloc(heap: usize, flags: u32, at: *mut u8, bytes: usize) -> *mut u8;
        fn HeapFree(heap: usize, flags: u32, at: *mut u8) -> i32;
    }

    /// A heap of our own, when `NOVA_TRY` says `ownold` or `ownnew`. 1: not asked yet, 0: none.
    static OWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

    #[cfg(not(windows))]
    fn own() -> usize {
        0
    }
    #[cfg(not(windows))]
    unsafe fn HeapAlloc(_: usize, _: u32, _: usize) -> *mut u8 {
        std::ptr::null_mut()
    }
    #[cfg(not(windows))]
    unsafe fn HeapReAlloc(_: usize, _: u32, at: *mut u8, _: usize) -> *mut u8 {
        at
    }
    #[cfg(not(windows))]
    unsafe fn HeapFree(_: usize, _: u32, _: *mut u8) -> i32 {
        0
    }

    #[cfg(windows)]
    fn own() -> usize {
        let it = OWN.load(Relaxed);
        if it != 1 {
            return it;
        }
        let mut said = [0_u8; 64];
        // SAFETY: a name that ends, and a place as large as it says. The first thread of the program comes here alone.
        let it = unsafe {
            let long = GetEnvironmentVariableA(c"NOVA_TRY".as_ptr().cast(), said.as_mut_ptr(), 64) as usize;
            let said = &said[..long.min(64)];
            match said {
                _ if said.starts_with(b"ownold") => HeapCreate(0, 0, 0),
                // HEAP_CREATE_SEGMENT_HEAP
                _ if said.starts_with(b"ownnew") => HeapCreate(0x100, 0, 0),
                _ => 0,
            }
        };
        OWN.store(it, Relaxed);
        it
    }

    /// The heap for it, when it is one of our own.
    fn of(it: Layout) -> Option<usize> {
        Some(own()).filter(|heap| *heap != 0 && it.align() <= 16)
    }

    // SAFETY: the system does it all, and beside it is only counted.
    unsafe impl GlobalAlloc for Counts {
        unsafe fn alloc(&self, it: Layout) -> *mut u8 {
            more(it.size(), 1);
            // SAFETY: as it came.
            unsafe { of(it).map_or_else(|| System.alloc(it), |heap| HeapAlloc(heap, 0, it.size())) }
        }
        unsafe fn alloc_zeroed(&self, it: Layout) -> *mut u8 {
            more(it.size(), 1);
            // SAFETY: as it came. 8 is HEAP_ZERO_MEMORY.
            unsafe { of(it).map_or_else(|| System.alloc_zeroed(it), |heap| HeapAlloc(heap, 8, it.size())) }
        }
        unsafe fn realloc(&self, at: *mut u8, it: Layout, new: usize) -> *mut u8 {
            more(new, 1);
            more(it.size(), -1);
            // SAFETY: as it came.
            unsafe { of(it).map_or_else(|| System.realloc(at, it, new), |heap| HeapReAlloc(heap, 0, at, new)) }
        }
        unsafe fn dealloc(&self, at: *mut u8, it: Layout) {
            more(it.size(), -1);
            // SAFETY: as it came.
            unsafe { of(it).map_or_else(|| System.dealloc(at, it), |heap| _ = HeapFree(heap, 0, at)) }
        }
    }

    fn named(words: String, many: usize, bytes: usize) -> Weight {
        Weight { what: words.leak(), many, bytes }
    }

    #[repr(C)]
    #[derive(Default)]
    struct Counted {
        cb: u32,
        faults: u32,
        sizes: [usize; 9],
    }

    #[cfg(windows)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(process: isize, to: *mut Counted, cb: u32) -> i32;
    }

    #[cfg(not(windows))]
    pub fn private() -> usize {
        let said = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
        let of = |what| said.lines().find(|it: &&str| it.starts_with(what)).and_then(|it| it.split_whitespace().nth(1)?.parse::<usize>().ok());
        of("Private_Dirty:").unwrap_or(0) << 10
    }

    /// What the whole program has to itself.
    #[cfg(windows)]
    pub fn private() -> usize {
        let mut it = Counted { cb: size_of::<Counted>() as u32, ..Counted::default() };
        // SAFETY: -1 is this program, and the place is as large as it says.
        unsafe { K32GetProcessMemoryInfo(-1, &raw mut it, size_of::<Counted>() as u32) };
        it.sizes[8]
    }

    fn held() -> [usize; 2] {
        let it = super::heap().unwrap_or_default();
        [it.used, it.used + it.free]
    }

    fn of_us() -> usize {
        OURS.iter().map(|it| it[1].load(Relaxed)).sum::<isize>().max(0) as usize
    }

    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static MARKS: std::sync::Mutex<Vec<(String, f64, [usize; 2], [usize; 2], usize)>> = std::sync::Mutex::new(vec![]);

    /// So much is there now.
    pub fn at(name: &str) {
        // Only for `starts.py --heap`: so the same program can be measured otherwise too.
        static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ASKED.get_or_init(|| std::env::var_os("NOVA_TRY").is_some()) {
            return;
        }
        let since = BEGAN.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1e3;
        let ours = [of_us(), MOST.swap(NOW.load(Relaxed), Relaxed).max(0) as usize];
        let now = (name.to_owned(), since, held(), ours, private());
        MARKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(now);
    }

    pub fn marks() -> Vec<Weight> {
        let all = MARKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mb = |it: usize| it as f64 / 1e6;
        all.iter()
            .enumerate()
            .map(|(n, (name, since, [used, held], [ours, most], private))| {
                let words = format!(
                    "trial, {n:02} at {since:.0} ms {name}: in use {:.2} of {:.2} held, ours {:.2} and at most {:.2}; private",
                    mb(*used),
                    mb(*held),
                    mb(*ours),
                    mb(*most)
                );
                named(words, 0, *private)
            })
            .collect()
    }

    /// What of each library can be written, and so is this program's alone, and what all of them are called.
    #[cfg(windows)]
    fn libraries(name: &dyn Fn(usize) -> String) -> Vec<Weight> {
        use windows::Win32::System::Memory::{MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, VirtualQuery};
        let (mut at, mut one) = (0_usize, MEMORY_BASIC_INFORMATION::default());
        let mut by: HashMap<usize, [usize; 2]> = HashMap::new();
        // SAFETY: it only asks, and there is room for the answer.
        while unsafe { VirtualQuery(Some(at as *const _), &raw mut one, size_of_val(&one)) } > 0 {
            if one.State == MEM_COMMIT && one.Type == MEM_IMAGE {
                let it = by.entry(one.AllocationBase as usize).or_default();
                it[0] += one.RegionSize;
                // Written, or a copy when it is written.
                if one.Protect.0 & 0xcc != 0 {
                    it[1] += one.RegionSize;
                }
            }
            let Some(next) = (one.BaseAddress as usize).checked_add(one.RegionSize) else { break };
            at = next;
        }
        let mut all: Vec<_> = by.into_iter().map(|(base, it)| (name(base), it)).collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.1[1]));
        let sum = all.iter().map(|it| it.1[1]).sum();
        let mut said = vec![named("trial, libraries, what can be written".into(), all.len(), sum)];
        said.extend(all.iter().take(14).map(|(name, it)| named(format!("trial, library {name} of {} KB", it[0] >> 10), 0, it[1])));
        let names: Vec<_> = all.iter().map(|it| &*it.0).collect();
        said.push(named(format!("trial, they are {}", names.join(" ")), 0, sum));
        said
    }

    /// Asks the heap to let go of what nobody uses, and says what came of it.
    #[cfg(windows)]
    fn lets_go() -> Vec<Weight> {
        use windows::Win32::System::Memory::{GetProcessHeap, HEAP_INFORMATION_CLASS, HeapCompact, HeapSetInformation};
        let says = |what: &str| {
            let [used, held] = held();
            named(format!("trial, {what}: in use {:.2} of {:.2} held; private", used as f64 / 1e6, held as f64 / 1e6), 0, private())
        };
        let mut said = vec![says("before it is asked")];
        // SAFETY: both only ask the heap of this program to let go of what nobody uses.
        unsafe {
            // HEAP_OPTIMIZE_RESOURCES_INFORMATION, version 1, and HeapOptimizeResources.
            let it = [1_u32, 0];
            let done = HeapSetInformation(None, HEAP_INFORMATION_CLASS(3), Some(it.as_ptr().cast()), 8);
            said.push(says(&format!("asked to hold less ({})", done.is_ok())));
            if let Ok(heap) = GetProcessHeap() {
                let most = HeapCompact(heap, Default::default());
                said.push(says(&format!("asked to close up ({most} the largest)")));
            }
        }
        said
    }

    /// What the compiler of Windows takes only because it is there.
    #[cfg(windows)]
    fn compiler() -> Vec<Weight> {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        use windows::core::w;
        let before = (private(), held());
        let began = std::time::Instant::now();
        // SAFETY: the system's own library.
        let (there, loaded) = unsafe {
            (
                GetModuleHandleW(w!("d3dcompiler_47.dll")).is_ok(),
                LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok(),
            )
        };
        let took = began.elapsed().as_secs_f64() * 1e3;
        let after = (private(), held());
        vec![named(
            format!(
                "trial, the compiler (there before {there}, loaded {loaded} in {took:.1} ms): private {} KB more, heap {} KB more; private",
                (after.0 as isize - before.0 as isize) >> 10,
                (after.1[1] as isize - before.1[1] as isize) >> 10
            ),
            0,
            after.0,
        )]
    }

    #[cfg(windows)]
    pub fn all() -> Vec<Weight> {
        at("asked");
        let mut said = found();
        said.extend(lets_go());
        said.extend(compiler());
        said
    }

    #[cfg(windows)]
    fn found() -> Vec<Weight> {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
        use windows::Win32::System::Memory::{
            GetProcessHeap, HeapLock, HeapUnlock, HeapWalk, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PROCESS_HEAP_ENTRY,
            VirtualQuery,
        };
        let ours: Vec<[isize; 2]> = OURS.iter().map(|it| [it[0].load(Relaxed), it[1].load(Relaxed)]).collect();
        // Room that lies beside the heap, so that nothing of it changes on the way.
        let mut found: Vec<(usize, usize, usize)> = Vec::with_capacity(3_000_000);
        // SAFETY: a trial. The heap is locked while it is walked, and only what it says is in use is read.
        unsafe {
            let Ok(heap) = GetProcessHeap() else { return vec![] };
            if HeapLock(heap).is_err() {
                return vec![];
            }
            let mut it = PROCESS_HEAP_ENTRY::default();
            while HeapWalk(heap, &raw mut it).is_ok() && found.len() < found.capacity() {
                // PROCESS_HEAP_ENTRY_BUSY
                if it.wFlags & 4 != 0 {
                    let first = if it.cbData >= 8 { it.lpData.cast::<usize>().read_unaligned() } else { 0 };
                    found.push((it.cbData as usize, first, it.lpData as usize));
                }
            }
            _ = HeapUnlock(heap);
        }
        let mut sizes = [[0_usize; 2]; 9];
        let (mut pages, mut by): (HashMap<usize, usize>, HashMap<(usize, usize), [usize; 2]>) = Default::default();
        for &(bytes, first, _) in &found {
            let at = size(bytes);
            sizes[at][0] += 1;
            sizes[at][1] += bytes;
            let base = *pages.entry(first >> 16).or_insert_with(|| {
                let mut one = MEMORY_BASIC_INFORMATION::default();
                // SAFETY: it only asks.
                let said = unsafe { VirtualQuery(Some(first as *const _), &raw mut one, size_of_val(&one)) };
                if first > 0xffff && said > 0 && one.Type == MEM_IMAGE { one.AllocationBase as usize } else { 0 }
            });
            let sum = by.entry((base, 0)).or_default();
            sum[0] += 1;
            sum[1] += bytes;
        }
        let name = |base: usize| {
            if base == 0 {
                return "nobody by its first word".to_owned();
            }
            let mut name = [0_u16; 260];
            // SAFETY: the base of a library that is there, and as much room as is said.
            let long = unsafe { GetModuleFileNameW(Some(HMODULE(base as *mut _)), &mut name) } as usize;
            String::from_utf16_lossy(&name[..long]).rsplit('\\').next().unwrap_or_default().to_lowercase()
        };
        let mut said = marks();
        said.extend(libraries(&name));
        for (at, it) in sizes.iter().enumerate() {
            said.push(named(format!("trial, heap {}", SIZES[at].1), it[0], it[1]));
            said.push(named(format!("trial, of it ours {}", SIZES[at].1), ours[at][0].max(0) as usize, ours[at][1].max(0) as usize));
        }
        let mut whose: Vec<_> = by.into_iter().collect();
        whose.sort_by_key(|it| std::cmp::Reverse(it.1[1]));
        said.extend(whose.iter().take(16).map(|it| named(format!("trial, made by {}", name(it.0.0)), it.1[0], it.1[1])));
        // The largest pieces one by one, those of one size together.
        let mut large: HashMap<usize, usize> = HashMap::new();
        found.iter().filter(|it| it.0 > 16 << 10).for_each(|it| *large.entry(it.0).or_default() += 1);
        let mut large: Vec<_> = large.into_iter().collect();
        large.sort_by_key(|it| std::cmp::Reverse(it.0 * it.1));
        said.extend(large.iter().take(30).map(|it| named(format!("trial, pieces of {} bytes", it.0), it.1, it.0 * it.1)));
        said
    }
}

/// Trial: nothing elsewhere.
#[cfg(not(feature = "measure"))]
pub mod trial {
    pub fn at(_: &str) {}
}

/// Elsewhere the heap of the system is all that is asked.
#[cfg(not(windows))]
fn beside() -> Vec<Weight> {
    #[cfg(feature = "measure")]
    return {
        trial::at("asked");
        trial::marks()
    };
    #[cfg(not(feature = "measure"))]
    vec![]
}

/// The heap keeps the pages of what was given back, for the next that asks. After a day that is a third of it, and once nobody
/// does anything the system can have them. It takes some milliseconds in which nobody else gets a new piece, so it is done
/// beside the window, and never while somebody is at work or words come: see `pace::Rate::set`. Not on Windows: asked
/// for it, its heap kept 18 MB after a day, and 19 when nobody asked.
#[cfg(not(windows))]
pub fn gives_back() {
    // Without a thread it is done the next time.
    _ = std::thread::Builder::new().name("gives back".into()).spawn(|| {
        #[cfg(target_os = "linux")]
        // SAFETY: it only tells the system which pages are free.
        unsafe {
            libc::malloc_trim(0);
        }
        #[cfg(target_os = "macos")]
        {
            unsafe extern "C" {
                fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
            }
            // SAFETY: no zone means all of them, and no goal as much as there is.
            unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        }
    });
}

/// All that stands in the window now, seen or not, without what the kit works out for it.
fn pieces(doc: &Document) -> Weight {
    let one = |it: &Node| {
        let words = if let NodeKind::Text(words) = &it.kind { words.capacity() } else { 0 };
        size_of::<Node>() + it.children.capacity() * size_of::<NodeId>() + words
    };
    Weight { what: "pieces of the window", many: doc.nodes.len(), bytes: doc.nodes.iter().map(|(_, it)| one(it)).sum() }
}

/// Every owner that is known, the largest first.
fn owners(doc: &Document, nova: &Nova) -> Vec<Weight> {
    let mut all = nova.desk.weighs();
    all.extend(files::weighs(nova));
    all.extend([
        pieces(doc),
        shown::pictures::weighs(nova),
        talk::sees::weighs(nova),
        pages::tiny::weighs(nova),
        pages::weighs(nova),
        changes::weighs(nova),
    ]);
    all.retain(|it| it.many > 0);
    all.sort_by_key(|it| std::cmp::Reverse(it.bytes));
    all
}

/// A line for each, and what none of them names.
fn says(all: &[Weight], heap: Option<Heap>, beside: &[Weight]) -> String {
    let mut to = String::new();
    let mut line = |bytes: usize, what: &str| _ = writeln!(to, "{:9.2} MB  {what}", bytes as f64 / MB);
    if let Some(it) = heap {
        line(it.used, "in use, of that:");
    }
    let known: usize = all.iter().map(|it| it.bytes).sum();
    all.iter().for_each(|it| line(it.bytes, &format!("{} ({})", it.what, it.many)));
    if let Some(it) = heap {
        line(it.used.saturating_sub(known), "what is not named here");
        beside.iter().for_each(|it| line(it.bytes, &format!("beside the heap, {} ({})", it.what, it.many)));
        line(it.free, "given back, and still with Nova");
    }
    to
}

/// Writes it into Nova's own folder and shows that file.
pub fn show(nova: &mut Nova) {
    nova.shut();
    let post = nova.post();
    nova.later(move |doc, nova| {
        let to = nova.data.join(FILE);
        let head = format!("Nova {}, {}\n\n", env!("CARGO_PKG_VERSION"), nova_setup::runs_on());
        let wrote = std::fs::write(&to, head + &says(&owners(doc, nova), heap(), &beside()));
        post.send(move |n: &mut Nova| {
            if let Err(why) = wrote {
                return n.tell(format!("Nova cannot write into its folder: {why}"));
            }
            let Some((url, name)) = nova_model::files::there(&to) else { return };
            n.act(|d| {
                let new = d.new_tab(Strip::Browser);
                d.start(new, Kind::Page { url, profile: Profile::Mine }, &name);
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use stencil_ui::{Key, Modifiers};

    use nova_desk::View;
    use nova_model::Kind;

    use crate::tests::Screen;

    /// After a day a third of the heap was given back and still lay with the window, in pages that nobody had anything in.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_was_given_back_goes_to_the_system_once_the_window_rests() {
        let own = || {
            let all = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
            let of = all.lines().filter_map(|it| it.strip_prefix("Private_Dirty:")).next().unwrap();
            of.trim().trim_end_matches(" kB").parse::<usize>().unwrap() / 1000
        };
        let mut s = Screen::new();
        s.run(1000.0);
        // Small pieces, and the last one stays: all below it goes to the system only when somebody says so.
        let mut all: Vec<_> = (0..400_000).map(|n| vec![n as u8; 200]).collect();
        let last = all.pop();
        drop(all);
        let before = own();
        s.run(5_000.0);
        assert!(own() + 20 > before, "not while somebody works: {before} MB, then {}", own());
        s.run(30_000.0);
        s.until("it goes", |_| own() + 60 < before);
        drop(last);
    }

    /// On Windows more than half of a day's growth lay beside the heap, and the count did not even say that it was there.
    #[cfg(windows)]
    #[test]
    fn what_lies_beside_the_heap_is_counted() {
        use windows::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        let of = |what: &str| super::beside().iter().find(|it| it.what == what).map_or(0, |it| it.bytes);
        let before = of("memory that is in no heap");
        assert!(of("room for work done side by side") > 0, "this one has its own");
        // SAFETY: a new piece, that nobody else knows.
        let new = unsafe { VirtualAlloc(None, 40_000_000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        assert!(!new.is_null());
        let after = of("memory that is in no heap");
        assert!(after > before + 30_000_000, "{before}, then {after}");
    }

    /// Somebody whose Nova takes a lot finds this, and sends the file that opens.
    #[test]
    fn what_takes_the_memory_is_in_a_file_that_opens_and_names_nobody() {
        let mut s = Screen::new();
        s.say(&format!(
            "called The secret payments\nran npm test => {}\nsay The till is broken.",
            "Kim paid 14. ".repeat(40)
        ));
        s.until("an answer", |s| s.says(".answer").contains("till") && s.window.nova.desk.running().is_empty());
        s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
        s.types("what takes memory");
        s.until("it is found", |s| s.says(".hit.on .name") == "What Nova keeps in memory");
        s.key(Key::Enter, Modifiers::default());
        let file = s.folder().join("memory.txt");
        s.until("its tab", |s| {
            let View::Thing(id) = s.window.nova.desk.front() else { return false };
            let it = s.window.nova.desk.thing(id).map(|it| &it.kind);
            matches!(it, Some(Kind::Page { url, .. }) if url.ends_with("memory.txt"))
        });
        let said = std::fs::read_to_string(file).unwrap();
        println!("{said}");
        assert!(said.contains("MB  steps in talks (1)") && said.contains("pieces of the window ("), "{said}");
        for word in ["secret", "Kim", "broken", "npm", s.folder().to_str().unwrap()] {
            assert!(!said.contains(word), "{word} is in {said}");
        }
        s.shots("weighs", &[(1440.0, 900.0), (480.0, 800.0)], 300.0);
    }
}
