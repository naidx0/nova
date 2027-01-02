//! What stands in the files of the agents' programs, read into `nova_store::logs`: several files at a time, each on from where
//! it ended, or as a whole when it is another one.

use nova_agents::{Are, Conversation, GROK, Reads, Rows, Said, Talk, counts, grok, grok_counts};
use nova_model::Ms;
use nova_store::{
    Result,
    logs::{self, Answer, Logs, Place},
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Instant, SystemTime},
};
use uuid::Uuid;

/// So much at a time. A line that is longer says nothing about tokens.
const PIECE: usize = 4 << 20;

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Log {
    path: PathBuf,
    agent: String,
    are: Way,
    pub size: u64,
    changed: SystemTime,
    /// Nobody writes to it now, as far as can be seen.
    quiet: bool,
    place: Place,
    /// The last row of one that has rows, when it was looked at.
    last: u64,
    /// What one version wrote down the next one may have taken over into its other file, under other names.
    twice: bool,
}

#[derive(Clone)]
enum Way {
    /// Lines that are read on from where they ended.
    Lines(Reads),
    /// The same, which its program has compressed since and does not change any more.
    Zipped(Reads),
    /// The counts of a session of Grok, written anew each time.
    Counts,
    Conversation,
    /// Rows that are read on from the last one.
    Rows(Rows),
    /// What another program kept of the logs in this folder.
    Counted(PathBuf),
}

/// The counts of a session are not larger than this.
const LONGEST: u64 = 64 << 20;

/// So many answers of such a file are held at a time.
const MANY: usize = 10_000;

impl Log {
    /// So much of it is still to be read.
    pub fn left(&self) -> u64 {
        match self.are {
            Way::Lines(_) => self.size.saturating_sub(self.place.at),
            // How far it was read is the number of a row there.
            Way::Rows(_) if self.place.changed == ms(self.changed) => 0,
            Way::Rows(_) => {
                let read = self.place.at.min(self.last) as f64 / self.last.max(1) as f64;
                ((self.size as f64 * (1.0 - read)) as u64).max(1)
            }
            _ if (self.place.at, self.place.changed) == (self.size, ms(self.changed)) => 0,
            _ => self.size,
        }
    }
}

fn ms(at: SystemTime) -> Ms {
    at.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |it| it.as_millis() as Ms)
}

/// All files below it, or only those right in it. A link leads elsewhere, and is left alone.
fn below(folder: &Path, deep: bool, found: &mut dyn FnMut(PathBuf, &str, &fs::DirEntry)) {
    for it in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(kind) = it.file_type() else { continue };
        if kind.is_dir() {
            if deep {
                below(&it.path(), deep, found);
            }
        } else if kind.is_file()
            && let Some(name) = it.file_name().to_str()
        {
            found(it.path(), name, &it);
        }
    }
}

/// How this file is read, if it is one of theirs.
fn way(are: &Are, name: &str) -> Option<Way> {
    match are {
        Are::Lines(Some(only), reads) => (name == *only).then_some(Way::Lines(*reads)),
        Are::Lines(None, reads) if name.ends_with(".jsonl") => Some(Way::Lines(*reads)),
        Are::Lines(None, reads) if name.ends_with(".jsonl.zst") => Some(Way::Zipped(*reads)),
        Are::Grok if name == GROK[0] => Some(Way::Lines(grok)),
        Are::Grok if name == GROK[1] => Some(Way::Counts),
        Are::Conversations if name.ends_with(".db") => Some(Way::Conversation),
        Are::Rows(it) => (name == it.file).then_some(Way::Rows(*it)),
        _ => None,
    }
}

/// What Nova knows of the sessions that it had.
pub struct Known {
    pub nova: HashMap<String, Uuid>,
    /// Since when there is each fork.
    pub forks: HashMap<Uuid, Ms>,
    pub named: Ms,
}

impl Known {
    /// The log of a fork repeats what the first one took, and there it counts.
    fn repeats(&self, session: &str, at: Ms) -> bool {
        self.nova.get(session).and_then(|it| self.forks.get(it)).is_some_and(|since| at < *since)
    }
}

