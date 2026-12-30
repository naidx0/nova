//! The small pictures on the disk. One that took a page, a model or a whole photo to make is made once, and the next window
//! has it at once.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use stencil_image::Limits;
use stencil_ui::color::Rgba8;
use stencil_ui::gfx::{ImageData, Size};

use super::read::{Drawn, Got, Seen};

/// More than so many are not kept: 30 MB at the most.
const MOST: usize = 200;

/// Where the one of this file lies, as the file is now: written again it has another. `room` is what it is made for.
pub fn of_file(path: &Path, room: [f32; 2], data: &Path) -> Option<PathBuf> {
    let about = path.metadata().ok()?;
    let when = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(named(&(path, when, about.len(), room[0] as u32), data))
}

/// Where that of a site lies: how it looked when this turn ended.
pub fn of_page(id: &str, data: &Path) -> PathBuf {
    named(&id, data)
}

/// Where the last one lies that was made of this page, whatever became of it since.
pub fn last_of(url: &str, data: &Path) -> PathBuf {
    named(&("last", url), data)
}

fn named(what: &impl Hash, data: &Path) -> PathBuf {
    let mut hash = DefaultHasher::new();
    what.hash(&mut hash);
    data.join("small").join(format!("{:016x}", hash.finish()))
}

/// First how large it is as a file, then its dots.
pub fn read(at: &Path) -> Option<Got> {
    let bytes = std::fs::read(at).ok()?;
    let (size, dots) = bytes.split_first_chunk::<8>()?;
    let [w, h] = [0, 4].map(|i| u32::from_le_bytes([size[i], size[i + 1], size[i + 2], size[i + 3]]) as f32);
    let seen = Seen::dots(Limits::EMBEDDED.decode_premul(dots)?);
    // On the ground that it had when it was made.
    Some(Got::Picture(Seen { size: Size::new(w, h), ..seen }))
}

/// As if this page was seen once, 640 by 480.
#[cfg(test)]
pub fn saw(url: &str, data: &Path, pixels: Vec<stencil_ui::color::PremulRgba8>) {
    let dots = stencil_image::PremulBitmap { width: 640, height: 480, pixels };
    write(&last_of(url, data), &Got::Picture(Seen::dots(dots)));
}

/// Its dots as others take them: with their whole colour where the ground comes through.
pub fn full(it: &ImageData) -> Vec<Rgba8> {
    let whole = |dot: &[u8; 4]| {
        let full = |part: u8| (u32::from(part) * 255 / u32::from(dot[3].max(1))).min(255) as u8;
        Rgba8([full(dot[0]), full(dot[1]), full(dot[2]), dot[3]])
    };
    it.bytes.as_chunks().0.iter().map(whole).collect()
}

/// Only of dots. A drawing, words and rows are made faster than read.
pub fn write(at: &Path, got: &Got) {
    let Got::Picture(Seen { is: Drawn::Dots(it), size, .. }) = got else { return };
    let dots = full(it);
    let mut bytes = [size.w as u32, size.h as u32].map(u32::to_le_bytes).concat();
    let Some(folder) = at.parent() else { return };
    // It is only a copy: where it cannot be kept it is made again.
    if stencil_image::encode_png(it.width, it.height, &dots, &mut bytes).is_ok()
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = std::fs::write(at, bytes);
        clears(folder);
    }
}

fn clears(folder: &Path) {
    let mut all: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|it| Some((it.metadata().ok()?.modified().ok()?, it.path())))
        .collect();
    if all.len() > MOST {
        all.sort();
        all[..all.len() - MOST / 2].iter().for_each(|it| _ = std::fs::remove_file(&it.1));
    }
}
