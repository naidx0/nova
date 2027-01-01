use crate::json;
use nova_model::ItemId;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

/// The file is made small again when it got bigger than this.
const BIG: u64 = 1 << 20;

/// More words for an item, and how many bytes it had before them.
pub(crate) type Piece = (ItemId, u64, String);

#[cfg(test)]
thread_local! {
    /// How often a place in the file was looked for.
    pub static WENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The words that stream, piece by piece, in a small file beside the big one: whoever sees them can be sure that they are
/// there after a kill. As a write of its own in the big file each few letters would cost a page of 4 KB or more. It
/// holds a second of them, then the big file has them.
pub(crate) struct Pieces {
    file: File,
    end: u64,
    /// The file stands at `end`: what was written last went there whole.
    there: bool,
}

impl Pieces {
    /// Also what is still in it. A last piece that was cut off is not one.
    pub fn open(path: &Path) -> io::Result<(Self, Vec<Piece>)> {
        let mut file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut all = vec![];
        file.read_to_end(&mut all)?;
        let lines = all.split_inclusive(|b| *b == b'\n').filter(|line| line.ends_with(b"\n"));
        let pieces = lines.map_while(|line| serde_json::from_slice(line).ok()).collect();
        Ok((Self { file, end: all.len() as u64, there: false }, pieces))
    }

    pub fn add(&mut self, item: ItemId, at: u64, more: &str) -> io::Result<()> {
        let line = json(&(item, at, more)) + "\n";
        if !std::mem::take(&mut self.there) {
            self.goes(self.end)?;
        }
        if let Err(e) = self.file.write_all(line.as_bytes()) {
            // Half a piece would hide those that come after it.
            let _ = self.file.set_len(self.end);
            return Err(e);
        }
        self.end += line.len() as u64;
        self.there = true;
        Ok(())
    }

    fn goes(&mut self, to: u64) -> io::Result<()> {
        #[cfg(test)]
        WENT.set(WENT.get() + 1);
        self.file.seek(SeekFrom::Start(to)).map(drop)
    }

    /// Overwritten, not only given free: it may be from a thread that was deleted.
    pub fn wipe(&mut self) -> io::Result<()> {
        if self.end == 0 {
            return Ok(());
        }
        self.there = false;
        self.goes(0)?;
        io::copy(&mut io::repeat(0).take(self.end), &mut self.file)?;
        if self.end > BIG {
            self.file.set_len(BIG)?;
        }
        self.end = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Each few letters of thirty agents are a write of their own, and each looked for its place first.
    #[test]
    fn a_piece_goes_where_the_last_one_ended_without_a_look() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("words");
        let (mut pieces, item) = (Pieces::open(&path).unwrap().0, ItemId::new());
        let says = |it: &mut Pieces, from: u64, to: u64| (from..to).for_each(|at| it.add(item, at, "more ").unwrap());
        let there = || Pieces::open(&path).unwrap().1.iter().map(|it| it.1).collect::<Vec<_>>();
        says(&mut pieces, 0, 100);
        assert_eq!((WENT.take(), there()), (1, (0..100).collect()));
        // The big file has them, and it begins anew.
        pieces.wipe().unwrap();
        says(&mut pieces, 100, 150);
        assert_eq!((WENT.take(), there()), (2, (100..150).collect()));
        // After one that failed nobody knows where it stands.
        pieces.file = File::open(&path).unwrap();
        assert!(pieces.add(item, 150, "lost").is_err());
        pieces.file = File::options().read(true).write(true).open(&path).unwrap();
        says(&mut pieces, 150, 160);
        assert_eq!(there(), (100..160).collect::<Vec<_>>());
    }
}
