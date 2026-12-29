//! From window/: cargo run --offline --locked --release --example unpack
//! Measures only unpacking and dropping the embedded shaders, without a driver or a cache.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

#[path = "../src/brought.rs"]
#[allow(dead_code, reason = "only measuring the loader")]
mod brought;

#[global_allocator]
static ALLOCATOR: Counting = Counting;
static GROWTHS: AtomicUsize = AtomicUsize::new(0);
const MIB: usize = 1 << 20;

struct Counting;

// SAFETY: every request goes unchanged to System. Counting never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplied this layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: System supplied this allocation.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if size >= MIB && size > layout.size() {
            GROWTHS.fetch_add(1, Relaxed);
        }
        // SAFETY: System supplied this allocation and the caller supplied the new size.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

fn main() {
    // Exercise the counter in this process before trusting a zero.
    let mut probe = Vec::<u8>::with_capacity(MIB);
    GROWTHS.store(0, Relaxed);
    black_box(&mut probe).reserve_exact(2 * MIB);
    assert_eq!(GROWTHS.load(Relaxed), 1);
    drop(probe);

    let bytes = include_bytes!("../src/shaders.bin");
    let load = || brought::unpacked(black_box(bytes)).expect("embedded shaders");
    let count = load().len();
    assert!(count > 0);
    let mut times = [0; 51];
    GROWTHS.store(0, Relaxed);
    for time in &mut times {
        let start = Instant::now();
        let shaders = load();
        assert_eq!(shaders.len(), count);
        drop(black_box(shaders));
        *time = start.elapsed().as_micros();
    }
    let growths = GROWTHS.load(Relaxed);
    times.sort_unstable();
    println!("{count} shaders, median {} us, {growths} grows to >=1 MiB in {} loads", times[25], times.len());
    assert_eq!(growths, 0, "the embedded bundle should fit without growing the decode buffer");
}
