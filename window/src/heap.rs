//! What Nova keeps that nobody needs. Each test is a program of its own, so it counts all that is alive in it.

use std::cell::Cell;
use std::sync::Barrier;
use std::time::{Duration, Instant};

use stencil_highlight::{HighlightStream, Spans};
use stencil_ui::{Document, Tag};

/// What is alive in the heap, in bytes.
fn holds() -> usize {
    // SAFETY: it only counts.
    unsafe { libc::mstats() }.bytes_used
}

/// The kit keeps words that it has set in letters for the next time. A paragraph that comes in pieces is another text with
/// each of them, so up to 16 MB of words that were long gone stood there.
#[test]
fn words_that_are_gone_are_not_kept_by_the_megabyte() {
    let mut doc = Document::new();
    doc.set_viewport(800.0, 600.0, 2.0);
    let (body, node) = (doc.body(), doc.create(Tag::Div));
    doc.append(body, node);
    let mut says = |from: usize, to: usize| {
        for n in from..to {
            doc.set_text(node, &format!("{n}. {}", "The till was read once, and 20 of 24 were paid back. ".repeat(6)));
            doc.rect(node);
        }
        holds()
    };
    let before = says(0, 50);
    let more = says(50, 3_000).saturating_sub(before);
    assert!(more < 4_000_000, "{more} bytes of words that are gone");
}

/// Each process of Nova wrote 5 MB of addresses into itself when it started, also the small one beside each agent.
#[test]
fn the_system_puts_the_addresses_into_the_program_when_it_reads_them() {
    /// `LC_DYLD_CHAINED_FIXUPS`: how they lie there for that.
    const CHAINED: u32 = 0x8000_0034;
    // SAFETY: the first one is this program, and its head says how many commands follow, each with its length.
    let has = unsafe {
        let head = libc::_dyld_get_image_header(0).cast::<libc::mach_header_64>();
        let mut at = head.add(1).cast::<libc::load_command>();
        (0..(*head).ncmds).any(|_| {
            let it = at.read_unaligned();
            at = at.byte_add(it.cmdsize as usize);
            it.cmd == CHAINED
        })
    };
    assert!(has);
}

/// What only the first thread uses had 26 KB in each of the forty that a program of Nova has.
#[test]
fn a_thread_has_little_room_of_its_own() {
    const MANY: usize = 8;
    // The system makes the whole room as soon as a thread asks for anything in it.
    thread_local!(static ASKS: Cell<bool> = const { Cell::new(false) });
    let (stand, go) = (Barrier::new(MANY + 1), Barrier::new(MANY + 1));
    let before = holds();
    let each = std::thread::scope(|all| {
        for _ in 0..MANY {
            all.spawn(|| {
                ASKS.set(true);
                stand.wait();
                go.wait();
            });
        }
        stand.wait();
        let more = holds().saturating_sub(before);
        go.wait();
        more / MANY
    });
    assert!(each < 24_000, "{each} bytes");
}

/// The same without the large pieces that were let go of: a Mac keeps those for the next one who asks, and counts them as used.
fn holds_itself() -> usize {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: no zone means all of them, and no goal as much as there is.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    holds()
}

/// The kit writes down what each picture took. In a window that had drawn for ten minutes that was 7.5 MB.
#[test]
fn what_each_picture_took_is_not_kept() {
    let mut perf = stencil_window::perf::Perf::default();
    let before = holds_itself();
    for _ in 0..40_000 {
        perf.record(Default::default(), &[], Some(1.0), true);
        crate::start::forgets(&mut perf);
    }
    let (at_once, more) = (holds().saturating_sub(before), holds_itself().saturating_sub(before));
    println!("{at_once} bytes at once, and {more} without what was let go of");
    assert!(more < 300_000, "{more} bytes about pictures that nobody asks for, and {at_once} at once");
}

const CODE: &str = r"export default class Till<T extends Order> implements Shop {
    private paid = new Map<string, T>();
    async pays(order: T, { twice = false }: Way = {}): Promise<boolean> {
        const all = [...this.paid].filter(([id, it]) => id !== `${order.id}` && it.sum > 0x1f);
        return twice ? /a+/g.test('aa') : all.length === 0;
    }
}
";

