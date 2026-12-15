//! Trusted local probes only. A fresh working directory is not an OS sandbox.
use regex::Regex;
use sequence_core::{
    parallax::{self, Brief, Capture, Regression, Spec},
    process::{hide_console, run_bounded},
};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path},
    process::Command,
    sync::LazyLock,
    time::{Duration, Instant},
};

fn normalize(bytes: &[u8], root: &Path) -> String {
    static VOLATILE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\b(?:pid[ :=#]+\d+|[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}|(?:\d{4}-\d\d-\d\d[T ])?\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)?)\b"
    ).expect("constant normalization pattern")
    });
    let text = String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace(root.to_string_lossy().as_ref(), "<tmp>");
    VOLATILE.replace_all(&text, "<volatile>").into_owned()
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
    command
        .args(args)
        .current_dir(&root)
        .env_clear()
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

#[cfg(all(test, unix))]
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
        argv: vec![
            "/bin/sh".into(),
            "-c".into(),
            "echo pid=$$ $PWD; test ! -f stamp || exit 2; touch stamp; test -f asset".into(),
        ],
        ..Default::default()
    };
    let mut working = broken.clone();
    working.files.insert("asset".into(), "ok".into());
    let brief = investigate(&working, &broken, 32).unwrap();
    assert_eq!(brief.verdict, Verdict::ConfirmedCause);
    assert!(brief.working.stdout.contains("<tmp>"));
    let mut decoded: Brief = crate::json_from_str(&crate::json_to_string(&brief).unwrap()).unwrap();
    assert!(!replay(&decoded.probe).unwrap());
    decoded.probe.spec = decoded.repair.unwrap();
    assert!(replay(&decoded.probe).unwrap());
    broken.files.insert("../bad".into(), "".into());
    assert!(capture(&broken).is_err());
}
