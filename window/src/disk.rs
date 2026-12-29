//! The pieces the desk keeps, each a file of its own. One thread writes; a file is whole or it is the old one.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(1);
const PART: &str = "part";
/// So long a window that closes tries by itself before it says that something cannot be kept.
const HOLDS: Duration = Duration::from_secs(2);

/// Hears `false` each time it could not be written, and `true` when it is on the disk. It is dropped when nobody tries again.
type Told = Box<dyn Fn(bool) + Send>;

/// Where the pieces of a window lie. What it shares with the others lies with those of the first one.
#[derive(Clone)]
pub struct Lies {
    pub own: PathBuf,
    pub shared: PathBuf,
}

impl From<PathBuf> for Lies {
    fn from(own: PathBuf) -> Self {
        Self { shared: own.clone(), own }
    }
}

impl Lies {
    fn of(&self, name: &str) -> &Path {
        if nova_desk::SHARED.contains(&name) { &self.shared } else { &self.own }
    }

    /// Everything that was kept.
    pub fn read(&self) -> io::Result<Vec<(String, Vec<u8>)>> {
        let mut all = read(&self.own)?;
        if self.shared != self.own {
            let shared = |it: &(String, Vec<u8>)| nova_desk::SHARED.contains(&&*it.0);
            all.retain(|it| !shared(it));
            all.extend(read(&self.shared)?.into_iter().filter(shared));
        }
        Ok(all)
    }
}

/// Two windows do not write the same piece at once.
static SHARES: Mutex<()> = Mutex::new(());

/// What is not on the disk yet, by its name.
type Left = BTreeMap<String, Option<Vec<u8>>>;

struct Piece {
    name: String,
    /// None takes it away.
    bytes: Option<Vec<u8>>,
    /// Somebody waits for it.
    now: Option<Told>,
}

pub struct Disk {
    pieces: Sender<Piece>,
    writer: JoinHandle<Left>,
    lies: Lies,
    /// The window closes: nothing is tried for ever any more.
    leaves: Arc<AtomicBool>,
}

fn read(folder: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    fs::create_dir_all(folder)?;
    // Another window can take one away between the list and the look. Then the list was old. Windows denies a file that is
    // about to go.
    for _ in 0..100 {
        match look(folder) {
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => {
                std::thread::sleep(Duration::from_millis(2));
            }
            all => return all,
        }
    }
    look(folder)
}

fn look(folder: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut all = vec![];
    let mut pending = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && path.is_file()
        {
            if let Some(slip) = name.strip_suffix(".sending") {
                // A kill during sync_all can leave the complete send before the rename.
                let bytes = fs::read(&path)?;
                if slip.starts_with("slip-") && nova_desk::pending_send(&bytes) {
                    pending.insert(slip.to_owned(), bytes);
                }
            } else if path.extension().is_none_or(|e| e != PART) {
                all.push((name.to_string(), fs::read(&path)?));
            }
        }
    }
    if !pending.is_empty() {
        all.retain(|(name, _)| !pending.contains_key(name));
        all.extend(pending);
    }
    Ok(all)
}

impl Disk {
    /// `told`: whether what comes `soon` could be written, when it could not be, and when it can again.
    pub fn start(lies: impl Into<Lies>, told: impl Fn(bool) + Send + 'static) -> Self {
        let (pieces, work) = channel();
        let leaves = Arc::new(AtomicBool::new(false));
        let lies = lies.into();
        let (at, ends) = (lies.clone(), leaves.clone());
        Self { pieces, writer: std::thread::spawn(move || write_all(&at, &work, &ends, &told)), lies, leaves }
    }

    /// Within a second. A later piece of the same name takes its place.
    pub fn soon(&self, name: String, bytes: Option<Vec<u8>>) {
        self.give(Piece { name, bytes, now: None });
    }

    /// At once, and again each second until it is done.
    pub fn now(&self, name: String, bytes: Option<Vec<u8>>, told: impl Fn(bool) + Send + 'static) {
        self.give(Piece { name, bytes, now: Some(Box::new(told)) });
    }

    fn give(&self, piece: Piece) {
        // The writer lives as long as this does.
        let _ = self.pieces.send(piece);
    }

    /// From now on each piece is tried once, and what the disk does not take waits for `leave`.
    pub fn leaves(&self) {
        self.leaves.store(true, Relaxed);
    }

