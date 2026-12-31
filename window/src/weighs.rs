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
