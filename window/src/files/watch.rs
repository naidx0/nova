//! Whether what stands in a talk as made is still there, a file or somebody who answers, and whether the file was written
//! again. It is looked at away from the window, which hears of it only when that changed.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use nova_model::files;

use super::card::{self, Things};
use crate::nova::Nova;
use crate::pages;

const LOOKS: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 5_000 });
/// Only what was drawn last. What a page follows counts as long as the window is there, and is none of these.
const MOST: usize = 48;

/// Each address, whether it was gone when it was looked at last, when its file was written, and whether a page follows it.
type All = Arc<Mutex<Vec<(String, bool, Option<SystemTime>, bool)>>>;

/// It ends with the window, and rests while nobody sees that.
#[derive(Default)]
pub struct Watch(std::cell::RefCell<Option<(All, Sender<()>)>>, Arc<AtomicBool>);

fn looked(url: &str) -> (bool, Option<SystemTime>) {
    match files::file_path(url) {
        Some(path) => (!Path::new(&path).exists(), written(url)),
        None => (files::door(url).is_some_and(|port| !nova_host::site::runs(port)), None),
    }
}

fn written(url: &str) -> Option<SystemTime> {
    std::fs::metadata(files::file_path(url)?).ok()?.modified().ok()
}

impl Watch {
    /// Before each picture. Whoever sees the window again sees what changed meanwhile.
    pub fn rests(&self, unseen: bool) {
        if self.1.swap(unseen, Relaxed) && !unseen {
            self.0.borrow().iter().for_each(|(_, new)| _ = new.send(()));
        }
    }

    #[cfg(test)]
    pub fn probe(&self) -> String {
        self.0.borrow().as_ref().map_or("none".into(), |it| format!("{:?}", it.0.lock().unwrap()))
    }

    pub fn looks(&self, nova: &Nova, url: &str) {
        self.keeps(nova, url, false);
    }

    /// For a page that shows what this file says. It is asked for only once, so it stays.
    pub fn follows(&self, nova: &Nova, url: &str) {
        self.keeps(nova, url, true);
    }

    fn keeps(&self, nova: &Nova, url: &str, follows: bool) {
        let mut mine = self.0.borrow_mut();
        let (all, new) = mine.get_or_insert_with(|| starts(nova, self.1.clone()));
        let mut all = all.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(it) = all.iter_mut().find(|it| it.0 == url) {
            it.3 |= follows;
            return;
        }
        if !follows && all.iter().filter(|it| !it.3).count() >= MOST {
            let oldest = all.iter().position(|it| !it.3);
            oldest.into_iter().for_each(|n| _ = all.remove(n));
        }
        all.push((url.into(), nova.see::<Things>().gone.contains(url), written(url), follows));
        let _ = new.send(());
    }
}

fn starts(nova: &Nova, rests: Arc<AtomicBool>) -> (All, Sender<()>) {
    let (all, post, (new, hears)) = (All::default(), nova.post(), channel());
    let its = all.clone();
    std::thread::spawn(move || {
        let waits = || match rests.load(Relaxed) {
            true => hears.recv().map_err(|_| RecvTimeoutError::Disconnected),
            false => hears.recv_timeout(LOOKS),
        };
        while waits() != Err(RecvTimeoutError::Disconnected) {
            while hears.try_recv().is_ok() {}
            if rests.load(Relaxed) {
                continue;
            }
            let known = its.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let other: Vec<_> = known
                .into_iter()
                .filter_map(|(url, was, at, _)| {
                    Some(looked(&url)).filter(|now| *now != (was, at)).map(|now| (url, now, was))
                })
                .collect();
            if other.is_empty() {
                continue;
            }
            for it in its.lock().unwrap_or_else(|e| e.into_inner()).iter_mut() {
                (it.1, it.2) = other.iter().find(|now| now.0 == it.0).map_or((it.1, it.2), |now| now.1);
            }
            post.send(move |n| {
                for (url, (gone, _), was) in other {
                    let all = &mut n.my::<Things>().gone;
                    _ = if gone { all.insert(url.clone()) } else { all.remove(&url) };
                    match files::file_path(&url) {
                        Some(path) => {
                            if !gone {
                                card::again(n, Path::new(&path));
                            }
                            pages::written_again(n, Path::new(&path));
                        }
                        None if gone != was => pages::runs(n, &url, !gone),
                        _ => {}
                    }
                }
            });
        }
    });
    (all, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Screen;

    #[test]
    fn nothing_is_looked_at_for_a_window_that_nobody_sees() {
        let mut s = Screen::new();
        let file = std::env::temp_dir().join(format!("nova-watch-{}.md", std::process::id()));
        std::fs::write(&file, "# Tea").unwrap();
        let url = format!("file://{}", file.display());
        s.window.nova.see::<Watch>().looks(&s.window.nova, &url);
        let gone = |s: &Screen| s.window.nova.see::<Things>().gone.contains(&url);
        s.window.rate.covered = Some(|_| true);
        s.run(300.0);
        // One look can be on its way.
        std::thread::sleep(2 * LOOKS);
        std::fs::remove_file(&file).unwrap();
        let end = std::time::Instant::now() + 5 * LOOKS;
        while std::time::Instant::now() < end {
            s.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!gone(&s), "it was looked at for nobody");
        s.window.rate.covered = Some(|_| false);
        s.until("that it is gone", gone);
    }
}
