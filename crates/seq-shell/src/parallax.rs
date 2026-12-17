//! Trusted local probes only. A fresh working directory is not an OS sandbox.
use crate::Api;
use sequence_core::{
    parallax::{self, Brief, Capture, Regression, Spec},
    process::{hide_console, run_bounded},
    witness::{Choice, Preserve, Probe, State, When, WithinMs, Witness},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

fn normalize(bytes: &[u8], root: &Path) -> String {
    let root = root.to_string_lossy();
    let text = String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace(root.as_ref(), "<tmp>");
    #[cfg(windows)]
    let text = text.replace(root.trim_start_matches(r"\\?\"), "<tmp>");
    volatile(&text)
}

/// `text` with each process id, UUID and time of day (a date and zone with it) as `<volatile>`: the spans the pattern
/// [`VOLATILE`] matches, found without a regex engine in the app (a test holds the two equal).
fn volatile(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut chars = text.char_indices();
    while let Some((i, _)) = chars.next() {
        if i < copied || word_before(text, i) {
            continue;
        }
        if let Some(end) = pid(text, i)
            .or_else(|| uuid(text, i))
            .or_else(|| time(text, i))
        {
            out.push_str(&text[copied..i]);
            out.push_str("<volatile>");
            copied = end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The pattern [`volatile`] matches, Unicode digits and word boundaries included.
#[cfg(test)]
const VOLATILE: &str = r"(?i)\b(?:pid[ :=#]+\d+|[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}|(?:\d{4}-\d\d-\d\d[T ])?\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)?)\b";

/// A character of a word, as `\w` has it: alphabetic, a mark, a decimal digit, a connector or a joiner.
fn word(c: char) -> bool {
    use icu_properties::props::{
        Alphabetic, GeneralCategory as Gc, GeneralCategoryGroup, JoinControl,
    };
    use icu_properties::{CodePointMapData, CodePointSetData};
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    let gc = CodePointMapData::<Gc>::new().get(c);
    matches!(gc, Gc::DecimalNumber | Gc::ConnectorPunctuation)
        || GeneralCategoryGroup::Mark.contains(gc)
        || CodePointSetData::new::<Alphabetic>().contains(c)
        || CodePointSetData::new::<JoinControl>().contains(c)
}
/// A decimal digit of any script, as `\d` has it.
fn digit(c: char) -> bool {
    use icu_properties::{props::GeneralCategory as Gc, CodePointMapData};
    c.is_ascii_digit()
        || (!c.is_ascii() && CodePointMapData::<Gc>::new().get(c) == Gc::DecimalNumber)
}
fn word_before(t: &str, i: usize) -> bool {
    t[..i].chars().next_back().is_some_and(word)
}
fn word_at(t: &str, i: usize) -> bool {
    t[i..].chars().next().is_some_and(word)
}
/// The end of one character at `i` that `f` takes.
fn one(t: &str, i: usize, f: impl Fn(char) -> bool) -> Option<usize> {
    let c = t[i..].chars().next().filter(|c| f(*c))?;
    Some(i + c.len_utf8())
}
/// The end of `n` characters from `i` that `f` takes.
fn many(t: &str, i: usize, n: usize, f: impl Fn(char) -> bool) -> Option<usize> {
    (0..n).try_fold(i, |j, _| one(t, j, &f))
}
/// The end of the longest run, of one or more, of characters from `i` that `f` takes.
fn run(t: &str, i: usize, f: impl Fn(char) -> bool) -> Option<usize> {
    let mut end = one(t, i, &f)?;
    while let Some(next) = one(t, end, &f) {
        end = next;
    }
    Some(end)
}
/// The end of a match at `i` that a word boundary follows.
fn bounded(t: &str, end: usize) -> Option<usize> {
    (!word_at(t, end)).then_some(end)
}
/// `pid[ :=#]+\d+\b`, any case. A shorter run of either never ends at a boundary.
fn pid(t: &str, i: usize) -> Option<usize> {
    let after = i + 3;
    if !t.get(i..after)?.eq_ignore_ascii_case("pid") {
        return None;
    }
    let digits = run(t, after, |c| matches!(c, ' ' | ':' | '=' | '#'))?;
    bounded(t, run(t, digits, digit)?)
}
/// `[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b`, any case.
fn uuid(t: &str, i: usize) -> Option<usize> {
    let hex = |c: char| c.is_ascii_hexdigit();
    let dash = |c: char| c == '-';
    let mut end = many(t, i, 8, hex)?;
    for _ in 0..3 {
        end = many(t, one(t, end, dash)?, 4, hex)?;
    }
    bounded(t, many(t, one(t, end, dash)?, 12, hex)?)
}
/// `(?:\d{4}-\d\d-\d\d[T ])?\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)?\b`, any case, trying each optional part with it
/// first and then without, as the pattern does. A fraction cut short ends before a digit, never at a boundary.
fn time(t: &str, i: usize) -> Option<usize> {
    let digits = |j: usize, n: usize| many(t, j, n, digit);
    let is = |j: usize, f: fn(char) -> bool| one(t, j, f);
    let date = digits(i, 4)
        .and_then(|j| is(j, |c| c == '-'))
        .and_then(|j| digits(j, 2))
        .and_then(|j| is(j, |c| c == '-'))
        .and_then(|j| digits(j, 2))
        .and_then(|j| is(j, |c| matches!(c, 'T' | 't' | ' ')));
    for start in date.into_iter().chain([i]) {
        let Some(seconds) = digits(start, 2)
            .and_then(|j| is(j, |c| c == ':'))
            .and_then(|j| digits(j, 2))
            .and_then(|j| is(j, |c| c == ':'))
            .and_then(|j| digits(j, 2))
        else {
            continue;
        };
        let fraction = is(seconds, |c| c == '.').and_then(|j| run(t, j, digit));
        for part in fraction.into_iter().chain([seconds]) {
            let zone = is(part, |c| matches!(c, 'Z' | 'z')).or_else(|| {
                is(part, |c| matches!(c, '+' | '-'))
                    .and_then(|j| digits(j, 2))
                    .and_then(|j| is(j, |c| c == ':'))
                    .and_then(|j| digits(j, 2))
            });
            if let Some(end) = zone
                .into_iter()
                .chain([part])
                .find_map(|end| bounded(t, end))
            {
                return Some(end);
            }
        }
    }
    None
}

pub fn capture(spec: &Spec) -> io::Result<Capture> {
    let Some((program, args)) = spec.argv.split_first() else {
        return Err(io::Error::other("missing command"));
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    for (name, content) in &spec.files {
        let path = Path::new(name);
        if name.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(io::Error::other("expected relative file path"));
        }
        let target = root.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::File::create_new(target)?.write_all(content.as_bytes())?;
    }
    let mut command = Command::new(program);
    hide_console(&mut command);
    command.args(args).current_dir(&root).env_clear();
    #[cfg(windows)]
    for key in ["SystemRoot", "WINDIR", "SYSTEMDRIVE", "ComSpec"] {
        if let Some(val) = std::env::var_os(key) {
            command.env(key, val);
        }
    }
    command
        .envs(&spec.env)
        .env("PARALLAX_CONFIG", crate::json_to_string(&spec.config)?)
        .env("TMPDIR", &root)
        .env("TMP", &root)
        .env("TEMP", &root);
    let start = Instant::now();
    let out = run_bounded(command, Duration::from_secs(10), 64 * 1024)?;
    Ok(Capture {
        code: if out.truncated || out.timed_out {
            None
        } else {
            out.code
        },
        elapsed_ms: start.elapsed().as_millis(),
        stdout: normalize(&out.stdout, &root),
        stderr: normalize(&out.stderr, &root),
    })
}

pub fn investigate(working: &Spec, broken: &Spec, budget: usize) -> io::Result<Brief> {
    parallax::isolate(working, broken, budget, capture)
}

pub fn replay(probe: &Regression) -> io::Result<bool> {
    Ok(capture(&probe.spec)?.code == Some(probe.expected_code))
}

pub fn investigate_git(
    repo: &Path,
    working_rev: &str,
    broken_rev: &str,
    check_argv: &[String],
    budget: usize,
) -> io::Result<Brief> {
    let (working, broken) = parallax::git_specs(repo, working_rev, broken_rev, check_argv)?;
    investigate(&working, &broken, budget)
}

impl Api {
    pub fn parallax_investigate(working: &Spec, broken: &Spec, budget: usize) -> io::Result<Brief> {
        investigate(working, broken, budget.min(512))
    }

    pub fn parallax_investigate_git(
        repo: &Path,
        working_rev: &str,
        broken_rev: &str,
        check_argv: &[String],
        budget: usize,
    ) -> io::Result<Brief> {
        investigate_git(repo, working_rev, broken_rev, check_argv, budget.min(512))
    }

    pub fn parallax_replay(probe: &Regression) -> io::Result<bool> {
        replay(probe)
    }

    /// A finite table of (rank, input, left output, right output) crosses the JSON boundary.
    pub fn witness_distinguish<I, O: PartialEq>(
        cases: impl IntoIterator<Item = (u64, I, O, O)>,
    ) -> Option<Witness<I, O>> {
        crate::witness::distinguish_ranked(cases)
    }

    pub fn witness_choose<I, O>(
        witness: Witness<I, O>,
        choice: Choice,
        when: When,
        preserve: Preserve,
        within_ms: WithinMs,
    ) -> Probe<I, O> {
        witness.choose(choice, when, preserve, within_ms)
    }

    pub fn witness_verify<I, O: PartialEq>(
        probe: &Probe<I, O>,
        out: &O,
        before: &State,
        after: &State,
        elapsed_ms: u128,
    ) -> bool {
        probe.accepts(out, before, after, elapsed_ms)
    }
}

/// JSON requests shared by local script and UI callers. Only accept trusted commands.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Request {
    Compare {
        working: Spec,
        broken: Spec,
        budget: usize,
    },
    Git {
        repo: PathBuf,
        working_rev: String,
        broken_rev: String,
        check_argv: Vec<String>,
        budget: usize,
    },
    Replay(Regression),
    Distinguish {
        cases: Vec<(u64, Value, Value, Value)>,
    },
    Choose {
        witness: Witness<Value, Value>,
        choice: Choice,
        when: When,
        preserve: Preserve,
        within_ms: WithinMs,
    },
    Verify {
        probe: Probe<Value, Value>,
        out: Value,
        before: State,
        after: State,
        elapsed_ms: u64,
    },
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Reply {
    Brief(Box<Brief>),
    Witness(Option<Witness<Value, Value>>),
    Probe(Probe<Value, Value>),
    Passed(bool),
}

impl Request {
    /// Never let the untagged script format select a different operation across IPC.
    pub fn named(method: &str, params: Value) -> Result<Self, String> {
        let request: Self =
            serde_json::from_value(params).map_err(|_| "Invalid research arguments".to_string())?;
        let name = match &request {
            Self::Compare { .. } => "parallax_investigate",
            Self::Git { .. } => "parallax_investigate_git",
            Self::Replay(_) => "parallax_replay",
            Self::Distinguish { .. } => "witness_distinguish",
            Self::Choose { .. } => "witness_choose",
            Self::Verify { .. } => "witness_verify",
        };
        if name != method {
            return Err("Research arguments do not match the method".into());
        }
        Ok(request)
    }

    pub fn runs_command(&self) -> bool {
        matches!(
            self,
            Self::Compare { .. } | Self::Git { .. } | Self::Replay(_)
        )
    }

    pub fn execute(self) -> Result<Value, String> {
        serde_json::to_value(self.run().map_err(crate::e)?).map_err(crate::e)
    }

    pub fn run(self) -> io::Result<Reply> {
        Ok(match self {
            Request::Compare {
                working,
                broken,
                budget,
            } => Reply::Brief(Box::new(Api::parallax_investigate(
                &working, &broken, budget,
            )?)),
            Request::Git {
                repo,
                working_rev,
                broken_rev,
                check_argv,
                budget,
            } => Reply::Brief(Box::new(Api::parallax_investigate_git(
                &repo,
                &working_rev,
                &broken_rev,
                &check_argv,
                budget,
            )?)),
            Request::Replay(probe) => Reply::Passed(Api::parallax_replay(&probe)?),
            Request::Distinguish { cases } => Reply::Witness(Api::witness_distinguish(cases)),
            Request::Choose {
                witness,
                choice,
                when,
                preserve,
                within_ms,
            } => Reply::Probe(Api::witness_choose(
                witness, choice, when, preserve, within_ms,
            )),
            Request::Verify {
                probe,
                out,
                before,
                after,
                elapsed_ms,
            } => Reply::Passed(Api::witness_verify(
                &probe,
                &out,
                &before,
                &after,
                elapsed_ms.into(),
            )),
        })
    }
}

#[cfg(test)]
fn node(script: &str) -> Vec<String> {
    let mut node = Command::new("node");
    hide_console(&mut node);
    let out = node.args(["-p", "process.execPath"]).output().unwrap();
    assert!(out.status.success());
    vec![
        String::from_utf8(out.stdout).unwrap().trim().into(),
        "-e".into(),
        script.into(),
    ]
}

#[cfg(test)]
#[test]
fn parallax_replays_cleanly() {
    use sequence_core::parallax::*;
    assert_eq!(
        normalize(
            b"2026-04-05T13:25:33Z PID 82 12345678-abcd-1234-9876-123456789abc 42",
            Path::new("/tmp/fixture")
        ),
        "<volatile> <volatile> <volatile> 42"
    );
    let mut broken = Spec {
        argv: node(
            r#"const fs = require('fs');
            console.log('pid=' + process.pid, process.cwd());
            if (fs.existsSync('stamp')) process.exit(2);
            fs.writeFileSync('stamp', '');
            process.exit(fs.existsSync('asset') ? 0 : 1)"#,
        ),
        ..Default::default()
    };
    let mut working = broken.clone();
    working.files.insert("asset".into(), "ok".into());
    let brief = Api::parallax_investigate(&working, &broken, 32).unwrap();
    assert_eq!(brief.verdict, Verdict::ConfirmedCause);
    assert!(brief.working.stdout.contains("<tmp>"));
    let mut decoded: Brief = crate::json_from_str(&crate::json_to_string(&brief).unwrap()).unwrap();
    assert!(!Api::parallax_replay(&decoded.probe).unwrap());
    decoded.probe.spec = decoded.repair.unwrap();
    assert!(Api::parallax_replay(&decoded.probe).unwrap());
    broken.files.insert("../bad".into(), "".into());
    assert!(capture(&broken).is_err());
}

/// The scanner finds what the pattern finds, on strings put together from the pieces either looks at: every case,
/// digits of other scripts, marks, connectors, joiners, and letters that fold near `i`.
#[cfg(test)]
#[test]
fn volatile_spans_are_the_patterns() {
    let pattern = regex::Regex::new(VOLATILE).unwrap();
    let pieces = [
        "pid",
        "PID",
        "pId",
        "p\u{130}d",
        "p\u{131}d",
        " ",
        ":",
        "=",
        "#",
        "0",
        "7",
        "42",
        "2026",
        "-",
        "+",
        ".",
        "T",
        "t",
        "Z",
        "z",
        "a",
        "F",
        "g",
        "x",
        "_",
        "/",
        "\n",
        "\u{e9}",
        "\u{65e5}",
        "\u{663}",
        "\u{96b}",
        "\u{ff19}",
        "\u{b2}",
        "\u{216b}",
        "\u{301}",
        "\u{203f}",
        "\u{200d}",
        "12:34:56",
        "2026-04-05",
        "+02:00",
        ".5",
        "deadbeef",
        "-abcd",
        "-1234",
        "123456789abc",
        "550e8400-e29b-41d4-a716-446655440000",
        "550E8400-E29B-41D4-A716-446655440000",
        "\u{663}\u{663}:\u{663}\u{663}:\u{663}\u{663}",
    ];
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut found = 0;
    for _ in 0..50_000 {
        let text: String = (0..next(12)).map(|_| pieces[next(pieces.len())]).collect();
        let want = pattern.replace_all(&text, "<volatile>");
        found += usize::from(want != text);
        assert_eq!(volatile(&text), want, "{text:?}");
    }
    assert!(
        found > 5_000,
        "control: the strings hold spans to find ({found})"
    );
}

#[cfg(test)]
#[test]
fn parallax_git_isolates_and_replays_committed_text() {
    use sequence_core::parallax::{Delta, Verdict};
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        hide_console(&mut git);
        let out = git
            .current_dir(repo)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init"]);
    for (version, extra) in [("good", "gone"), ("bad", "added")] {
        fs::write(repo.join("real change"), version).unwrap();
        fs::write(repo.join("noise"), version).unwrap();
        fs::write(repo.join("binary"), format!("\0{version}")).unwrap();
        fs::write(repo.join(extra), version).unwrap();
        git(&["add", "real change", "noise", "binary", extra]);
        git(&["commit", "-m", version]);
        if version == "good" {
            git(&["rm", "gone"]);
        }
    }
    fs::write(repo.join("real change"), "dirty").unwrap();
    let argv =
        node("process.exit(require('fs').readFileSync('real change','utf8') === 'good' ? 0 : 1)");
    assert!(Api::parallax_investigate_git(repo, "--help", "HEAD", &argv, 32).is_err());
    let brief = Api::parallax_investigate_git(repo, "HEAD^", "HEAD", &argv, 32).unwrap();
    assert_eq!(brief.verdict, Verdict::ConfirmedCause);
    assert_eq!(brief.cause, [Delta::File("real change".into())]);
    assert_eq!(brief.findings.len(), 4);
    let mut probe = brief.probe;
    assert_eq!(probe.spec.files["added"], "bad");
    assert!(!probe.spec.files.contains_key("gone"));
    assert!(!Api::parallax_replay(&probe).unwrap());
    probe.spec = brief.repair.unwrap();
    assert!(Api::parallax_replay(&probe).unwrap());
    assert_eq!(
        fs::read_to_string(repo.join("real change")).unwrap(),
        "dirty"
    );
}

#[cfg(test)]
#[test]
fn parallax_witness_contract() {
    let w = Api::witness_distinguish([
        (2, 2, false, true),
        (0, 0, false, false),
        (1, 1, true, false),
    ])
    .unwrap();
    assert_eq!(w.given.0, 1);
    let probe = Api::witness_choose(
        w,
        Choice::Left,
        When("check".into()),
        Preserve(vec!["key".into()]),
        WithinMs(5),
    );
    let state = State::new();
    assert!(Api::witness_verify(&probe, &true, &state, &state, 5));
    assert!(!Api::witness_verify(&probe, &true, &state, &state, 6));
    assert!(!Api::witness_verify(&probe, &false, &state, &state, 5));
}
