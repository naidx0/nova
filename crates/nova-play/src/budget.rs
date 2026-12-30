//! Measure retained Rust allocations across independent runtimes, and files in the
//! engines' own folders during two quiet minutes. Packet buffers can fluctuate.
use crate::{
    Result, clock, company, issue, setup,
    world::{Paired, World},
};
use peak_alloc::PeakAlloc;
use std::{fs, path::Path};

#[global_allocator]
static HEAP: PeakAlloc = PeakAlloc;
const KEPT: usize = 2 << 20; // Same allowance as road's score between plays.

fn files(folder: &Path) -> Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(folder).map_err(setup)? {
        let entry = entry.map_err(setup)?;
        let kind = entry.file_type().map_err(setup)?;
        if kind.is_dir() {
            bytes += files(&entry.path())?;
        }
        if kind.is_file() {
            bytes += entry.metadata().map_err(setup)?.len();
        }
    }
    Ok(bytes)
}

pub fn space(world: &World) -> Result<u64> {
    world.hosts.iter().try_fold(0, |size, h| Ok(size + files(h.dir.path())?))
}

pub fn heap() -> usize {
    HEAP.current_usage()
}

/// What is still there of a day. A shell of Windows takes a moment to end, seen up to 100 ms, and the memory of its
/// terminal goes with it. What stays longer than half a second is kept.
pub fn after(base: usize) -> usize {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    while cfg!(windows) && heap().saturating_sub(base) > KEPT && start.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(5));
    }
    heap().saturating_sub(base)
}

pub fn retained(base: usize) -> Result<usize> {
    at_close(base, heap().saturating_sub(base))
}

pub fn at_close(base: usize, bytes: usize) -> Result<usize> {
    if bytes <= KEPT {
        return Ok(bytes);
    }
    // Tasks outside the runtime may still be quitting. Keep the first verdict
    // even if the allocation goes away before the next sample.
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut samples = [(0, 0); 5];
    for (sample, ms) in samples.iter_mut().zip([1, 5, 25, 100, 2_100]) {
        std::thread::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed()));
        *sample = (start.elapsed().as_micros(), heap().saturating_sub(base));
    }
    eprint!("heap at_close={bytes}");
    for (us, kept) in samples {
        eprint!(" {us}us={kept}");
    }
    eprintln!();
    Err(issue("heap", format!("{bytes} extra bytes survived the world")))
}

async fn idle(world: &mut World, plant: bool) -> Result<[u64; 3]> {
    company::room(world, "clean").await?;
    world.pass(30_000).await?;
    let mut size = [space(world)?, 0, 0];
    for after in &mut size[1..] {
        world.pass(60_000).await?;
        if plant {
            use std::io::Write;
            let mut extra = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(world.hosts[0].dir.path().join("extra"))
                .map_err(setup)?;
            extra.write_all(&[0u8; 8192]).map_err(setup)?;
        }
        *after = space(world)?;
    }
    if size[2] > size[1] && size[1] > size[0] {
        return Err(issue("file", format!("two idle minutes of growth: {size:?}")));
    }
    Ok(size)
}

pub fn check(seeds: [u64; 3]) -> Result<()> {
    let paired = clock(Paired::new(true))?;
    let day = |seed, plant| {
        clock(async {
            let mut world = World::new(&paired, seed).await?;
            let out = idle(&mut world, plant).await;
            world.close().await;
            out
        })
    };
    let base = heap();
    for seed in seeds {
        let sizes = day(seed, false)?;
        println!("seed={seed} files={sizes:?} heap_extra={} peak={}", retained(base)?, HEAP.peak_usage());
    }
    let leak = vec![0u8; KEPT * 2];
    if !retained(base).is_err_and(|why| why.kind == "heap") {
        return Err(issue("control", "missed retained memory"));
    }
    std::hint::black_box(&leak);
    let before_drop = heap().saturating_sub(base);
    drop(leak);
    retained(base)?;
    println!("caught heap");
    if !at_close(base, before_drop).is_err_and(|why| why.kind == "heap") {
        return Err(issue("control", "a later release erased the first measurement"));
    }
    println!("caught late release");
    match day(seeds[0], true) {
        Err(why) if why.kind == "file" => println!("caught file {}", why.detail),
        Err(why) => return Err(why),
        Ok(_) => return Err(issue("control", "missed growing file")),
    }
    println!("3 idle days passed");
    Ok(())
}
