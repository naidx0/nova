//! What changed between two versions, with the patches that `rune-update` has already (its feature `delta`):
//!   hunt-delta make <old folder> <new folder> <patch>
//!   hunt-delta use <old folder> <patch> <to>
//!   hunt-delta blocks <old file> <new file>    what a client would fetch that asks only for the blocks it does not have
use rune_update::delta::{DiffOptions, apply_patch, create_patch};
use std::{collections::HashSet, fs, path::Path, time::Instant};

/// Blocks that end where the bytes say so, so that something put in moves nothing else.
fn blocks(bytes: &[u8], mask: u64) -> Vec<&[u8]> {
    let gear: Vec<u64> =
        (0..256u64).map(|i| (i + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23) ^ (i << 40)).collect();
    let (mut all, mut start, mut hash) = (vec![], 0, 0u64);
    for (at, b) in bytes.iter().enumerate() {
        hash = (hash << 1).wrapping_add(gear[*b as usize]);
        if (hash >> 40) & mask == 0 && at - start >= 256 {
            all.push(&bytes[start..=at]);
            (start, hash) = (at + 1, 0);
        }
    }
    all.push(&bytes[start..]);
    all
}

fn peak() -> f64 {
    let all = fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = all.lines().find_map(|l| l.strip_prefix("VmHWM:")?.split_whitespace().next()?.parse().ok()).unwrap();
    kb / 1024.
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let path = |i: usize| Path::new(&words[i]);
    let began = Instant::now();
    match &*words[0] {
        "make" => {
            create_patch(path(1), path(2), path(3), &DiffOptions::default()).unwrap();
            let size = fs::metadata(path(3)).unwrap().len();
            println!("patch of {:.2} MB, made in {:.0?}, peak {:.0} MB", size as f64 / 1e6, began.elapsed(), peak());
        }
        "use" => {
            apply_patch(path(1), path(2), path(3), None, None, None).unwrap();
            println!("used in {:.2?}, peak {:.1} MB", began.elapsed(), peak());
        }
        "blocks" => {
            let (old, new) = (fs::read(path(1)).unwrap(), fs::read(path(2)).unwrap());
            for mask in [0xFFF, 0x3FFF] {
                let have: HashSet<&[u8]> = blocks(&old, mask).into_iter().collect();
                let missing: usize = blocks(&new, mask).iter().filter(|it| !have.contains(*it)).map(|it| it.len()).sum();
                println!("blocks of about {} KB: {:.1} MB raw are new", (mask + 1) / 1024, missing as f64 / 1e6);
            }
        }
        _ => panic!("make, use or blocks"),
    }
}