/// What is alive after what all languages share has come, and the code in its colours.
fn coloured(code: &str) -> (usize, Vec<Spans>) {
    let of = |name: &str, code: &str| HighlightStream::new(stencil_highlight::lookup(name)).push(code);
    assert!(!of("json", "{}\n")[0].is_empty());
    (holds(), of("ts", code))
}

/// Of a language that code is written in the kit compiles hundreds of rules. For one block of TypeScript that was 8 MB, most of
/// it lists of the letters of all alphabets. A line without such letters has light rules now.
#[test]
fn the_rules_for_the_colours_of_code_are_light() {
    let (before, first) = coloured(CODE);
    let with = holds().saturating_sub(before);
    assert!(with < 5_000_000, "{with} bytes for one block of code");
    // A letter of another alphabet behind the code changes nothing before it.
    for (light, heavy) in first.iter().zip(coloured(&CODE.replace('\n', " // \u{f6}\n")).1) {
        assert_eq!(light[..], heavy[..light.len()]);
    }
}

/// They stayed until Nova was closed, 32 MB of them after a block in each of 22 languages. What no code needs goes.
#[test]
fn the_rules_for_the_colours_of_code_go_when_no_code_needs_them() {
    let (before, first) = coloured(CODE);
    let with = holds().saturating_sub(before);
    crate::start::rules_go(Duration::from_millis(50), || {});
    let end = Instant::now() + Duration::from_secs(10);
    let mut left = with;
    while left + 1_000_000 > with && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
        left = holds().saturating_sub(before);
    }
    assert!(left + 1_000_000 <= with, "{with} bytes with them, and {left} when they had to be gone");
    assert_eq!(coloured(CODE).1, first);
}

/// Dashes, arrows and emoji count as no letters of an alphabet, so a line with them has the light rules, too.
#[test]
fn light_rules_find_what_the_heavy_ones_find() {
    use syntect::parsing::{Regex, Region};
    let find = |regex: &Regex, text: &str, from: usize, to: usize| {
        let mut region = Region::new();
        regex.search(text, from, to, Some(&mut region)).then(|| region.pos(0))
    };
    let classes = [
        r"[\p{L}\p{N}]",
        r"\p{Ll}",
        r"[^\p{Lu}_$]",
        r"\p{Nd}+",
        r"[\w-]+",
        r"[^\w]",
        r"\s",
        r"[^\s]+",
        r"\d",
        r"\b.",
        r"\B.",
        r"[[:^ascii:]]",
        r"[[:xdigit:]]",
        r"(?i)[k-s]+",
        r"\p{Sm}",
        r"\p{M}",
        r"\\p{L}",
        r"[[:punct:]]+",
        r"\p{Print}",
    ];
    for class in classes {
        let regex = Regex::new(class.into());
        for c in (0..0x3000).chain(0x1f000..0x1fb00).filter_map(char::from_u32) {
            for text in [format!("{c}"), format!("a{c}1\\{c}p{{L}}")] {
                // With this letter in it a line has the heavy ones.
                let more = format!("{text} \u{f6}");
                for (from, _) in text.char_indices() {
                    let (light, heavy) = (find(&regex, &text, from, text.len()), find(&regex, &more, from, text.len()));
                    assert_eq!(light, heavy, "{class} in {text:?} from {from}");
                }
            }
        }
    }
}

/// For what the box offers it had each word of the last answers twice, and 56 bytes for where they stand: 1.3 MB in each talk.
#[test]
fn the_words_of_a_talk_are_kept_once() {
    let mut s = crate::shown::tests::answer(&"The till was read again, and all of it is right. ".repeat(1_300));
    s.run(100.0);
    let (desk, thing) = (&s.window.nova.desk, s.window.nova.here().unwrap());
    // The engine lives in this process too, and what it takes or gives back meanwhile is counted: the middle of nine.
    let mut all = [0; 9].map(|_| {
        let before = holds();
        let mut near = nova_desk::Near::default();
        near.read(desk, thing);
        let more = holds().saturating_sub(before);
        assert_eq!(near.hint("The till was read ag", 20).and_then(|it| it.rest).as_deref(), Some("ain"));
        more
    });
    all.sort_unstable();
    assert!(all[4] < 400_000, "{all:?} bytes for the words of one talk");
}

