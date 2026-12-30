use crate::Id;
pub use nova_first::{patient, whole};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::{Arc, mpsc},
    thread,
};

/// So much of a program is read at once, and so many of these may wait to be written.
const PIECE: usize = 4 << 20;
const AHEAD: usize = 4;

/// The one small text. A line that is not understood is passed over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// The version that counts.
    pub now: Option<Id>,
    /// A newer one that was fetched and waits for its moment.
    pub ready: Option<Id>,
    /// The one before `now`, which ran well.
    pub before: Option<Id>,
    /// How often `now` was started and has not shown a window yet. Nothing once it has.
    pub tried: Option<u32>,
    /// What the door is a copy of. Nothing while that is not sure.
    pub door: Option<Id>,
    /// The version that everything outside the folder (shortcut, entry) was made for.
    pub placed: Option<Id>,
    /// One that showed no window, so that it is not fetched again.
    pub bad: Option<Id>,
}

impl Now {
    /// Nothing in it when there is no such file. One that cannot be read right now is an error: it may say anything.
    pub fn read(file: &Path) -> io::Result<Self> {
        let mut it = Self::default();
        let text = match patient(|| fs::read(file)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
            text => text?,
        };
        for line in String::from_utf8_lossy(&text).lines() {
            let Some((name, value)) = line.split_once(' ') else { continue };
            let id = value.parse().ok();
            match name {
                "now" => it.now = id,
                "ready" => it.ready = id,
                "before" => it.before = id,
                "tried" => it.tried = value.parse().ok(),
                "door" => it.door = id,
                "placed" => it.placed = id,
                "bad" => it.bad = id,
                _ => {}
            }
        }
        Ok(it)
    }

    pub fn write(&self, file: &Path) -> io::Result<()> {
        let ids = [
            ("now", self.now),
            ("ready", self.ready),
            ("before", self.before),
            ("door", self.door),
            ("placed", self.placed),
            ("bad", self.bad),
        ];
        let mut text: String = ids.iter().filter_map(|(name, id)| id.map(|id| format!("{name} {id}\n"))).collect();
        if let Some(tried) = self.tried {
            text += &format!("tried {tried}\n");
        }
        whole(file, text.as_bytes())
    }
}

/// The sum of a file, read in small pieces: all of a program at once was held in memory while the person worked.
pub fn summed(file: &Path) -> io::Result<[u8; 32]> {
    let (mut from, mut sum, mut some) = (File::open(file)?, Sha256::new(), vec![0; 64 << 10]);
    loop {
        match from.read(&mut some)? {
            0 => return Ok(sum.finalize().into()),
            n => sum.update(&some[..n]),
        }
    }
}

/// Copies a program, whole or not at all, and says its sum. It is written and counted while the rest is read: one after the
/// other took twice as long.
pub fn taken(mut from: impl Read, to: &Path) -> io::Result<[u8; 32]> {
    let mut new = File::create(to)?;
    let done = thread::scope(|scope| {
        let (writes, written) = mpsc::sync_channel::<Arc<Vec<u8>>>(AHEAD);
        let (counts, counted) = mpsc::sync_channel::<Arc<Vec<u8>>>(AHEAD);
        let sum = scope.spawn(move || counted.iter().fold(Sha256::new(), |s, p| s.chain_update(&*p)).finalize());
        let whole = scope.spawn(move || {
            written.iter().try_for_each(|piece| new.write_all(&piece))?;
            new.sync_all()
        });
        let read = loop {
            let mut piece = Vec::with_capacity(PIECE);
            match from.by_ref().take(PIECE as u64).read_to_end(&mut piece) {
                Ok(1..) => {}
                end => break end,
            }
            let piece = Arc::new(piece);
            // One that is gone could not write, and says why.
            if writes.send(piece.clone()).is_err() || counts.send(piece).is_err() {
                break Ok(0);
            }
        };
        drop((writes, counts));
        whole.join().map_err(|_| io::Error::other("it could not be written"))??;
        read?;
        sum.join().map_err(|_| io::Error::other("it could not be counted"))
    });
    if done.is_err() {
        // Half of it would take the last room there is.
        let _ = fs::remove_file(to);
    }
    done.map(Into::into)
}

#[test]
fn what_is_written_is_read_and_nonsense_is_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("now");
    assert_eq!(Now::read(&file).unwrap(), Now::default());
    let id = |text: &str| text.parse().ok();
    let it = Now { now: id("0.2.0-00000002"), before: id("0.1.0-00000001"), tried: Some(1), ..Now::default() };
    it.write(&file).unwrap();
    assert_eq!(Now::read(&file).unwrap(), it);
    fs::write(&file, "now 0.2\nlater something\n\0\0\0").unwrap();
    assert_eq!(Now::read(&file).unwrap(), Now::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    /// Gives its last piece only when the first one lies on the disk.
    struct Waits<'a> {
        gives: usize,
        at: &'a Path,
        seen: bool,
    }

    impl Read for Waits<'_> {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let until = Instant::now() + Duration::from_secs(20);
            while self.gives <= PIECE && !self.seen {
                self.seen = fs::metadata(self.at).is_ok_and(|it| it.len() >= PIECE as u64);
                if !self.seen && Instant::now() > until {
                    return Err(io::Error::other("nothing is written before all is read"));
                }
                sleep(Duration::from_millis(1));
            }
            let long = to.len().min(self.gives);
            to[..long].fill(7);
            self.gives -= long;
            Ok(long)
        }
    }

    #[test]
    fn a_program_is_written_while_it_is_read_and_nobody_waits_for_both() {
        let folder = tempfile::tempdir().unwrap();
        let at = &folder.path().join("comes");
        let long = 2 * PIECE + 5;
        let sum = taken(Waits { gives: long, at, seen: false }, at).unwrap();
        assert!(fs::read(at).unwrap() == vec![7; long]);
        assert_eq!(sum, <[u8; 32]>::from(Sha256::digest(vec![7; long])));
    }

    #[test]
    fn one_that_cannot_be_read_to_its_end_leaves_nothing() {
        struct Breaks;
        impl Read for Breaks {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("the stick is out"))
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path().join("comes");
        let why = taken((&[1; PIECE + 1][..]).chain(Breaks), &at).unwrap_err();
        assert_eq!(why.to_string(), "the stick is out");
        assert!(!at.exists());
    }
}
