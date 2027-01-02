//! A drawing lies on the disk without anybody saving it. A thread of its own writes it, first beside its place and then into
//! it, so that nobody ever reads half of one. What somebody else wrote there meanwhile is never written over: it is put
//! together with ours, also when the pane is gone by then.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nova_desk::words::Unkept;
use nova_model::plugs;
use stencil_canvas::doc::Doc;
use stencil_canvas::export;
use stencil_canvas::model::{Ids, Snapshot};

use super::{aside, differs};

use crate::nova::Post;
use crate::plugs::sum;

/// So long the window waits for the disk when it goes.
const WAITS: Duration = Duration::from_secs(5);
/// So long nobody drew before the disk has to have it for good. That costs a laptop more than the writing does.
const RESTS: Duration = Duration::from_secs(2);
/// So long and so often it looks whether something that is new still comes. A window without pictures has no time that passes.
const LOOKS: (Duration, u8) = (Duration::from_millis(500), 5);

/// What was refused is tried again after this, and after twice as long each time, up to the second.
const AGAIN: (Duration, Duration) = (Duration::from_millis(400), Duration::from_secs(60));

/// What of this window is on its way to the disk. The last is for who tries again: one at a time.
#[derive(Clone, Default)]
pub struct Way(Arc<(Mutex<Goes>, Condvar, Mutex<()>)>);

#[derive(Default)]
struct Goes {
    /// Not in its file yet.
    new: usize,
    /// In its file, and a power cut could still take it.
    loose: usize,
    /// What was refused last, one for each drawing. It is here also when nobody has the drawing any more.
    left: Vec<Left>,
    #[cfg(test)]
    fast: usize,
    #[cfg(test)]
    tried: usize,
}

struct Left {
    known: Arc<Known>,
    it: Arc<Snapshot>,
    ours: bool,
    /// It lies in Nova's own folder, and the next start takes it from there.
    aside: bool,
}

impl Left {
    fn new(known: &Arc<Known>, it: Arc<Snapshot>, ours: bool) -> Self {
        let aside = lays(known, &it);
        Self { known: known.clone(), it, ours, aside }
    }
}

/// Whether the next start can take it.
fn lays(known: &Known, it: &Snapshot) -> bool {
    let [at, older @ ..] = &known.aside[..] else { return false };
    let (path, was) = (lock(&known.path).clone(), lock(&known.file).it.clone());
    let lies = aside::lays(at, &path, &was, it).is_ok();
    if lies {
        older.iter().for_each(|it| _ = std::fs::remove_file(it));
    }
    lies
}

impl Way {
    fn goes(&self, does: impl FnOnce(&mut Goes)) {
        does(&mut lock(&self.0.0));
        self.0.1.notify_all();
    }

    fn until(&self, longest: Duration, is: impl Fn(&Goes) -> bool) {
        drop(self.0.1.wait_timeout_while(lock(&self.0.0), longest, |it| !is(it)));
    }

    /// Until all of it is there for good. What was refused is tried once more, also when this is asked again. Comes back with
    /// the files that did not get it.
    pub fn leave(&self) -> Vec<Unkept> {
        self.until(WAITS, |it| it.new + it.loose == 0);
        let mut left = std::mem::take(&mut lock(&self.0.0).left);
        let mut all = vec![];
        left.retain_mut(|left| {
            let path = lock(&left.known.path).clone();
            let went = write(&path, &left.it, &left.known, &mut left.ours, true).and_then(|()| Ok(fast(&path)?));
            let Err(why) = went else {
                left.known.has_it();
                return false;
            };
            left.aside = left.aside || lays(&left.known, &left.it);
            let says = format!("Couldn't save {}: {}.", called("the", &path), why.says());
            all.push(Unkept { says, comes_back: left.aside });
            true
        });
        lock(&self.0.0).left = left;
        all
    }

    /// Until whoever reads the files reads the last of it.
    pub fn arrives(&self) {
        self.until(WAITS / 5, |it| it.new == 0);
    }

    /// How often something was written, or refused.
    #[cfg(test)]
    pub fn tried(&self) -> usize {
        lock(&self.0.0).tried
    }

    #[cfg(test)]
    pub fn fast(&self) -> (usize, usize) {
        let it = lock(&self.0.0);
        (it.fast, it.new + it.loose)
    }
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(|e| e.into_inner())
}

/// What both sides know of the file.
#[derive(Default)]
struct Known {
    file: Mutex<Lies>,
    /// Where it lies. The person can give it another name.
    path: Mutex<PathBuf>,
    last: Mutex<Last>,
    /// Where it lies while the disk refuses it, and what else of it is still there.
    aside: Vec<PathBuf>,
}

impl Known {
    /// Its file has all of it for good.
    fn has_it(&self) {
        self.aside.iter().for_each(|it| _ = std::fs::remove_file(it));
    }
}

