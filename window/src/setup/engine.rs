//! The engine goes on running when the window is a new version already, because agents work in it. Here the window asks
//! it to make room, says what it waits for, and lets the person decide not to wait. See `nova_host`, `leave`. Nothing here
//! knows any kit.

use std::path::Path;
use std::time::Duration;

use nova_link::{Local, Out, Road};
use nova_model::{MakeRoom, Stays};
use nova_terminal::pty::shells;
use tokio::sync::Notify;
use tokio::time::{Instant, sleep};

/// What is over sooner than this is not worth a word.
const WORTH: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_millis(500);
/// Nobody runs here meanwhile, so it is short.
const SOON: Duration = Duration::from_millis(20);
/// How often it looks what runs in the terminals.
const LOOK: Duration = Duration::from_secs(1);

/// What an engine of another version waits for.
#[derive(Clone, Default, PartialEq)]
pub struct Runs {
    pub threads: u32,
    /// What runs in its terminals, by name. A shell in which nothing runs is not waited for.
    pub programs: Vec<String>,
}

impl Runs {
    /// `sessions`: the names of those that work.
    pub fn words(&self, sessions: Vec<String>) -> String {
        let nameless = |n| vec![if n == 1 { "1 session".into() } else { format!("{n} sessions") }];
        let threads = self.threads as usize;
        let mut all = if sessions.len() == threads {
            sessions
        } else if threads == 0 {
            vec![]
        } else {
            nameless(threads)
        };
        all.extend(self.programs.iter().cloned());
        let more = all.len().saturating_sub(2);
        let last = if more > 1 {
            all.truncate(2);
            format!("{more} more")
        } else {
            all.pop().unwrap_or_default()
        };
        if all.is_empty() {
            format!("The update is waiting for {last}")
        } else {
            format!("The update is waiting for {} and {last}", all.join(", "))
        }
    }
}

/// What runs in the terminals of the engine, or nothing when it can go: then the next one opens each where it was. An
/// engine of before does not tell the two apart, so this looks from outside.
async fn programs(road: &Local, folder: &Path, terminals: u32) -> Option<Vec<String>> {
    let shells = match road.host().await {
        Some(engine) => shells(engine).unwrap_or_default(),
        None => vec![],
    };
    if shells.len() >= terminals as usize && shells.iter().all(|it| it.runs.is_none()) {
        nova_host::keep_places(folder, shells.into_iter().filter_map(|it| it.folder).collect());
        return None;
    }
    let mut all: Vec<_> = shells.into_iter().filter_map(|it| it.runs).collect();
    if all.is_empty() {
        all.push("a terminal".into());
    }
    Some(all)
}

/// Until the engine that runs in this folder is the program that belongs to this window. `now`: the person does not want to
/// wait.
pub fn change(folder: &Path, program: &Path, now: &Notify, show: impl Fn(Option<Runs>)) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    runtime.block_on(async {
        while !talk(folder, program, now, &show).await {
            show(None);
            sleep(AGAIN).await;
        }
        show(None);
    });
}

/// Until the engine that runs in this folder has made room for `program`, however long its work takes. Nobody sits here, so
/// nobody is shown anything. False once a window is `open`: that one starts its own engine again, and changes it itself.
pub fn leaves(folder: &Path, program: &Path, open: impl Fn() -> bool) -> bool {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return false };
    runtime.block_on(async {
        let Ok(road) = Local::of(folder) else { return false };
        let nobody = Notify::new();
        loop {
            if open() {
                return false;
            }
            if road.dial().await.is_err() {
                return true;
            }
            let opens = async {
                while !open() {
                    sleep(AGAIN).await;
                }
            };
            tokio::select! {
                same = talk(folder, program, &nobody, &|_| ()) => if same { return true },
                () = opens => return false,
            }
            sleep(SOON).await;
        }
    })
}

