//! Two-phase steps (system design slice 7): an outside action is written down before it is done and again with its
//! result, both under a key made from what it is. A turn that ends on its own clears its thread's steps; a turn cut
//! in the middle leaves them, so the next turn that asks for the same action gets the stored result, or is held
//! when nobody knows how the action ended. It is never done a second time unasked.
use crate::store::Store;
use rusqlite::{OptionalExtension, Result};

/// The key of one outside action: the same parts give the same key in every turn.
pub fn key(parts: &[&str]) -> String {
    crate::proof::sha256_hex(parts.join("\n").as_bytes())
}

impl Store {
    /// What another turn of `thread_id` left for `key`: `Some(Some(result))` when it finished, `Some(None)` when it
    /// began and no end was stored.
    pub fn step_left(
        &self,
        thread_id: i64,
        key: &str,
        run: &str,
    ) -> Result<Option<Option<String>>> {
        let q = "SELECT result FROM run_steps WHERE thread_id=?1 AND key=?2 AND run_id<>?3";
        (self.conn)
            .query_row(q, (thread_id, key, run), |r| r.get(0))
            .optional()
    }

    /// Before the action: this turn's intent, over anything an earlier turn left for the key.
    pub fn step_begin(&self, thread_id: i64, key: &str, run: &str) -> Result<()> {
        let q = "INSERT OR REPLACE INTO run_steps(thread_id,key,run_id,at) VALUES(?1,?2,?3,?4)";
        (self.conn)
            .execute(q, (thread_id, key, run, crate::store::now()))
            .map(|_| ())
    }

