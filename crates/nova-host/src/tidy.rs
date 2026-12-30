//! Once a day, while nobody works, Nova takes away what it made for itself and nobody needs any more. Never anything that a person
//! made or can still ask for.

use crate::Host;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{task::spawn_blocking, time::sleep};

/// Whoever has just started Nova wants to work.
const FIRST: Duration = Duration::from_secs(600);
/// How often it is asked whether a day is over: the computer may have slept meanwhile.
const LOOKS: Duration = Duration::from_secs(3_600);
const DAY: Duration = Duration::from_secs(24 * 3_600);
/// Says when it was done last, also to the next engine.
const DONE: &str = "tidied";

pub async fn keep(host: Arc<Host>) {
    sleep(FIRST).await;
    loop {
        let done = host.folder.join(DONE);
        let works = !host.core().works.all.is_empty();
        // One from the future is no reason to wait for that day.
        let lately = age(&done).is_some_and(|it| it < DAY);
        if works || lately {
            sleep(if works { FIRST } else { LOOKS }).await;
            continue;
        }
        let here = host.clone();
        // What cannot go now is tried again tomorrow.
        let clears = move || {
            let _ = here.changes.shelf.clears(&|| here.core().works.all.is_empty());
            left(&here.folder).iter().for_each(|it| _ = fs::remove_file(it).or_else(|_| fs::remove_dir_all(it)));
        };
        let _ = spawn_blocking(clears).await;
        // One that cannot be written is no reason to begin again at once.
        let _ = fs::write(done, "");
        sleep(LOOKS).await;
    }
}

/// What an engine that was killed in the middle left: a project that it packed or got, and a copy of all talks that a new version
/// was to open.
fn left(folder: &Path) -> Vec<PathBuf> {
    let list = |at: PathBuf| fs::read_dir(at).into_iter().flatten().flatten().map(|it| it.path());
    let name = |it: &Path| it.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let packed = |it: &PathBuf| {
        let name = name(it);
        let id = name.strip_prefix('.').and_then(|it| it.strip_suffix(".bundle"));
        id.is_some_and(|it| it.len() == 32 && it.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let checked = |it: &PathBuf| {
        let number = name(it).strip_prefix("nova-check-").map(str::to_owned);
        number.is_some_and(|it| !it.is_empty() && it.chars().all(|c| c.is_ascii_digit()))
    };
    let all = list(folder.join("brought")).filter(packed).chain(list(std::env::temp_dir()).filter(checked));
    all.filter(|it| age(it).is_some_and(|it| it >= DAY)).collect()
}

/// None: it is not there, or from the future, because the clock was wrong when it was written or is now.
fn age(it: &Path) -> Option<Duration> {
    fs::symlink_metadata(it).and_then(|it| it.modified()).ok()?.elapsed().ok()
}
