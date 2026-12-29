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

/// The words that stream, piece by piece, in a small file beside the big one: whoever sees them can be sure that they are
/// there after a kill. As a write of its own in the big file each few letters would cost a page of 4 KB or more. It
/// holds a second of them, then the big file has them.
pub(crate) struct Pieces {
    file: File,
    end: u64,
}

impl Pieces {
    /// Also what is still in it. A last piece that was cut off is not one.
    pub fn open(path: &Path) -> io::Result<(Self, Vec<Piece>)> {
        let mut file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut all = vec![];
        file.read_to_end(&mut all)?;
        let lines = all.split_inclusive(|b| *b == b'\n').filter(|line| line.ends_with(b"\n"));
        let pieces = lines.map_while(|line| serde_json::from_slice(line).ok()).collect();
        Ok((Self { file, end: all.len() as u64 }, pieces))
    }

    pub fn add(&mut self, item: ItemId, at: u64, more: &str) -> io::Result<()> {
        let line = json(&(item, at, more)) + "\n";
        self.file.seek(SeekFrom::Start(self.end))?;
        if let Err(e) = self.file.write_all(line.as_bytes()) {
            // Half a piece would hide those that come after it.
            let _ = self.file.set_len(self.end);
            return Err(e);
        }
        self.end += line.len() as u64;
        Ok(())
    }

    /// Overwritten, not only given free: it may be from a thread that was deleted.
    pub fn wipe(&mut self) -> io::Result<()> {
        if self.end == 0 {
            return Ok(());
        }
        self.file.seek(SeekFrom::Start(0))?;
        io::copy(&mut io::repeat(0).take(self.end), &mut self.file)?;
        if self.end > BIG {
            self.file.set_len(BIG)?;
        }
        self.end = 0;
        Ok(())
    }
}
