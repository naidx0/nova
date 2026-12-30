//! What an update costs the computer while somebody works on it: bytes held and bytes written, counted and not timed.

#![allow(clippy::unwrap_used)]

mod made;

use made::{hex, inside};
use nova_setup::{Home, PROGRAM, Places, Reply, SYSTEM, Source, Trial, Version, public, signed};
use sha2::{Digest, Sha256};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, SystemTime},
};

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

struct Counts;

fn more(size: usize) {
    MOST.fetch_max(HELD.fetch_add(size, Relaxed) + size, Relaxed);
}

// SAFETY: the system does it all, and beside it is only counted.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, it: Layout) -> *mut u8 {
        more(it.size());
        // SAFETY: as it came.
        unsafe { System.alloc(it) }
    }
    unsafe fn dealloc(&self, at: *mut u8, it: Layout) {
        HELD.fetch_sub(it.size(), Relaxed);
        // SAFETY: as it came.
        unsafe { System.dealloc(at, it) }
    }
}

#[global_allocator]
static COUNTS: Counts = Counts;

/// Twenty megabytes, of which most cannot be packed.
fn program(version: &str) -> Vec<u8> {
    let mut it = [made::noise(15_000_000, 1), vec![7; 5_000_000]].concat();
    it[5_000_000..5_001_000]
        .copy_from_slice(&made::noise(1000, version.len() as u64 + u64::from(version.as_bytes()[2])));
    it.extend(Trial::note(version));
    it
}

/// How many bytes this program gave to files. Only Linux says it.
fn written() -> Option<u64> {
    let all = fs::read_to_string("/proc/self/io").ok()?;
    all.lines().find_map(|it| it.strip_prefix("wchar: ")?.parse().ok())
}

/// The small files of 0.3 that are offered beside the raw one. `held` and `writes`: at most so many bytes.
fn costs(changed: bool, packed: bool, held: usize, writes: u64) {
    // SAFETY: each of these tests is a program of its own.
    unsafe { std::env::set_var("NOVA_SETUP_TRY", std::env::temp_dir()) };
    let temp = tempfile::tempdir().unwrap();
    let at = |name: &str| temp.path().join(name);
    let home = Home::new(Places::in_folder(at("it")));
    home.bring(&made::program(temp.path(), "first", &program("0.2.0")), Version(0, 2, 0)).unwrap();
    let key = [7; 32];
    fs::create_dir(at("served")).unwrap();
    let raw = made::served(temp.path(), &program("0.3.0"));
    let (new, none) = (made::folder(&at("new"), &program("0.3.0")), at("none"));
    fs::create_dir(&none).unwrap();
    let mut small = vec![];
    let mut offers = |name: &str, from: Option<serde_json::Value>, bytes: Vec<u8>| {
        small.push(serde_json::json!({"system": SYSTEM, "name": name, "size": bytes.len(), "from": from,
            "sha256": hex(&Sha256::digest(&bytes)), "whole": made::whole(&new.join(PROGRAM))}));
        fs::write(at("served").join(name), bytes).unwrap();
    };
    let id = home.now().unwrap().now.unwrap();
    if changed {
        let old = made::folder(&at("old"), &program("0.2.0"));
        let from = serde_json::json!({"version": id.to_string(), "whole": made::whole(&old.join(PROGRAM))});
        offers("changed", Some(from), made::small(&old, &new, &at("patch")));
    }
    if packed {
        offers("packed", None, made::small(&none, &new, &at("patch")));
    }
    let made = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let list = serde_json::json!({"version": "0.3.0", "made": made, "small": small, "files": [
        {"system": SYSTEM, "name": "raw", "size": raw.len(), "sha256": hex(&Sha256::digest(&raw))}]});
    fs::write(at("served").join("latest.txt"), signed(list.to_string().as_bytes(), &key)).unwrap();
    fs::write(at("served").join("raw"), raw).unwrap();
    let get = |url: &str, part: Option<(u64, u64)>| {
        let mut file = File::open(at("served").join(url)).map_err(|e| e.to_string())?;
        let (first, last) = part.unwrap_or((0, u64::MAX - 1));
        file.seek(SeekFrom::Start(first)).unwrap();
        Ok(Reply { part: part.is_some(), body: Box::new(file.take(last + 1 - first)) })
    };
    let source = Source { from: String::new(), key: public(&key) };
    let (before, wrote) = (HELD.load(Relaxed), written());
    MOST.store(before, Relaxed);
    assert_eq!(source.look(&home, &get, &|_: Duration| ()), Ok(Some(Version(0, 3, 0))));
    let most = MOST.load(Relaxed) - before;
    assert!(most < held, "{most} bytes were held for a program of twenty million");
    if let Some(wrote) = wrote {
        let wrote = written().unwrap() - wrote;
        assert!(wrote < writes, "{wrote} bytes were written");
    }
    assert!(fs::read(inside(&home.program(home.now().unwrap().ready.unwrap()))).unwrap() == program("0.3.0"));
}

/// All of a program was in memory while its file was put in its place, and all of it was written twice.
#[test]
fn a_program_that_came_is_not_held_in_memory_and_written_once() {
    costs(false, false, 2_000_000, 21_000_000);
}

#[test]
fn a_packed_one_is_opened_piece_by_piece() {
    costs(false, true, 10_000_000, 21_000_000 + 16_000_000);
}

#[test]
fn so_is_one_that_is_made_of_what_changed() {
    costs(true, true, 10_000_000, 21_000_000);
}
