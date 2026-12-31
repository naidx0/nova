//! What a turn on code can prove, read from what really ran. The tests stand here first, and what they ask for comes next.

use crate::{Body, Call, CallState, Ended, Item, Ms, Tool};
use serde::{Deserialize, Serialize};

/// So many numbers at most, the largest change first.
pub const MOST: usize = 4;
/// A number that the same command printed before the first change and after the last one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    /// The command as its agent wrote it.
    pub command: String,
    /// The words around the number: "Print a week". Empty where there are none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Both as they were printed, without their unit.
    pub before: String,
    pub after: String,
    pub unit: String,
    /// The places of both runs in the talk.
    pub runs: [u64; 2],
}

impl Measured {
    /// Both as numbers, to be drawn.
    pub fn values(&self) -> [f64; 2] {
        [&self.before, &self.after].map(|it| it.replace(',', "").parse().unwrap_or(0.0))
    }
}

pub fn largest(_: &mut Vec<Measured>) {}

pub fn is_code(_: &str) -> bool {
    false
}

pub fn is_several(_: &Call) -> bool {
    false
}

pub fn each_file(_: &Call) -> Option<Vec<(&str, Vec<&str>)>> {
    None
}

pub fn changes_code(_: &Item) -> bool {
    false
}

pub fn is_last(_: &Item, _: Option<u64>, _: &Ended) -> bool {
    false
}

pub fn measured<'a>(_: impl Iterator<Item = &'a Item>, _: &Ended) -> Vec<Measured> {
    vec![]
}