    /// Writes what is left. `asks` comes back when the person has read that words of theirs cannot be kept, and then they
    /// are tried once more. It hears whether there are such words, for it also asks about `others` that lie elsewhere.
    pub fn leave(self, others: bool, asks: impl FnOnce(bool)) {
        self.leaves();
        drop(self.pieces);
        let mut left = self.writer.join().unwrap_or_default();
        let end = Instant::now() + HOLDS;
        while has_words(&left) && Instant::now() < end {
            std::thread::sleep(SOON / 10);
            write_left(&self.lies, &mut left);
        }
        let typed = has_words(&left);
        if typed || others {
            asks(typed);
            write_left(&self.lies, &mut left);
        }
    }
}

/// What somebody typed. The rest is a copy, or how the window stood.
fn has_words(left: &Left) -> bool {
    left.iter().any(|(name, bytes)| name.starts_with("slip-") && bytes.is_some())
}

/// First what makes room, then words: a long list must not take the last of it from them.
fn write_left(lies: &Lies, left: &mut Left) {
    for turn in 0..3 {
        left.retain(|name, bytes| {
            let its = if bytes.is_none() {
                0
            } else if name.starts_with("slip-") {
                1
            } else {
                2
            };
            its != turn || put(lies, name, bytes.as_deref()).is_err()
        });
    }
}