/// Every file that changed since then, the newest first, and how far it was read.
pub fn files(logs: &Logs, all: Vec<(String, nova_agents::Logs)>, since: Ms) -> Result<Vec<Log>> {
    let mut places = logs.places()?;
    let (mut found, mut counted) = (vec![], vec![]);
    for (agent, it) in all {
        let twice = matches!(it.are, Are::Grok);
        for path in it.counted {
            let Some(is) = fs::symlink_metadata(&path).ok().filter(|it| it.is_file()) else { continue };
            let (are, changed) = (Way::Counted(it.folders[0].clone()), is.modified().unwrap_or(SystemTime::UNIX_EPOCH));
            let place = places.remove(&*path.to_string_lossy()).unwrap_or_default();
            counted.push(Log {
                path,
                agent: agent.clone(),
                are,
                size: is.len(),
                changed,
                quiet: true,
                place,
                last: 0,
                twice,
            });
        }
        for folder in &it.folders {
            below(folder, matches!(it.are, Are::Lines(..) | Are::Grok), &mut |path, name, file| {
                let (Some(are), Ok(is)) = (way(&it.are, name), file.metadata()) else { return };
                let (mut size, mut changed) = (is.len(), is.modified().unwrap_or(SystemTime::UNIX_EPOCH));
                let mut quiet = true;
                if matches!(are, Way::Conversation | Way::Rows(_)) {
                    // What came last stands beside it.
                    let mut beside = path.as_os_str().to_owned();
                    beside.push("-wal");
                    if let Ok(is) = fs::metadata(beside)
                        && is.len() > 0
                    {
                        quiet = false;
                        size += is.len();
                        changed = changed.max(is.modified().unwrap_or(changed));
                    }
                }
                if ms(changed) >= since {
                    let mut place = places.remove(&*path.to_string_lossy()).unwrap_or_default();
                    if matches!(are, Way::Lines(_)) && place.at > size {
                        // Written anew. What it said before is known by name, and does not count again.
                        place = Place::default();
                    }
                    found.push(Log { path, agent: agent.clone(), are, size, changed, quiet, place, last: 0, twice });
                }
            });
        }
    }
    found.sort_by_key(|it| std::cmp::Reverse(it.changed));
    // After all that the programs say themselves.
    found.append(&mut counted);
    Ok(found)
}

/// Reads on in these while there is time, and says how much of them is still to be read.
pub fn read(logs: &mut Logs, all: &mut [Log], known: &Known, until: Instant, hands: usize) -> Result<u64> {
    let left = AtomicU64::new(0);
    let (next, logs, failed) = (AtomicUsize::new(0), Mutex::new(logs), Mutex::new(None));
    let all: Vec<_> = all.iter_mut().filter(|it| it.left() > 0).map(Mutex::new).collect();
    let hand = || {
        while let Some(log) = all.get(next.fetch_add(1, Relaxed)) {
            let log = &mut **lock(log);
            if Instant::now() < until && lock(&failed).is_none() {
                match one(&logs, log, known, until) {
                    Ok(true) => {}
                    // One that cannot be read, or went away meanwhile, holds up nobody.
                    Ok(false) => continue,
                    Err(e) => *lock(&failed) = Some(e),
                }
            }
            left.fetch_add(log.left(), Relaxed);
        }
    };
    std::thread::scope(|s| {
        (1..hands.min(all.len())).for_each(|_| _ = s.spawn(hand));
        hand();
    });
    failed.into_inner().unwrap_or_else(PoisonError::into_inner).map_or(Ok(left.into_inner()), Err)
}

