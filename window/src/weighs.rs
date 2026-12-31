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

/// The heap keeps the pages of what was given back, for the next that asks. After a day that is a third of it, and once nobody
/// does anything the system can have them. It takes some milliseconds in which nobody else gets a new piece, so it is done
/// beside the window, and never while somebody is at work or words come: see `pace::Rate::set`.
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
        #[cfg(windows)]
        {
            use windows::Win32::System::Memory::{
                GetProcessHeap, HEAP_FLAGS, HeapCompact, HeapOptimizeResources, HeapSetInformation,
            };
            // `HEAP_OPTIMIZE_RESOURCES_INFORMATION`: its version, and nothing else asked.
            let how = [1_u32, 0];
            // SAFETY: no heap means all of them, and what is handed over is as large as it says. The heap of this program lives
            // as long as it does.
            unsafe {
                // An older Windows does not know the first, and then only the second does something.
                _ = HeapSetInformation(None, HeapOptimizeResources, Some((&raw const how).cast()), size_of_val(&how));
                if let Ok(heap) = GetProcessHeap() {
                    HeapCompact(heap, HEAP_FLAGS(0));
                }
            }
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
        changes::weighs(nova),
    ]);
    all.retain(|it| it.many > 0);
    all.sort_by_key(|it| std::cmp::Reverse(it.bytes));
    all
}

/// A line for each, and what none of them names.
fn says(all: &[Weight], heap: Option<Heap>) -> String {
    let mut to = String::new();
    let mut line = |bytes: usize, what: &str| _ = writeln!(to, "{:9.2} MB  {what}", bytes as f64 / MB);
    if let Some(it) = heap {
        line(it.used, "in use, of that:");
    }
    let known: usize = all.iter().map(|it| it.bytes).sum();
    all.iter().for_each(|it| line(it.bytes, &format!("{} ({})", it.what, it.many)));
    if let Some(it) = heap {
        line(it.used.saturating_sub(known), "what is not named here");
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
        let wrote = std::fs::write(&to, head + &says(&owners(doc, nova), heap()));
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
        assert!(of("what threads work on") > 0, "this one has its own");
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
