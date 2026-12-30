//! Makes the small files that `src/small.rs` opens.

use rune_update::delta::{DiffOptions, create_patch};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};
use zstd::{Decoder, Encoder, zstd_safe::CParameter::JobSize};

/// So far back a packed file may point, as a power of two: two megabytes. Whoever opens it holds that much. With four times as
/// much the files are 1 to 3 percent smaller.
const BACK: u32 = 21;
/// As far as it gets smaller without taking minutes more.
const LEVEL: i32 = 19;
/// So much is packed at once by each processor.
const JOB: u32 = 16 << 20;

/// What makes `to` out of `from`, two folders with a program in each. From an empty one it is all of `to`, packed.
pub fn makes(from: &Path, to: &Path, file: &Path) -> io::Result<()> {
    let first = file.with_extension("first");
    // It packs what it finds with four times the reach, so that is done quickly and once more below.
    let quick = DiffOptions { zstd_level: 1, ..DiffOptions::default() };
    create_patch(from, to, &first, &quick).map_err(io::Error::other)?;
    let packed = packs(File::open(&first)?, File::create(file)?);
    fs::remove_file(first)?;
    packed
}

/// The same with another reach: eight bytes for the format, four with the length of a list, that list, and then what is packed.
fn packs(mut from: File, mut to: File) -> io::Result<()> {
    let mut head = [0; 12];
    from.read_exact(&mut head)?;
    let long = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    to.write_all(&head)?;
    io::copy(&mut (&from).take(long.into()), &mut to)?;
    let mut to = Encoder::new(to, LEVEL)?;
    to.window_log(BACK)?;
    to.multithread(std::thread::available_parallelism().map_or(1, |it| u32::try_from(it.get()).unwrap_or(1).min(8)))?;
    to.set_parameter(JobSize(JOB))?;
    io::copy(&mut Decoder::new(from)?, &mut to)?;
    to.finish()?.sync_all()
}