fn write_all(lies: &Lies, work: &Receiver<Piece>, leaves: &AtomicBool, tells: &dyn Fn(bool)) -> Left {
    let mut soon = Left::new();
    // The last round did not get all of it onto the disk.
    let (mut full, mut failed) = (false, false);
    let mut due: Option<Instant> = None;
    // What of them is written now.
    let mut round: Vec<String> = vec![];
    loop {
        let first = match due {
            Some(due) => work.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => work.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut last = matches!(first, Err(RecvTimeoutError::Disconnected));
        let mut piece = first.ok();
        // Drain what is already queued so a message never waits behind coalesced updates.
        while let Some(Piece { name, bytes, now }) = piece {
            if let Some(told) = now {
                soon.remove(&name);
                loop {
                    if put(lies, &name, bytes.as_deref()).is_ok() {
                        told(true);
                        break;
                    }
                    if leaves.load(Relaxed) {
                        soon.insert(name, bytes);
                        break;
                    }
                    told(false);
                    std::thread::sleep(SOON);
                }
            } else {
                soon.insert(name, bytes);
                due = due.or(Some(Instant::now() + SOON));
            }
            match work.try_recv() {
                Ok(next) => piece = Some(next),
                Err(TryRecvError::Empty) => piece = None,
                Err(TryRecvError::Disconnected) => {
                    last = true;
                    piece = None;
                }
            }
        }
        if last {
            write_left(lies, &mut soon);
            return soon;
        }
        if soon.is_empty() && round.is_empty() {
            due = None;
        }
        if due.is_some_and(|due| Instant::now() >= due) {
            if round.is_empty() {
                round = soon.keys().cloned().collect();
            }
            // One at a time: whoever waits for theirs is next.
            if let Some(name) = round.pop()
                && let Some(bytes) = soon.get(&name)
            {
                if put(lies, &name, bytes.as_deref()).is_ok() {
                    soon.remove(&name);
                } else {
                    failed = true;
                }
            }
            if round.is_empty() {
                if failed || full {
                    tells(!failed);
                }
                full = std::mem::take(&mut failed);
                due = (!soon.is_empty()).then(|| Instant::now() + SOON);
            }
        }
    }
}

fn put(lies: &Lies, name: &str, bytes: Option<&[u8]>) -> io::Result<()> {
    let folder = lies.of(name);
    let _one = nova_desk::SHARED.contains(&name).then(|| SHARES.lock().unwrap_or_else(|e| e.into_inner()));
    write(folder, name, bytes)
}

fn write(folder: &Path, name: &str, bytes: Option<&[u8]>) -> io::Result<()> {
    let to = folder.join(name);
    let slip = name.starts_with("slip-");
    let part = folder.join(format!("{name}.{}", if slip { "sending" } else { PART }));
    let Some(bytes) = bytes else {
        let remove = |path: &Path| {
            fs::remove_file(path).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        };
        if slip {
            remove(&part)?;
        }
        return remove(&to);
    };
    let mut file = File::create(&part)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&part, &to)?;
    // A new name is on the disk itself only when the folder is.
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_is_there_when_it_is_told_and_the_rest_when_the_writer_leaves() {
        let folder = tempfile::tempdir().unwrap();
        let disk = Disk::start(folder.path().to_path_buf(), |_| ());
        let (tell, told) = channel();
        disk.soon("places".into(), Some(b"old".into()));
        disk.soon("places".into(), Some(b"new".into()));
        disk.now("slip".into(), Some(b"words".into()), move |ok| tell.send(ok).unwrap());
        assert_eq!(told.recv(), Ok(true));
        assert_eq!(fs::read(folder.path().join("slip")).unwrap(), b"words", "on the disk before it is told");
        disk.leave(false, |_| panic!("all of it is there"));
        let mut all = read(folder.path()).unwrap();
        all.sort();
        assert_eq!(all, [("places".into(), b"new".to_vec()), ("slip".into(), b"words".to_vec())]);
    }

    /// A window that ends just then would take a message with it that was on no disk yet.
    #[test]
    fn a_message_does_not_wait_until_everything_else_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let disk = Disk::start(folder.path().to_path_buf(), |_| ());
        let there = || fs::read_dir(folder.path()).unwrap().count();
        (0..300).for_each(|n| disk.soon(format!("host-{n}"), Some(b"a list".into())));
        while there() == 0 {
            std::hint::spin_loop();
        }
        let (tell, told) = channel();
        disk.now("slip-1".into(), Some(b"words".into()), move |ok| tell.send(ok).unwrap());
        assert_eq!(told.recv(), Ok(true));
        assert!(there() < 300, "it came after all of them");
        disk.leave(false, |_| panic!("all of it is there"));
        assert_eq!(there(), 301, "and nothing was left out");
    }

    /// Many queued updates to one piece ahead of a message must not push that message behind the whole round.
    #[test]
    fn a_message_behind_queued_updates_does_not_wait_for_the_round() {
        let folder = tempfile::tempdir().unwrap();
        let disk = Disk::start(folder.path().to_path_buf(), |_| ());
        let there = || fs::read_dir(folder.path()).unwrap().count();
        (0..200).for_each(|n| disk.soon(format!("host-{n}"), Some(b"a list".into())));
        while there() == 0 {
            std::hint::spin_loop();
        }
        (0..150).for_each(|n| disk.soon("places".into(), Some(format!("v{n}").into_bytes())));
        let (tell, told) = channel();
        disk.now("slip-1".into(), Some(b"words".into()), move |ok| tell.send(ok).unwrap());
        assert_eq!(told.recv(), Ok(true));
        let written = there();
        assert!(written < 50, "it waited behind {written} files of the round");
        disk.leave(false, |_| panic!("all of it is there"));
        assert_eq!(there(), 202, "and nothing was left out");
    }

    #[test]
    fn what_is_taken_away_while_one_reads_is_no_trouble() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "places", Some(b"kept")).unwrap();
        std::thread::scope(|s| {
            // Another window sends what it said, over and over.
            let other = s.spawn(|| {
                for _ in 0..300 {
                    for n in 0..8 {
                        fs::write(folder.path().join(format!("slip-{n}")), b"words").unwrap();
                    }
                    for n in 0..8 {
                        write(folder.path(), &format!("slip-{n}"), None).unwrap();
                    }
                }
            });
            while !other.is_finished() {
                let all = read(folder.path()).unwrap();
                assert!(all.iter().any(|(name, _)| name == "places"));
            }
        });
    }

    #[test]
    fn a_disk_that_does_not_take_it_is_asked_again() {
        let folder = tempfile::tempdir().unwrap();
        // A folder stands where the file should be.
        let in_the_way = folder.path().join("slip.part");
        fs::create_dir(&in_the_way).unwrap();
        let disk = Disk::start(folder.path().to_path_buf(), |_| ());
        let (tell, told) = channel();
        disk.now("slip".into(), Some(b"words".into()), move |ok| tell.send(ok).unwrap());
        assert_eq!(told.recv(), Ok(false));
        fs::remove_dir(&in_the_way).unwrap();
        assert!(told.iter().any(|ok| ok), "it goes on by itself");
        assert_eq!(fs::read(folder.path().join("slip")).unwrap(), b"words");
    }
}
