//! Whether files are still there, asked of disks of which one can be away: a share of a network keeps whoever asks it for a
//! minute. Each gets a moment. After that it is left alone for a while, and nobody says that its files are gone.

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

const MOMENT: Duration = Duration::from_millis(500);
/// So long one that did not answer is not asked again.
const AWAY: Duration = Duration::from_secs(60);

static ALL: LazyLock<Disks> = LazyLock::new(|| Disks::new(Path::exists));

/// Nothing: its disk does not say.
pub fn there(path: &Path) -> Option<bool> {
    ALL.there(path)
}

struct Disks {
    asks: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
    away: Mutex<HashMap<PathBuf, Instant>>,
    /// Who asked last and came back. One that a disk keeps is not waited for: another one takes its place.
    rests: Mutex<Option<Asks>>,
}

struct Asks {
    says: mpsc::Sender<PathBuf>,
    hears: mpsc::Receiver<bool>,
}

impl Disks {
    fn new(asks: impl Fn(&Path) -> bool + Send + Sync + 'static) -> Self {
        Self { asks: Arc::new(asks), away: Mutex::default(), rests: Mutex::default() }
    }

    fn begins(&self) -> Option<Asks> {
        let ((says, all), (answers, hears)) = (mpsc::channel::<PathBuf>(), mpsc::channel());
        let asks = Arc::clone(&self.asks);
        let runs = move || all.into_iter().map(|it| asks(&it)).try_for_each(|it| answers.send(it));
        thread::Builder::new().name("disks".into()).spawn(runs).ok()?;
        Some(Asks { says, hears })
    }

    fn there(&self, path: &Path) -> Option<bool> {
        let disk = disk_of(path);
        let away = || self.away.lock().unwrap_or_else(|it| it.into_inner());
        if away().get(&disk).is_some_and(|since| since.elapsed() < AWAY) {
            return None;
        }
        let rests = || self.rests.lock().unwrap_or_else(|it| it.into_inner());
        let had = rests().take();
        let one = had.map_or_else(|| self.begins(), Some)?;
        one.says.send(path.into()).ok()?;
        let answer = one.hears.recv_timeout(MOMENT).ok();
        if answer.is_some() {
            away().remove(&disk);
            *rests() = Some(one);
        } else {
            away().insert(disk, Instant::now());
        }
        answer
    }
}

/// `C:`, `\\server\share`, `/Volumes/Shop`, `/mnt/shop`: what is away as a whole.
fn disk_of(path: &Path) -> PathBuf {
    if let Some(it @ Component::Prefix(_)) = path.components().next() {
        return it.as_os_str().into();
    }
    path.components().take(3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A thousand files on a share that is away cost one moment and not a thousand, and those of the other disk are known.
    #[test]
    fn a_disk_that_does_not_answer_is_asked_once_and_the_others_go_on() {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let disks = Disks::new(move |path| {
            if path.starts_with("/Volumes/Share") {
                count.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_secs(20));
            }
            path.ends_with("tea.md")
        });
        let began = Instant::now();
        for n in 0..1_000 {
            assert_eq!(disks.there(Path::new(&format!("/Volumes/Share/{n}/tea.md"))), None);
            assert_eq!(disks.there(Path::new("/Users/shop/tea.md")), Some(true));
            assert_eq!(disks.there(Path::new("/Users/shop/gone.md")), Some(false));
        }
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert!(began.elapsed() < 6 * MOMENT, "{:?}", began.elapsed());
    }
}