pub fn fill(_: &mut [Item]) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Changes, ItemId, ThingId, Wrote};

    fn step(n: u64, call: Call) -> Item {
        let (id, thing) = (ItemId(uuid::Uuid::from_u128(n.into())), ThingId(uuid::Uuid::nil()));
        Item { id, thing, n, rev: n, at: n as Ms * 1_000, run: None, stands: None, body: Body::Call(call) }
    }

    fn ran(n: u64, target: &str, out: &str) -> Item {
        let (target, out) = (target.into(), out.into());
        step(n, Call { tool: Tool::Run, target, out, state: CallState::Done, took: Some(400), ..Call::default() })
    }

    fn wrote(n: u64, target: &str) -> Item {
        let changes = Some(Changes { files: 1, added: 1, removed: 0 });
        step(n, Call { tool: Tool::Write, target: target.into(), changes, state: CallState::Done, ..Call::default() })
    }

    /// "Print a week 612 to 214 ms", of all that was measured.
    fn says(items: &[Item], ended: &Ended) -> Vec<String> {
        let all = measured(items.iter(), ended);
        all.iter()
            .map(|it| format!("{} {} to {} {}", it.name, it.before, it.after, it.unit).trim().to_owned())
            .collect()
    }

    /// The same command before and after a change, with these two outputs.
    fn of(before: &str, after: &str) -> Vec<String> {
        says(&[ran(1, "npm run bench", before), wrote(2, "pay.ts"), ran(3, "npm run bench", after)], &Ended::default())
    }

    #[test]
    fn a_line_that_is_the_same_but_for_one_number_is_measured() {
        for (before, after, says) in [
            ("Print a week: 612 ms", "Print a week: 214 ms", "Print a week 612 to 214 ms"),
            ("Memory:   9 MB", "Memory: 146 MB", "Memory 9 to 146 MB"),
            ("coverage 81.5%", "coverage 84%", "coverage 81.5 to 84 %"),
            ("1,204 requests/sec", "998 requests/sec", "1,204 to 998 requests/sec"),
            ("till  12 orders per second", "till  40 orders per second", "till 12 to 40 orders per second"),
            ("week of 7 days = 3.2s", "week of 7 days = 1.1s", "week of 7 days 3.2 to 1.1 s"),
            ("total   612 ns/iter", "total   600 ns/iter", "total 612 to 600 ns/iter"),
            ("90 MB/s", "120 MB/s", "90 to 120 MB/s"),
        ] {
            assert_eq!(of(before, after), [says], "{before}");
        }
    }

    #[test]
    fn what_only_looks_like_a_number_is_none() {
        for (before, after) in [
            // No unit, or a word that is none.
            ("48 lines", "52 lines"),
            ("port 8080", "port 8081"),
            ("3 server", "4 server"),
            ("5 minus", "6 minus"),
            // A version, a time of day, an address, a name, a date.
            ("node v1.2.3 ms", "node v1.2.4 ms"),
            ("at 12:45:10 s", "at 12:45:11 s"),
            ("run-12 ms", "run-13 ms"),
            ("a7f12 ms", "a7f13 ms"),
            ("out/12 s", "out/13 s"),
            ("2026-12-30 s", "2026-12-31 s"),
            ("3,2 s", "3,4 s"),
            ("1.2.3 MB", "1.2.4 MB"),
            // A part of a longer time says something else than the time.
            ("took 1 m 12 s", "took 1 m 30 s"),
            ("took 1m12s", "took 1m30s"),
            // How far it spreads is not what it is.
            ("+12 ms", "+13 ms"),
            // More than one is another.
            ("612 ms of 700 ms", "214 ms of 300 ms"),
            ("7 days 612 ms", "8 days 214 ms"),
            // Another unit, or other words.
            ("612 ms", "1 s"),
            ("Print a week: 612 ms", "Print a year: 214 ms"),
            // The same.
            ("612 ms", "612 ms"),
            // Nobody knows which is which.
            ("step 5 ms\nstep 9 ms", "step 6 ms\nstep 8 ms"),
        ] {
            assert_eq!(of(before, after), [""; 0], "{before}");
        }
    }

    /// How long Cargo built, or those that run the tests took for that, is not what the work is about.
    #[test]
    fn the_clock_of_a_tool_is_no_number_of_the_work() {
        let built =
            |s: &str, week: u8| format!("    Finished `release` profile [optimized] target(s) in {s}s\nweek {week} ms");
        assert_eq!(of(&built("41.20", 6), &built("0.31", 5)), ["week 6 to 5 ms"]);
        let tests = |s: &str| format!("ok 1\nTests:       48 passed, 48 total\nTime:        {s} s");
        let run = |n, s| {
            let mut it = ran(n, "npm test", &tests(s));
            if let Body::Call(call) = &mut it.body {
                call.result = "48 passed".into();
            }
            it
        };
        assert_eq!(says(&[run(1, "3.2"), wrote(2, "pay.ts"), run(3, "1.1")], &Ended::default()), [""; 0]);
        assert_eq!(
            of("Time: 3.2 s", "Time: 1.1 s"),
            ["Time 3.2 to 1.1 s"],
            "of a program that runs no tests it is one"
        );
    }

    #[test]
    fn the_four_largest_changes_come_first() {
        let lines = |all: [u32; 6]| {
            ["a", "b", "c", "d", "e", "f"]
                .iter()
                .zip(all)
                .map(|(name, it)| format!("{name}: {it} ms\n"))
                .collect::<String>()
        };
        let all = of(&lines([10, 10, 10, 10, 10, 10]), &lines([11, 40, 10, 5, 13, 12]));
        assert_eq!(all, ["b 10 to 40 ms", "d 10 to 5 ms", "e 10 to 13 ms", "f 10 to 12 ms"]);
    }

    #[test]
    fn only_a_run_before_the_first_change_and_one_after_the_last_count() {
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let none = Ended::default();
        assert_eq!(
            says(&[bench(1, 9), wrote(2, "a.ts"), bench(3, 5), wrote(4, "b.ts")], &none),
            [""; 0],
            "before the last"
        );
        assert_eq!(
            says(&[wrote(1, "a.ts"), bench(2, 9), wrote(3, "b.ts"), bench(4, 5)], &none),
            [""; 0],
            "after the first"
        );
        assert_eq!(says(&[bench(1, 9), bench(2, 5)], &none), [""; 0], "nothing changed");
        assert_eq!(says(&[wrote(1, "a.ts"), bench(2, 5)], &none), [""; 0], "it ran once");
        let all = [bench(1, 9), wrote(2, "a.ts"), bench(3, 7), bench(4, 5), wrote(5, "notes.md")];
        assert_eq!(says(&all, &none), ["week 9 to 5 ms"], "a file that is no code changes nothing in it");
        // Another folder is another command, and one that was cut off says nothing.
        let mut other = [bench(1, 9), wrote(2, "a.ts"), bench(3, 5)];
        if let Body::Call(call) = &mut other[2].body {
            call.at = "/shop".into();
        }
        assert_eq!(says(&other, &none), [""; 0]);
        for state in [CallState::CutOff, CallState::Failed, CallState::Running, CallState::Refused] {
            let mut all = [bench(1, 9), wrote(2, "a.ts"), bench(3, 5)];
            if let Body::Call(call) = &mut all[2].body {
                call.state = state;
            }
            assert_eq!(says(&all, &none), [""; 0], "{state:?}");
        }
    }

    /// No step says when a command wrote a file. Its folder knows when that was the last time, and nobody knows the first.
    #[test]
    fn what_a_command_wrote_counts_as_a_change_too() {
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let by = |at| Ended {
            wrote: vec![Wrote { path: "a.ts".into(), added: 1, removed: 0 }],
            changed_at: at,
            ..Ended::default()
        };
        let all = [bench(1, 9), ran(2, "sed -i s/a/b/ a.ts", ""), bench(3, 5)];
        assert_eq!(says(&all, &by(Some(2_300))), ["week 9 to 5 ms"]);
        assert_eq!(says(&all, &by(Some(4_000))), [""; 0], "it changed once more since");
        let late = [ran(1, "sed -i s/a/b/ a.ts", ""), bench(2, 9), bench(3, 5)];
        assert_eq!(says(&late, &by(Some(2_600))), [""; 0], "the first run can have been after the change");
    }

    #[test]
    fn an_end_from_before_gets_its_numbers_when_its_turn_is_here() {
        let end = |n| Item { body: Body::Ended(Ended::default()), ..step(n, Call::default()) };
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let turn = |n| [bench(n, 9), wrote(n + 1, "a.ts"), bench(n + 2, 5), end(n + 3)];
        let numbers = |all: &[Item]| {
            let of = |i: &Item| if let Body::Ended(it) = &i.body { Some(it.numbers.len()) } else { None };
            all.iter().filter_map(of).collect::<Vec<_>>()
        };
        let mut all: Vec<_> = turn(1).into_iter().chain(turn(5)).rev().collect();
        fill(&mut all);
        assert_eq!(numbers(&all), [1, 1]);
        let mut some: Vec<_> = turn(5).into_iter().chain(turn(9)).rev().collect();
        fill(&mut some);
        assert_eq!(numbers(&some), [1, 0], "of the last one nobody knows what stood before");
    }

    #[test]
    fn code_is_what_tests_can_see() {
        for path in ["src/pay.rs", "C:\\shop\\Till.TSX", "Makefile", "web/shop.css", "build.gradle", "a/Dockerfile"] {
            assert!(is_code(path), "{path}");
        }
        for path in
            ["README.md", "shop.png", "prices.csv", "report.html", "notes.txt", "LICENSE", "rs", "a.rs/notes", ""]
        {
            assert!(!is_code(path), "{path}");
        }
    }

    #[test]
    fn a_patch_of_several_files_is_read_file_by_file() {
        let patch = |target: &str, out: &str| Call {
            tool: Tool::Write,
            target: target.into(),
            out: out.into(),
            state: CallState::Done,
            ..Call::default()
        };
        let two = "@@ src/a.ts\n@@ Line 4\n-old\n+new\n@@ notes.md\n+one";
        let both = patch("2 files", two);
        assert_eq!(
            each_file(&both).unwrap(),
            [("src/a.ts", vec!["@@ Line 4", "-old", "+new"]), ("notes.md", vec!["+one"])]
        );
        assert!(each_file(&patch("3 files", two)).is_none(), "one is missing");
        assert!(each_file(&patch("2 files", &format!("{two}\n@@ And more"))).is_none());
        assert!(each_file(&patch("src/a.ts", two)).is_none());
        assert!(changes_code(&step(1, patch("2 files", two))));
        assert!(!changes_code(&step(1, patch("2 files", "@@ a.md\n+one\n@@ b.md\n+one"))));
        // It stays whole on its way, for only here stands which they were.
        let mut item = step(1, patch("2 files", &format!("{two}{}", "\n+more".repeat(60))));
        item.cut();
        assert!(matches!(&item.body, Body::Call(it) if it.cut == 0 && each_file(it).is_some()));
    }
}