/// Says whether it can be read. How far it came stands in it.
fn one(logs: &Mutex<&mut Logs>, log: &mut Log, known: &Known, until: Instant) -> Result<bool> {
    let mut talk = Talk {
        session: log.place.session.clone(),
        model: log.place.model.clone(),
        nova: log.place.nova,
        memo: serde_json::from_str(&log.place.memo).unwrap_or_default(),
        ..Talk::default()
    };
    let mut said: Vec<(Talk, Said)> = vec![];
    let counted = matches!(log.are, Way::Counted(_));
    let keeps = |log: &mut Log, talk: &Talk, said: &mut Vec<(Talk, Said)>, at: u64, changed: Ms| {
        let own = said.iter().filter(|(talk, it)| !known.repeats(&talk.session, it.at));
        let answers = own.map(|(talk, it)| Answer {
            name: &it.name,
            session: &talk.session,
            model: &talk.model,
            nova: talk.nova || known.nova.contains_key(&talk.session),
            maybe: (!counted || it.at >= known.named).then_some(talk.maybe && it.at < known.named),
            at: it.at,
            tokens: it.tokens,
            speed: it.speed,
            cost: it.cost,
            helpers: &talk.memo.helpers,
            twice: log.twice,
        });
        let (session, model) = (talk.session.clone(), talk.model.clone());
        let place = Place {
            at,
            changed,
            session,
            model,
            nova: talk.nova,
            memo: serde_json::to_string(&talk.memo).unwrap_or_default(),
        };
        lock(logs).read(&log.agent, &log.path.to_string_lossy(), &place, answers)?;
        log.place = place;
        said.clear();
        Result::Ok(())
    };
    let (size, changed) = (log.size, ms(log.changed));
    match log.are.clone() {
        Way::Lines(reads) => {
            let Ok(mut file) = File::open(&log.path) else { return Ok(false) };
            let mut piece = Vec::with_capacity(PIECE.min(log.left() as usize));
            while log.left() > 0 && Instant::now() < until {
                piece.clear();
                if file.seek(SeekFrom::Start(log.place.at)).is_err()
                    || (&mut file).take(PIECE as u64).read_to_end(&mut piece).is_err()
                {
                    return Ok(false);
                }
                // The last line may still be written.
                let whole = match memchr::memrchr(b'\n', &piece) {
                    Some(end) => end + 1,
                    None if piece.len() == PIECE => PIECE,
                    None => return Ok(false),
                };
                for line in piece[..whole].split(|it| *it == b'\n') {
                    reads(&mut talk, line, &mut |talk, it| said.push((talk.clone(), it)));
                }
                let at = log.place.at + whole as u64;
                keeps(log, &talk, &mut said, at, 0)?;
            }
        }
        Way::Zipped(reads) => {
            talk = Talk::default();
            let Ok(file) = File::open(&log.path) else { return Ok(false) };
            if unzipped(file, &mut |line| reads(&mut talk, line, &mut |talk, it| said.push((talk.clone(), it))))
                .is_err()
            {
                return Ok(false);
            }
            keeps(log, &talk, &mut said, size, changed)?;
        }
        Way::Counts => {
            // It may be written just now, and is whole the next time.
            let bytes = fs::File::open(&log.path).and_then(|it| {
                let mut bytes = vec![];
                it.take(LONGEST).read_to_end(&mut bytes).map(|_| bytes)
            });
            talk = Talk::default();
            if !bytes.is_ok_and(|it| grok_counts(&mut talk, &it, &mut |talk, it| said.push((talk.clone(), it)))) {
                return Ok(false);
            }
            keeps(log, &talk, &mut said, size, changed)?;
        }
        Way::Conversation => {
            let mut its = Conversation::default();
            if logs::blobs(&log.path, log.quiet, &Conversation::TABLES, &mut |table, blob| its.row(table, blob))
                .is_err()
            {
                return Ok(false);
            }
            talk = Talk::default();
            talk.session = log.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            its.ends(&mut talk, changed, &mut |talk, it| said.push((talk.clone(), it)));
            keeps(log, &talk, &mut said, size, changed)?;
        }
        Way::Rows(it) => {
            let mut each = |session: &str, words: &[u8]| {
                session.clone_into(&mut talk.session);
                (it.reads)(&mut talk, words, &mut |talk, it| said.push((talk.clone(), it)));
                Instant::now() < until
            };
            let Ok([at, last]) = logs::rows(&log.path, log.quiet, it.asks, log.place.at, &mut each) else {
                return Ok(false);
            };
            log.last = last;
            keeps(log, &talk, &mut said, at, if at == last { changed } else { 0 })?;
        }
        Way::Counted(folder) => {
            let Ok(file) = File::open(&log.path) else { return Ok(false) };
            let mut went = Ok(());
            let reach = counts(&file, &folder, &mut |talk, it| {
                said.push((talk.clone(), it));
                if said.len() == MANY && went.is_ok() {
                    went = keeps(log, talk, &mut said, 0, 0);
                }
            });
            went?;
            // One that is written in another way is left alone until it changes.
            if let Ok(Some(it)) = reach {
                lock(logs).told(&log.agent, it.looked, it.first, changed)?;
            }
            keeps(log, &Talk::default(), &mut said, size, changed)?;
        }
    }
    Ok(true)
}

/// Every line of a file that zstd made shorter, in one or more parts.
fn unzipped(file: File, line: &mut dyn FnMut(&[u8])) -> io::Result<()> {
    let mut file = BufReader::with_capacity(1 << 18, file);
    let mut its = vec![];
    while !file.fill_buf()?.is_empty() {
        let part = ruzstd::decoding::StreamingDecoder::new(&mut file).map_err(io::Error::other)?;
        let mut part = BufReader::with_capacity(1 << 18, part);
        while part.read_until(b'\n', &mut its)? > 0 {
            if its.ends_with(b"\n") {
                line(&its);
                its.clear();
            }
        }
    }
    line(&its);
    Ok(())
}