/// The list of words lies in the program. Nova keeps where each of them begins, and no copy.
#[test]
fn the_words_that_the_box_offers_are_read_where_they_lie() {
    let before = holds();
    let hint = nova_desk::Near::default().hint("thank you very mu", 17);
    assert_eq!(hint.map(|it| it.word).as_deref(), Some("much"));
    let more = holds().saturating_sub(before);
    assert!(more < 300_000, "{more} bytes of words");
}

/// Code that is being written is coloured anew with each word that comes. The kit wrote down each of these times and struck
/// out none: 784 bytes, up to thirty times a second, until Nova was closed.
#[test]
fn code_that_is_being_written_leaves_nothing_behind() {
    let mut s = crate::shown::tests::answer("Good");
    let row = s.one(".row-answer");
    // `waits`: the next word comes when this one has its colours. Else it comes before, and nobody wants those of this one.
    let mut writes = |times: usize, waits: bool| {
        let at = s.window.ui.create(Tag::Div);
        s.window.ui.append(row, at);
        for n in 0..times {
            // The same two each time, for what is set in letters is kept as well.
            let code = format!("```rust\n{} sum = total(&basket);\n", ["let", "pub"][n % 2]);
            crate::talk::rows::say(&mut s.window.ui, at, &code, Some(""));
            // It goes as far as the scene, for the kit lets go of nothing that it has yet to draw.
            s.frame();
            s.scene();
            if waits {
                s.until("it has its colours", |s| !s.all(".row-answer .tk-keyword").is_empty());
            }
        }
        s.window.ui.remove(at);
        s.run(300.0);
        s.scene();
        holds()
    };
    let before = writes(50, true);
    let left = writes(800, true).saturating_sub(before);
    assert!(left < 300_000, "{left} bytes of code that got its colours 800 times and is gone");
    writes(1_500, false);
    // Of those one can still be at work, and the window does not wait for it.
    std::thread::sleep(Duration::from_millis(2_100));
    let left = writes(2, true).saturating_sub(before);
    assert!(left < 300_000, "{left} bytes of code that 1,500 times got none and is gone");
}

/// The kit kept the last 32 that were drawn, also of talks that were closed long ago, until Nova was closed: 8 MB after a day.
#[test]
fn diagrams_that_nobody_sees_go() {
    let mut s = crate::shown::tests::answer("Good");
    let mut shows = |from: usize, to: usize| {
        let row = s.one(".row-answer");
        let at = s.window.ui.create(Tag::Div);
        s.window.ui.append(row, at);
        let steps = |n: usize| {
            (0..12).map(|i| format!("  A{i}[Order {n} step {i}] -->|then| A{}\n", i + 1)).collect::<String>()
        };
        let all: String = (from..to).map(|n| format!("```mermaid\nflowchart TD\n{}```\n\n", steps(n))).collect();
        crate::talk::rows::say(&mut s.window.ui, at, &all, None);
        s.until("all of them are drawn", |s| s.all(".row-answer .mfig-body > svg").len() == to - from);
        // A thread goes on with their letters after they stand there: 8 MB in half a second for 24. Here ten minutes go by at once,
        // and what it brought after them was kept as if it were new.
        let (end, mut was, mut same) = (Instant::now() + Duration::from_secs(20), holds(), 0);
        while same < 10 {
            assert!(Instant::now() < end, "they never were ready");
            std::thread::sleep(Duration::from_millis(50));
            s.run(16.0);
            let is = holds();
            (same, was) = (if is.abs_diff(was) < 50_000 { same + 1 } else { 0 }, is);
        }
        s.window.ui.remove(at);
        s.run(100.0);
        // They are looked through twice before they go. The words that were set for them go by a rule of their own, and sooner.
        (0..2).for_each(|_| s.jump(crate::shown::pictures::DRAWINGS.max(crate::lately::STAYS) + 1.0));
        holds()
    };
    // With the first one come the letters and the rules that all of them share.
    let before = shows(0, 2);
    let left = shows(2, 26).saturating_sub(before);
    assert!(left < 2_000_000, "{left} bytes of 24 drawings that nobody can see");
}
