//! Making room for another version. The engine runs for days while the window is already a newer one, so that window asks
//! it to leave. It does when nothing runs any more: no turn, nothing an agent left running, no message that waits, no
//! shell, no work on files. Then nothing has to be cut off, and the window starts the version that it belongs to.

use crate::{Host, say};
use nova_link::{Ear, Line, Out};
use nova_model::{Down, MakeRoom, Stays, files};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, atomic::Ordering},
    time::{Duration, SystemTime},
};
use tokio::{sync::watch, time::sleep};

/// Only as long as somebody asks: how often it looks whether it can go.
const LOOK: Duration = Duration::from_millis(100);

/// What the windows on this computer hear then. Elsewhere it is a line that broke, as the next engine is there in a moment, and
/// nobody calls this computer away for that.
const CHANGES: &str = "Nova is finishing its update.";
/// What every window hears. One on another computer puts "there" in place of "on this computer".
const STOPPED: &str = "Nova was closed on this computer. Reopen it to continue.";

/// Which program lies there. One that was put in the place of another is another one.
type Which = (PathBuf, u64, Option<SystemTime>);

fn which(program: &Path) -> Option<Which> {
    let file = files::real(program).ok()?;
    let about = file.metadata().ok()?;
    Some((file, about.len(), about.modified().ok()))
}

/// This one, as it was when the engine began.
static ME: LazyLock<Option<Which>> = LazyLock::new(|| which(&std::env::current_exe().ok()?));

/// Has to be called before anybody can lay a newer one in its place.
pub(crate) fn begins() {
    LazyLock::force(&ME);
}

/// Whether this engine is another program than that one. A file that is not there is no reason to go.
fn is_other(program: &str) -> bool {
    ME.as_ref().zip(which(Path::new(program))).is_some_and(|(me, other)| *me != other)
}

impl crate::Core {
    /// Register before handing work to a queue. Also invalidate an in-flight inspection of idle shells.
    pub(crate) fn working(&self) -> Option<watch::Receiver<()>> {
        if self.leaves {
            return None;
        }
        self.work.send_replace(());
        Some(self.work.subscribe())
    }
}

impl Host {
    /// A window asks on a line of its own until it closes that line, or until the engine has gone.
    pub(crate) async fn asked_to_leave(self: &Arc<Self>, mut room: MakeRoom, ear: &mut Ear, line: &Line) {
        let mut said = None;
        loop {
            let now = if room.stops {
                self.stops.store(true, Ordering::Relaxed);
                self.leaves(true, None, STOPPED)
            } else if !is_other(&room.program) {
                Stays::Same
            } else {
                // Agents that only wait for the next message go now, and not after minutes.
                self.wanted.send_replace(true);
                let idle = if std::mem::take(&mut room.idle) && !room.now { self.idle().await } else { None };
                self.leaves(room.now || self.newest.hurries(), idle, CHANGES)
            };
            if matches!(now, Stays::Same | Stays::Leaves) {
                line.end(Out::words(&now).ok());
                return std::future::pending().await;
            }
            if said.replace(now) != Some(now) {
                say(line, &now);
            }
            tokio::select! {
                next = ear.next() => match next {
                    Ok(next) => room = next,
                    Err(_) => return,
                },
                () = sleep(LOOK) => {}
            }
        }
    }

    /// The process list can take seconds. Never lock the engine during that call.
    async fn idle(&self) -> Option<(watch::Receiver<()>, usize)> {
        let scan = {
            let core = self.core();
            if core.work.receiver_count() != 0 || !self.terminals.plain() {
                return None;
            }
            core.work.subscribe()
        };
        let shells = tokio::task::spawn_blocking(|| nova_terminal::pty::shells(std::process::id())).await.ok()??;
        shells.iter().all(|it| it.runs.is_none()).then_some((scan, shells.len()))
    }

    /// Goes when nothing runs, or `now` whatever runs. Otherwise how many threads and terminals still do.
    fn leaves(&self, now: bool, idle: Option<(watch::Receiver<()>, usize)>, words: &str) -> Stays {
        let mut core = self.core();
        // Both locks until it is said: what comes after that finds the engine gone, and is asked again of the next one.
        let doing = crate::lock(&self.changes.doing);
        let idle = idle.and_then(|(scan, seen)| matches!(scan.has_changed(), Ok(false)).then_some(seen));
        // Count the queue first. A terminal can leave it as soon as its shell is counted.
        let threads = core.workers.len() + doing.len() + core.work.receiver_count();
        let terminals = self.terminals.alive.receiver_count();
        if !now && threads + terminals > 0 && (threads > 0 || idle != Some(terminals)) {
            return Stays::Until { threads: threads as u32, terminals: terminals as u32 };
        }
        if core.store.save_words().is_err() && !now {
            return Stays::Until { threads: 1, terminals: 0 };
        }
        core.leaves = true;
        // So an older one that comes after it has nothing to put in at its start: see `words_wait_over`.
        core.indexes(1);
        // What is cut off with it stays so.
        crate::there::wanted(&self.folder);
        self.newest.leaves();
        for window in core.windows.values() {
            let hears = words != CHANGES || window.guest.is_none() && window.device.is_none();
            window.line.end(hears.then(|| Out::words(&Down::Bye { words: words.into() }).ok()).flatten());
        }
        self.left.notify_one();
        Stays::Leaves
    }
}