    /// After the action: its result, on the intent this turn wrote.
    pub fn step_done(&self, thread_id: i64, key: &str, run: &str, result: &str) -> Result<()> {
        let q = "UPDATE run_steps SET result=?4 WHERE thread_id=?1 AND key=?2 AND run_id=?3";
        (self.conn)
            .execute(q, (thread_id, key, run, result))
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{AgentEvent, ExitTermination};

    fn exit(code: Option<i32>, termination: Option<ExitTermination>) -> AgentEvent {
        AgentEvent::Exit {
            code,
            duration_ms: 1,
            stderr_tail: String::new(),
            termination,
        }
    }

    #[test]
    fn a_step_is_left_for_the_next_turn_only_by_a_turn_that_did_not_finish() {
        let s = Store::memory_db().unwrap();
        let (t, other) = (
            s.create_thread("a", "claude", None).unwrap(),
            s.create_thread("b", "claude", None).unwrap(),
        );
        let k = key(&["c-linear", "create_issue", r#"{"title":"x"}"#]);
        assert_ne!(k, key(&["c-linear", "create_issue", r#"{"title":"y"}"#]));
        assert_eq!(s.step_left(t, &k, "run-1").unwrap(), None);
        s.step_begin(t, &k, "run-1").unwrap();
        // Its own turn sees nothing left; the next turn sees a step whose end nobody stored, in this thread alone.
        assert_eq!(s.step_left(t, &k, "run-1").unwrap(), None);
        assert_eq!(s.step_left(t, &k, "run-2").unwrap(), Some(None));
        assert_eq!(s.step_left(other, &k, "run-2").unwrap(), None);
        // A result is stored on this turn's intent only.
        s.step_done(t, &k, "run-2", "not mine").unwrap();
        assert_eq!(s.step_left(t, &k, "run-2").unwrap(), Some(None));
        s.step_done(t, &k, "run-1", "made 7").unwrap();
        assert_eq!(
            s.step_left(t, &k, "run-2").unwrap(),
            Some(Some("made 7".into()))
        );
        // A stopped or failed turn keeps its steps; one that finished clears them.
        for cut in [
            exit(None, Some(ExitTermination::Stopped)),
            exit(Some(1), None),
        ] {
            s.record_event(t, "claude", "2026-11-19", &cut).unwrap();
            assert!(s.step_left(t, &k, "run-2").unwrap().is_some(), "{cut:?}");
        }
        s.record_event(t, "claude", "2026-11-19", &exit(Some(0), None))
            .unwrap();
        assert_eq!(s.step_left(t, &k, "run-2").unwrap(), None);
    }

    /// The actions of the kill suite's job.
    const JOB: usize = 2_000;

    /// The child's two gaps, as it names them on its stdout: after the intent is stored, and after the action is done.
    const GAPS: [&str; 2] = ["intent", "acted"];

    /// The child half of the kill suite: one life of the job. Each action is one line added to `world`, taken as a
    /// two-phase step. A step an earlier life finished is skipped; one it began with no end stored is checked
    /// against the world and never done blindly; only a step nobody began is done unchecked.
    ///
    /// In each gap it says where it is (`intent 7`, `acted 7`) and waits for the parent's line before it goes on, so
    /// the parent's SIGKILL lands in the gap it picked however loaded the machine is. Flaky before (Nov 24, red on the
    /// gate runner under load, green alone): the kills were timed (a 100 us sleep in each gap, a kill up to 4 ms
    /// after the life began), so on a busy machine a life could be killed before it took any step, and the
    /// both-gaps check or the "not done yet" check failed by chance. `SEQ_STEP_KILL_FREE` (the last life) runs
    /// without waiting. Outside the kill suite (no SEQ_STEP_KILL_DIR) it returns at once.
    #[test]
    fn kill_child_job() {
        use std::io::{BufRead, Write};
        let (Ok(dir), Ok(run)) = (
            std::env::var("SEQ_STEP_KILL_DIR"),
            std::env::var("SEQ_STEP_KILL_RUN"),
        ) else {
            return;
        };
        let free = std::env::var_os("SEQ_STEP_KILL_FREE").is_some();
        let dir = std::path::Path::new(&dir);
        let s = Store::open(dir.join("s.db")).unwrap();
        let open = |name: &str| {
            let mut o = std::fs::OpenOptions::new();
            o.create(true).append(true).open(dir.join(name)).unwrap()
        };
        // Each line is one write: a kill never leaves half of one.
        let (mut world, mut checked) = (open("world"), open("checked"));
        let before = std::fs::read_to_string(dir.join("world")).unwrap();
        let before: std::collections::HashSet<&str> = before.lines().collect();
        let mut parent = std::io::stdin().lock();
        let mut gap = |name: &str, i: usize| {
            if free {
                return;
            }
            println!("{name} {i}");
            let mut go = String::new();
            parent.read_line(&mut go).unwrap();
        };
        for i in 0..JOB {
            let (k, line) = (key(&["job", &i.to_string()]), format!("action {i}"));
            let left = s.step_left(1, &k, &run).unwrap();
            if matches!(left, Some(Some(_))) {
                continue;
            }
            let had = left.is_some() && before.contains(line.as_str());
            if left.is_some() {
                checked.write_all(format!("{had}\n").as_bytes()).unwrap();
            }
            s.step_begin(1, &k, &run).unwrap();
            gap(GAPS[0], i);
            if !had {
                world.write_all(format!("{line}\n").as_bytes()).unwrap();
            }
            gap(GAPS[1], i);
            s.step_done(1, &k, &run, "ok").unwrap();
        }
        println!("done");
    }

    /// System design slice 7's gate: a job of outside actions is killed 100 times while it works (SIGKILL of the
    /// process, each time in a new turn), and when it finishes every action was done exactly once. The kills take
    /// turns: one parked after an intent with nothing done, one parked after the action with no end stored, and one
    /// let go after an action, wherever the next step got to (storing that end, or the next intent).
    #[test]
    fn a_job_killed_100_times_finishes_with_every_action_done_once() {
        use std::io::{BufRead, Write};
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("s.db")).unwrap();
        assert_eq!(s.create_thread("job", "claude", None).unwrap(), 1);
        drop(s);
        let life = |n: usize, free: bool| {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            crate::process::hide_console(&mut cmd);
            let test = "steps::tests::kill_child_job";
            cmd.args(["--exact", test, "--nocapture", "--test-threads=1"])
                .env("SEQ_STEP_KILL_DIR", dir.path())
                .env("SEQ_STEP_KILL_RUN", format!("run-{n}"))
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null());
            if free {
                cmd.env("SEQ_STEP_KILL_FREE", "1");
            }
            cmd.spawn().unwrap()
        };
        let (mut kills, mut seed) = (0usize, 0x9e37_79b9_u32);
        for n in 0.. {
            if kills == 100 {
                let ended = life(n, true).wait_with_output().unwrap();
                assert!(ended.status.success(), "the last life finishes the job");
                break;
            }
            // Which gap this life dies in (or none: it runs free), and how many of that gap it passes first.
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (kind, pass) = (n % 3, (seed >> 24) as usize % 8);
            let mut child = life(n, false);
            let mut to = child.stdin.take().unwrap();
            // The test harness prints the test's name first, on the same line as the child's first.
            let mut out = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
            let mut seen = 0;
            loop {
                let line = out.next().expect("the child says where it is").unwrap();
                assert!(!line.ends_with("done"), "the job ended after {kills} kills");
                let Some(at) = GAPS.iter().position(|g| line.contains(&format!("{g} "))) else {
                    continue;
                };
                // A free kill passes the action's gap and lands wherever the next step got to.
                if at == kind.min(1) {
                    if seen == pass {
                        if kind == 2 {
                            writeln!(to, "go").unwrap();
                        }
                        break;
                    }
                    seen += 1;
                }
                writeln!(to, "go").unwrap();
            }
            child.kill().unwrap();
            child.wait().unwrap();
            kills += 1;
        }
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        let world = read("world");
        let want: Vec<String> = (0..JOB).map(|i| format!("action {i}")).collect();
        let times = |line: &str| world.lines().filter(|l| *l == line).count();
        let wrong: Vec<_> = want.iter().filter(|w| times(w) != 1).collect();
        let odd: Vec<_> = world
            .lines()
            .filter(|l| !want.iter().any(|w| w == l))
            .collect();
        assert!(
            wrong.is_empty() && odd.is_empty(),
            "not once: {wrong:?}, not an action: {odd:?}"
        );
        // The kills did land in both gaps: after the intent with nothing done yet, and after the action with no end.
        let checked = read("checked");
        let count = |had: &str| checked.lines().filter(|l| *l == had).count();
        assert!(count("true") > 0 && count("false") > 0, "{checked}");
    }
}