/// How far the last of one drawing got.
#[derive(Default)]
struct Last {
    /// So many are on their way.
    new: usize,
    /// Why the one before did not get there.
    refused: Option<String>,
    /// The window before could not save it, and nobody has heard yet how it goes now.
    back: bool,
    /// It was closed, and is kept only until it is there.
    ends: bool,
}

/// Whether the last of one drawing is in its file.
#[derive(Clone)]
pub struct Arrives {
    known: Arc<Known>,
    way: Way,
}

impl Arrives {
    /// Waits a moment for it. Why it is not there, if it is not.
    pub fn waits(&self) -> Option<String> {
        self.way.until(WAITS / 5, |_| lock(&self.known.last).new == 0);
        let last = lock(&self.known.last);
        last.refused.clone().or_else(|| (last.new > 0).then(|| "the disk isn't responding".into()))
    }

    /// As if the disk were slow.
    #[cfg(test)]
    pub fn holds(&self, does: bool) {
        self.way.goes(|_| {
            let mut last = lock(&self.known.last);
            if does { last.new += 1 } else { last.new -= 1 }
        });
    }
}

#[derive(Default)]
struct Lies {
    /// Whatever the pane wrote or took in: that is no news for it.
    sums: HashSet<u64>,
    /// What of it the pane has. What others changed is told by it.
    it: Snapshot,
}

enum Said {
    Waits,
    All(Arc<Snapshot>),
    Fast,
}

pub struct Keeps {
    known: Arc<Known>,
    gives: Sender<Said>,
    /// Something went that a power cut could still take.
    loose: Cell<bool>,
    way: Way,
}

impl Keeps {
    pub fn new(path: PathBuf, way: &Way, post: Post, aside: Vec<PathBuf>) -> Self {
        let known = Arc::new(Known { path: Mutex::new(path), aside, ..Known::default() });
        let (gives, gets) = channel();
        let (its, on) = (known.clone(), way.clone());
        std::thread::spawn(move || writes(&gets, &its, &on, &post));
        Self { known, gives, loose: Cell::new(false), way: way.clone() }
    }

    /// This was read there. Nothing when it is what we know already, else what lay there before.
    pub fn takes(&self, read: u64, it: &Snapshot) -> Option<Snapshot> {
        let mut lies = lock(&self.known.file);
        lies.sums.insert(read).then(|| std::mem::replace(&mut lies.it, it.clone()))
    }

    /// How its file was when this was refused, by the window before.
    pub fn goes_on(&self, was: Snapshot, is: Snapshot) {
        lock(&self.known.file).it = was;
        lock(&self.known.last).back = true;
        self.gives(is);
        self.ends();
    }

    pub fn path(&self) -> PathBuf {
        lock(&self.known.path).clone()
    }

    /// From here on it lies there, and nothing of the file before is ours.
    pub fn goes_to(&self, path: PathBuf) {
        *lock(&self.known.path) = path;
        *lock(&self.known.file) = Lies::default();
    }

    /// What we know of its file.
    pub fn was(&self) -> Snapshot {
        lock(&self.known.file).it.clone()
    }

    /// It lies here now. Whether that is news: then all of it is to be given once more, for a stroke can have gone to where it
    /// lay before.
    pub fn lies(&self, path: PathBuf) -> bool {
        let mut at = lock(&self.known.path);
        *at != path && {
            *at = path;
            true
        }
    }

    pub fn gives(&self, all: impl Into<Arc<Snapshot>>) {
        self.way.goes(|it| {
            it.new += 1;
            lock(&self.known.last).new += 1;
        });
        self.loose.set(true);
        if self.gives.send(Said::All(all.into())).is_err() {
            self.way.goes(|it| {
                it.new -= 1;
                lock(&self.known.last).new -= 1;
            });
        }
    }

    pub fn arrives(&self) -> Arrives {
        Arrives { known: self.known.clone(), way: self.way.clone() }
    }

    /// Something is new and is given once one rests.
    pub fn waits(&self) {
        _ = self.gives.send(Said::Waits);
    }

    /// What was given is made fast now, and not only when one rests.
    pub fn hurries(&self) {
        if self.loose.take() {
            _ = self.gives.send(Said::Fast);
        }
    }

    /// It is closed. Whether it has to be kept, for not all of it is there. Then `super::is_there` says when it is.
    pub fn ends(&self) -> bool {
        let mut last = lock(&self.known.last);
        last.ends = last.new > 0 || last.refused.is_some();
        last.ends
    }

    /// The last of it did not get there.
    pub fn is_refused(&self) -> bool {
        lock(&self.known.last).refused.is_some()
    }
}

