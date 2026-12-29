//! What Nova keeps that nobody needs. Each test is a program of its own, so it counts all that is alive in it.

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
