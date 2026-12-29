//! One program is started at a time.
//!
//! A Mac makes a pipe in one step and says in a second one that no other program may have it. Whatever is started between
//! the two holds the pipe for as long as it runs. So who read what `git` said waited until an agent had ended.

use std::{
    io,
    process::{Command, ExitStatus, Output, Stdio},
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Since when somebody starts a program.
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
static FREE: Condvar = Condvar::new();
/// A start takes a millisecond. One that takes so long hangs, say on a disk of the network, and holds up nobody else.
const MOST: Duration = Duration::from_secs(2);

fn since() -> MutexGuard<'static, Option<Instant>> {
    SINCE.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Mine;

impl Mine {
    /// Nothing when the one before hangs. Then the others go past it.
    fn comes() -> Option<Self> {
        let mut now = since();
        while let Some(began) = *now {
            let left = MOST.checked_sub(began.elapsed()).filter(|it| !it.is_zero())?;
            now = FREE.wait_timeout(now, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        *now = Some(Instant::now());
        Some(Self)
    }
}

impl Drop for Mine {
    fn drop(&mut self) {
        *since() = None;
        FREE.notify_one();
    }
}

/// Makes pipes and starts a program with them. No other program is started meanwhile. Nobody waits for the program in here.
pub fn alone<T>(starts: impl FnOnce() -> T) -> T {
    let _mine = Mine::comes();
    starts()
}

/// Runs to its end, and gives what it said.
pub fn output(command: &mut Command) -> io::Result<Output> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    alone(|| command.spawn())?.wait_with_output()
}

/// Runs to its end, and gives how it ended.
pub fn status(command: &mut Command) -> io::Result<ExitStatus> {
    alone(|| command.spawn())?.wait()
}

/// The lines before the tests that start a program by themselves.
#[cfg(test)]
fn by_itself(code: &str) -> Vec<&str> {
    let code = code.split("#[cfg(test)]\nmod tests {").next().unwrap_or_default();
    let code = code.split("#[test]").next().unwrap_or_default();
    // An answer from the web has a status too.
    let runs = code.contains("Command::new");
    let starts =
        |line: &&str| line.contains(".spawn()") || line.contains(".output()") || runs && line.contains(".status()");
    code.lines().map(str::trim).filter(starts).filter(|it| !it.contains("alone(") && !it.starts_with("//")).collect()
}

#[test]
fn nova_starts_one_program_at_a_time() {
    assert_eq!(
        by_itself("let a = it.spawn()?;\nalone(|| it.spawn());\n#[test]\nx.output();"),
        ["let a = it.spawn()?;"]
    );
    let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let mut folders: Vec<_> = std::fs::read_dir(native.join("crates")).unwrap().map(|it| it.unwrap().path()).collect();
    // The play is a test of its own.
    folders.retain(|it| !it.ends_with("nova-play") && it.join("src").is_dir());
    folders.iter_mut().for_each(|it| it.push("src"));
    folders.push(native.join("window/src"));
    let (mut seen, mut found) = (0, vec![]);
    while let Some(folder) = folders.pop() {
        for it in std::fs::read_dir(folder).unwrap() {
            let path = it.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|it| it == "rs")
                && !path.to_string_lossy().ends_with("tests.rs")
                && !path.components().any(|it| it.as_os_str() == "tests")
                && !path.ends_with("alone.rs")
            {
                seen += 1;
                let code = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                found.extend(by_itself(&code).iter().map(|line| format!("{}: {line}", path.display())));
            }
        }
    }
    assert!(seen > 300, "it looked at {seen}");
    assert!(found.is_empty(), "start it with `nova_first::alone` `output` or `status`:\n{}", found.join("\n"));
}

#[test]
fn two_starts_are_never_at_once_and_one_that_hangs_holds_up_nobody() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc,
    };
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                alone(|| {
                    most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    now.fetch_sub(1, SeqCst);
                });
            });
        }
    });
    assert_eq!(most.into_inner(), 1);
    let ((begins, begun), (ends, end)) = (mpsc::channel(), mpsc::channel::<()>());
    let hangs = std::thread::spawn(move || {
        alone(|| {
            begins.send(()).unwrap();
            end.recv().unwrap();
        });
    });
    begun.recv().unwrap();
    // Both go past it, and it still hangs.
    assert_eq!((alone(|| 1), alone(|| 2)), (1, 2));
    ends.send(()).unwrap();
    hangs.join().unwrap();
    assert!(since().is_none(), "and the next one is alone again");
}