/// One line to the engine. True when nothing has to change any more.
async fn talk(folder: &Path, program: &Path, sure: &Notify, show: &impl Fn(Option<Runs>)) -> bool {
    let Ok(road) = Local::of(folder) else { return true };
    let Ok(stream) = road.dial().await else { return false };
    let (mut ear, line, send) = nova_link::open(stream);
    let ask = |now, idle| {
        let it = MakeRoom { program: program.display().to_string(), now, idle, stops: false };
        Out::words(&it).into_iter().for_each(|out| line.send(out));
    };
    let hear = async {
        ask(false, false);
        let worth = Instant::now() + WORTH;
        let (mut stays, mut looks) = (None, tokio::time::interval(LOOK));
        loop {
            tokio::select! {
                // One that does not know the question ends the line.
                heard = ear.next() => match heard {
                    Ok(Stays::Same) => return true,
                    Ok(Stays::Leaves) | Err(_) => return false,
                    Ok(Stays::Until { threads, terminals }) => stays = Some((threads, terminals)),
                },
                () = sure.notified() => { ask(true, false); continue; }
                _ = looks.tick() => {}
            }
            let Some((threads, terminals)) = stays else { continue };
            let programs = if terminals == 0 { Some(vec![]) } else { programs(&road, folder, terminals).await };
            let programs = programs.unwrap_or_else(|| {
                if threads != 0 {
                    return vec![];
                }
                ask(false, true);
                vec!["a terminal".into()]
            });
            if Instant::now() >= worth {
                show(Some(Runs { threads, programs }));
            }
        }
    };
    tokio::select! {
        done = hear => done,
        _ = send => false,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use nova_link::Door;
    use nova_terminal::pty;
    use tokio::time::timeout;

    fn shell(command: &str, folder: &Path) -> pty::Pty {
        let shell = pty::Shell::of(Some(command), Some(folder.into()));
        pty::start(&shell, nova_model::terminal::Size { cols: 80, rows: 24 }).expect("start the test shell")
    }

    fn stop(mut it: pty::Pty) {
        it.hold.kill();
        // On macOS the shell may wait for its last output to be read before it can exit.
        let _ = std::io::copy(&mut it.output, &mut std::io::sink());
        it.wait.done();
    }

    #[tokio::test]
    async fn one_idle_shell_cannot_speak_for_a_second_busy_one() {
        let data = tempfile::tempdir().unwrap();
        let road = Local::of(data.path()).unwrap();
        let _door = road.listen().unwrap();
        let idle = shell("/bin/sh -i", data.path());
        let busy = shell("/bin/sh -c 'read word'", data.path());
        let seen = programs(&road, data.path(), 1).await;
        for it in [idle, busy] {
            stop(it);
        }
        assert!(seen.is_some_and(|it| !it.is_empty()), "the window treated both as idle");
    }

    #[tokio::test]
    async fn only_a_press_asks_the_engine_to_finish_now() {
        let data = tempfile::tempdir().unwrap();
        let mut door = Local::of(data.path()).unwrap().listen().unwrap();
        let idle = shell("/bin/sh -i", data.path());
        let press = Notify::new();
        let engine = async {
            let (mut ear, line, send) = nova_link::open(door.next().await.unwrap());
            tokio::spawn(send);
            assert!(!ear.next::<MakeRoom>().await.unwrap().now);
            line.send(Out::words(&Stays::Until { threads: 0, terminals: 1 }).unwrap());
            let request = ear.next::<serde_json::Value>().await.unwrap();
            assert_eq!(request["now"], false, "the snapshot forced the engine to exit");
            assert_eq!(request["idle"], true);
            press.notify_one();
            while !ear.next::<MakeRoom>().await.unwrap().now {}
            line.end(Out::words(&Stays::Same).ok());
            std::future::pending::<()>().await
        };
        let result = timeout(Duration::from_secs(10), async {
            tokio::select! {
                ok = talk(data.path(), data.path(), &press, &|_| {}) => ok,
                () = engine => false,
            }
        })
        .await;
        stop(idle);
        assert!(result.unwrap());
    }
}
