//! How often memory is asked for when something changes. This file has the program to itself, so it can count that.
#![allow(clippy::unwrap_used)]

use nova_model::Thing;
use nova_store::{Keep, Store};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Counts;
static ASKED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is done by the one of the system.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED.fetch_add(1, Relaxed);
        // SAFETY: as it was asked for.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as it was asked for.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTS: Counts = Counts;

/// Each step of an agent changes the row of its session a few times.
#[test]
fn a_session_that_changes_is_read_as_what_it_is() {
    let (id, space) = ("01a2d0ac-1404-7392-a827-ddada170b338", "01a2d110-ba37-7248-ae72-e6474215c7d2");
    let pick = json!({"agent": "claude", "model": "big", "effort": "high"});
    let host = json!({"id": space, "name": "Desk", "system": "linux", "laptop": false, "version": "0.0.13"});
    let thing: Thing = serde_json::from_value(json!({
        "id": id, "rev": 1, "workspace": space, "kind": {"thread": {"pick": pick}}, "name": "The till rounds", "line": "Reads the till",
        "mark": "seen", "task": 7, "settled": false, "made": 1, "touched": 1, "from": null,
        "times": {"last": [{"from": 1, "until": 2}], "hours": [[1, 24]], "heard": 0},
        "fill": {"used": 42_000, "all": 200_000, "shortens_at": 170_000}, "answers": pick, "branch": "main",
        "ran": [{"at": 1, "host": host, "pick": pick, "model": "big", "folder": "/work/shop", "lies": "project", "rights": "auto"}],
    }))
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let id = thing.id;
    store.write(Keep::Soon, |w| w.put_thing(thing)).unwrap();
    let mut changes = |line: &str| {
        let before = ASKED.load(Relaxed);
        store.write(Keep::Soon, |w| w.change_thing(id, |it| it.line = line.into())).unwrap();
        ASKED.load(Relaxed) - before
    };
    // What is made once is there by then.
    for n in 0..9 {
        changes(&format!("Step {n}"));
    }
    let asked = changes("Step 9");
    assert!(asked < 65, "memory was asked for {asked} times");
}
