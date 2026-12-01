//! A log with huge lines is read in bounded memory, and the events are the same as before.
use seq_usage::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = LIVE.fetch_add(l.size(), Ordering::Relaxed) + l.size();
        PEAK.fetch_max(now, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n > l.size() {
            let now = LIVE.fetch_add(n - l.size(), Ordering::Relaxed) + n - l.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        } else {
            LIVE.fetch_sub(l.size() - n, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

fn line(i: usize) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:00Z","requestId":"r{i}","message":{{"id":"m{i}","model":"claude-sonnet-4-5","usage":{{"input_tokens":100,"output_tokens":0}}}}}}"#
    ) + "\n"
}

#[test]
fn a_log_with_huge_lines_is_read_in_bounded_memory() {
    let root = std::env::temp_dir().join(format!("sequ-mem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("s.jsonl");
    let mut text = line(0);
    let filler = format!(
        r#"{{"type":"user","text":"{}"}}"#,
        "x".repeat(4 * 1024 * 1024)
    ) + "\n";
    for _ in 0..10 {
        text.push_str(&filler);
    }
    text.push_str(&line(1));
    std::fs::write(&f, &text).unwrap();
    let len = text.len() as u64;
    drop(text);
    let u = Usage::memory(jiff::tz::TimeZone::UTC).unwrap();
    let r = LogRoot::claude("a", &root);
    let base = LIVE.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    assert_eq!(u.scan(&r).unwrap(), 2);
    let peak = PEAK.load(Ordering::Relaxed) - base;
    assert!(peak < 16 * 1024 * 1024, "peak {peak} bytes");
    assert_eq!(u.cursor(&f).unwrap(), Some(len));
}