/// As one says it in a line. It may lie where nobody looks.
fn called(the: &str, path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("{the} drawing \u{201c}{}\u{201d}", plugs::called(&name))
}

/// For a drawing that no pane has: when this comes back it lies there, and whoever reads it next finds it.
pub fn once(path: PathBuf, way: &Way, (read, was): (u64, Snapshot), is: &Snapshot) -> Result<(), String> {
    let known = Known { file: Mutex::new(Lies { sums: HashSet::from([read]), it: was }), ..Known::default() };
    write(&path, is, &known, &mut false, false).map_err(|why| match why {
        Not::Theirs(_) => "Another app changed this file, and it's no longer a drawing.".to_owned(),
        Not::Disk(why) => format!("Couldn't save this drawing: {why}."),
    })?;
    way.goes(|it| it.loose += 1);
    let way = way.clone();
    std::thread::spawn(move || {
        _ = fast(&path);
        way.goes(|it| it.loose -= 1);
    });
    Ok(())
}

/// From here on it is there after a power cut too. One that is gone needs nothing.
pub fn fast(path: &Path) -> std::io::Result<()> {
    match std::fs::File::options().write(true).open(path) {
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(()),
        file => file.map_err(|why| stands(path, why))?.sync_all(),
    }
}

enum Not {
    /// Somebody else wrote this there, and it is no drawing. It is theirs.
    Theirs(u64),
    Disk(std::io::Error),
}

impl Not {
    fn says(&self) -> String {
        match self {
            Self::Theirs(_) => "another app changed it, and it's no longer a drawing".into(),
            Self::Disk(why) => why.to_string(),
        }
    }
}

impl From<std::io::Error> for Not {
    fn from(why: std::io::Error) -> Self {
        Self::Disk(why)
    }
}

