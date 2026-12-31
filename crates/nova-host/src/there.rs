//! Until when an engine was there. What was cut off with it goes on by itself, but only when the next one comes soon: after a
//! night without power nobody wants to find their agents at work. And never when the person wanted that end.

use crate::{Core, Host, commands};
use nova_store::Keep;
use std::{
    fs::{self, File},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::time::sleep;

/// It says so by when it was changed. A clean end takes it away.
const FILE: &str = "alive";
const SOON: Duration = Duration::from_secs(60 * 60);

/// How the engine before this one ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// The person wanted it, or nobody knows: an engine from before 31 December 2026 did not say.
    Wanted,
    LongAgo,
    JustNow,
}

pub(crate) fn before(folder: &Path) -> End {
    let Ok(last) = fs::metadata(folder.join(FILE)).and_then(|it| it.modified()) else { return End::Wanted };
    // The clock may have been put back meanwhile.
    let since = SystemTime::now().duration_since(last).unwrap_or_else(|it| it.duration());
    if since < SOON { End::JustNow } else { End::LongAgo }
}

/// On a full disk it stays as it is, and what is cut off then rests.
pub(crate) fn says(folder: &Path) {
    let file = File::options().create(true).truncate(false).write(true).open(folder.join(FILE));
    _ = file.and_then(|it| it.set_modified(SystemTime::now()));
}

pub(crate) fn wanted(folder: &Path) {
    _ = fs::remove_file(folder.join(FILE));
}

/// Once a minute while somebody works, or waits for something that ends with this engine. Else nobody asks, and it is not
/// written.
pub(crate) async fn keep(host: Arc<Host>) {
    let begins = host.core().works.begins.clone();
    loop {
        let works = {
            let mut core = host.core();
            // Under the lock: a clean end takes the file away under it, too.
            !core.leaves && {
                let works = !core.works.all.is_empty() || waits(&mut core);
                if works {
                    says(&host.folder);
                }
                works
            }
        };
        if works { sleep(host.limits.tick * 2).await } else { begins.notified().await }
    }
}

/// Nobody is at work, and something runs behind a turn that is over. What cannot be read is no reason to wake anybody later.
fn waits(core: &mut Core) -> bool {
    core.store.write(Keep::Soon, |w| commands::waits(w)).is_ok_and(|it| it.0)
}