fn writes(gets: &Receiver<Said>, known: &Arc<Known>, way: &Way, post: &Post) {
    let (mut ours, mut told, mut loose, mut hurries, mut looks) = (false, false, false, false, 0);
    let mut at = lock(&known.path).clone();
    // How often it was refused in a row, and when it is tried again.
    let (mut refused, mut again) = (0, None::<Instant>);
    // What somebody wrote there that is no drawing. It may be half of one, so it counts when it is still so the next time.
    let mut strange = None;
    let mut aside = known.aside.iter().any(|it| it.exists());
    nova_first::clears(&at);
    loop {
        let next = match (hurries, looks, loose) {
            (true, ..) => Ok(Said::Fast),
            (_, 1.., _) => gets.recv_timeout(LOOKS.0),
            (_, _, true) => gets.recv_timeout(RESTS),
            _ => match again {
                Some(due) => gets.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => gets.recv().map_err(Into::into),
            },
        };
        hurries = false;
        let went = match next {
            Ok(Said::Waits) => {
                looks = LOOKS.1;
                continue;
            }
            // It is woken, and gives at once if nobody sees it.
            Err(RecvTimeoutError::Timeout) if looks > 0 => {
                looks -= 1;
                post.send(|_| ());
                continue;
            }
            Ok(Said::All(mut it)) => {
                looks = 0;
                // Only the last state of it is worth the way.
                while let Ok(newer) = gets.try_recv() {
                    match newer {
                        Said::All(newer) => {
                            (it, looks) = (newer, 0);
                            way.goes(|it| {
                                it.new -= 1;
                                lock(&known.last).new -= 1;
                            });
                        }
                        Said::Waits => looks = LOOKS.1,
                        Said::Fast => hurries = true,
                    }
                }
                let to = lock(&known.path).clone();
                let one = (refused > 0).then(|| lock(&way.0.2));
                let went = write(&to, &it, known, &mut ours, true);
                drop(one);
                if went.is_ok() && at != to {
                    left(&at, &to, known);
                    at = to;
                }
                let mut refuses = None;
                if went.is_err() {
                    let left = Left::new(known, it, ours);
                    aside |= left.aside;
                    refuses = Some(left);
                } else if aside && fast(&at).is_ok() {
                    known.has_it();
                    aside = false;
                }
                let first = went.is_ok() && !loose;
                loose |= first;
                let (mut ends, mut back) = (false, false);
                // In one, or somebody who leaves would not wait for the second half.
                way.goes(|goes| {
                    goes.new -= 1;
                    goes.loose += usize::from(first);
                    #[cfg(test)]
                    (goes.tried += 1);
                    goes.left.retain(|it| !Arc::ptr_eq(&it.known, known));
                    goes.left.extend(refuses);
                    let mut last = lock(&known.last);
                    last.new -= 1;
                    last.refused = went.as_ref().err().map(Not::says);
                    back = std::mem::take(&mut last.back);
                    ends = last.ends && last.new == 0 && last.refused.is_none();
                });
                if back {
                    let is = match &went {
                        Ok(()) => "wasn't saved last time. It's saved now.".into(),
                        Err(why) => {
                            format!("was restored but still can't be saved: {}. Nova keeps trying.", why.says())
                        }
                    };
                    let says = format!("{} {is}", called("The", &at));
                    post.send(move |n| n.tell(says));
                    told = true;
                }
                if ends {
                    let known = known.clone();
                    post.send(move |n| super::is_there(n, |it| Arc::ptr_eq(&it.known, &known)));
                }
                went
            }
            Ok(Said::Fast) | Err(_) if loose => {
                loose = false;
                let went = fast(&at).map_err(Not::Disk);
                way.goes(|it| {
                    it.loose -= 1;
                    #[cfg(test)]
                    (it.fast += 1);
                });
                // That is about what was written. What was refused since is still to be tried again.
                if went.is_ok() {
                    continue;
                }
                went
            }
            Ok(Said::Fast) => continue,
            // Whoever has it gives it as it is by now: others may have written there since.
            Err(RecvTimeoutError::Timeout) => {
                again = None;
                let known = known.clone();
                post.send(move |n| super::gives_again(n, |it| Arc::ptr_eq(&it.known, &known)));
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match went {
            Ok(()) => (told, refused, again, strange) = (false, 0, None, None),
            Err(why) => {
                let is = if let Not::Theirs(sum) = why { Some(sum) } else { None };
                if is.is_some() && std::mem::replace(&mut strange, is) == is {
                    let known = known.clone();
                    post.send(move |n| super::elsewhere(n, |it| Arc::ptr_eq(&it.known, &known)));
                }
                again = Some(Instant::now() + AGAIN.0.saturating_mul(1 << refused).min(AGAIN.1));
                refused = (refused + 1).min(16);
                // Else it would wait for the rest before it tries again.
                hurries = loose;
                if let Not::Disk(why) = why
                    && !std::mem::replace(&mut told, true)
                {
                    let name = called("the", &at);
                    post.send(move |n| {
                        n.tell(format!("Couldn't save {name}: {why}. Nova keeps trying."));
                    });
                }
            }
        }
    }
}

/// What this window wrote there while it got its other name is in the other one now. Of nobody else is anything taken.
fn left(was: &Path, is: &Path, known: &Known) {
    // Most disks take "Ship" and "ship" for one, so what is read under the old name can be the new one.
    let real = |it: &Path| nova_model::files::real(it).ok();
    if real(was) != real(is) && plugs::read(was).is_ok_and(|it| lock(&known.file).sums.contains(&sum(&it))) {
        _ = std::fs::remove_file(was);
    }
}

/// What stands in the way of a file, in our words: each system has its own, and none of them say it to a person.
fn stands(path: &Path, why: std::io::Error) -> std::io::Error {
    if path.is_dir() {
        std::io::Error::other("a folder has the same name")
    } else if path.ancestors().skip(1).any(Path::is_file) {
        std::io::Error::other("a file has the same name as its folder")
    } else {
        why
    }
}

/// `ours`: this window made the file. One that is empty again then goes. `waits`: also for a program that holds it a moment.
fn write(path: &Path, it: &Snapshot, known: &Known, ours: &mut bool, waits: bool) -> Result<(), Not> {
    let there = match plugs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => None,
        Err(why) => return Err(stands(path, why).into()),
    };
    // A pane that is open reads the same and takes it in by itself.
    let theirs = there.as_ref().filter(|it| !it.is_empty() && !lock(&known.file).sums.contains(&sum(it)));
    let mut all = Doc::new(it.clone());
    if let Some(theirs) = theirs {
        let theirs = export::open(theirs, &mut Ids::new(sum(theirs))).map_err(|_| Not::Theirs(sum(theirs)))?;
        all.apply(&differs(&lock(&known.file).it, &theirs));
    }
    if all.snapshot().shapes.is_empty() && (*ours || there.is_none()) {
        if there.is_some() {
            std::fs::remove_file(path)?;
        }
        lock(&known.file).it = it.clone();
        return Ok(());
    }
    let bytes = export::file(&all);
    plugs::fits(bytes.len() as u64)?;
    let folder = path.parent().unwrap_or(path);
    std::fs::create_dir_all(folder).map_err(|why| stands(path, why))?;
    let takes = |part: &Path| {
        // Whoever reads it now waits until it is known whose it is.
        let mut lies = lock(&known.file);
        std::fs::rename(part, path)?;
        lies.it = it.clone();
        // With something of theirs in it, it is news for the pane.
        if theirs.is_none() {
            lies.sums.insert(sum(&bytes));
        }
        Ok(())
    };
    nova_first::puts(path, &bytes, |it| if waits { nova_first::patient(|| takes(it)) } else { takes(it) })?;
    *ours |= there.is_none();
    Ok(())
}
