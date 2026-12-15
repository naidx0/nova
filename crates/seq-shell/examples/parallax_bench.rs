//! Offline Node benchmark. Run through scripts/evals/parallax-bench.mjs.
use seq_shell::parallax::capture;
use sequence_core::parallax::*;
use std::{
    io,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

const CASES: [&str; 20] = [
    "env-region",
    "env-feature",
    "env-missing",
    "config-mode",
    "config-version",
    "missing-asset",
    "wrong-path",
    "case-sensitive-import",
    "empty-file",
    "stale-manifest",
    "boundary",
    "arithmetic",
    "fallback",
    "comparison",
    "routing",
    "predicate",
    "incidental-pass",
    "incidental-fail",
    "unstable",
    "redundant-fixes",
];

fn fixture(i: usize, slot: usize) -> (Spec, Spec, Option<Delta>) {
    let mut w = Spec::default();
    let mut b = Spec::default();
    let key = format!("K{slot:02}");
    let path = format!("src/{key}");
    for j in 0..48 {
        if j == slot {
            continue;
        }
        let k = format!("K{j:02}");
        for (s, v) in [(&mut w, "old"), (&mut b, "new")] {
            match i {
                0..=2 => {
                    s.env.insert(k.clone(), v.into());
                }
                3..=4 => {
                    s.config.insert(k.clone(), v.into());
                }
                _ => {
                    s.files.insert(format!("src/{k}"), format!("// {v}\n"));
                }
            }
        }
    }
    let (script, truth) = match i {
        0..=2 => {
            let value = ["west", "enabled", "available"][i];
            w.env.insert(key.clone(), value.into());
            if i != 2 {
                b.env.insert(key.clone(), "off".into());
            }
            (
                format!("process.env.{key} === '{value}'"),
                Some(Delta::Env(key)),
            )
        }
        3..=4 => {
            let value = if i == 3 { "safe" } else { "v2" };
            w.config.insert(key.clone(), value.into());
            b.config.insert(key.clone(), "legacy".into());
            (
                format!("JSON.parse(process.env.PARALLAX_CONFIG).{key} === '{value}'"),
                Some(Delta::Config(key)),
            )
        }
        5..=9 => {
            let read = format!("fs.readFileSync('{path}', 'utf8')");
            let (good, bad, check) = match i {
                5 => ("asset", None, format!("fs.existsSync('{path}')")),
                6 => (
                    "src/logo",
                    Some("old/logo"),
                    format!("fs.existsSync({read})"),
                ),
                7 => (
                    "Logo.svg",
                    Some("logo.svg"),
                    format!("{read} === 'Logo.svg'"),
                ),
                8 => ("data", Some(""), format!("fs.statSync('{path}').size > 0")),
                _ => ("v3", Some("v1"), format!("{read} === 'v3'")),
            };
            for s in [&mut w, &mut b] {
                s.files.insert("src/logo".into(), "image".into());
            }
            w.files.insert(path.clone(), good.into());
            if let Some(v) = bad {
                b.files.insert(path.clone(), v.into());
            }
            (check, Some(Delta::File(path)))
        }
        10..=15 => {
            let (good, bad) = [
                ("3 <= 3", "3 < 3"),
                ("2 + 3 === 5", "2 * 3 === 5"),
                (
                    "(undefined ?? 'ok') === 'ok'",
                    "(undefined ?? 'no') === 'ok'",
                ),
                ("'a' !== 'b'", "'a' === 'b'"),
                ("true", "false"),
                ("!!'x'", "!'x'"),
            ][i - 10];
            for (s, body) in [(&mut w, good), (&mut b, bad)] {
                s.files
                    .insert(path.clone(), format!("module.exports = () => {body};\n"));
            }
            (
                "fs.readdirSync('src').map(f => require('./src/' + f)).find(f => typeof f === 'function')()".into(),
                Some(Delta::File(path)),
            )
        }
        16 => ("true".into(), None),
        17 => ("false".into(), None),
        18 => {
            w.env.insert("GOOD".into(), "1".into());
            ("process.env.GOOD".into(), None)
        }
        _ => {
            w.env.insert("A".into(), "1".into());
            w.env.insert("B".into(), "1".into());
            ("process.env.A || process.env.B".into(), None)
        }
    };
    static NODE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let mut node = std::process::Command::new("node");
        sequence_core::process::hide_console(&mut node);
        let out = node
            .args(["-p", "process.execPath"])
            .output()
            .expect("the benchmark requires Node on PATH");
        assert!(out.status.success());
        String::from_utf8(out.stdout)
            .expect("Node prints its path in UTF-8")
            .trim()
            .into()
    });
    w.argv = vec![
        NODE.clone(),
        "-e".into(),
        format!("const fs = require('fs'); process.exit(({script}) ? 0 : 1)"),
    ];
    b.argv = w.argv.clone();
    (w, b, truth)
}

fn linear(
    w: &Spec,
    b: &Spec,
    run: &impl Fn(&Spec) -> io::Result<Capture>,
) -> io::Result<Vec<Delta>> {
    let good = run(w)?;
    let bad = run(b)?;
    if good.code != Some(0)
        || !matches!(bad.code, Some(1..))
        || !run(w)?.matches(&good)
        || !run(b)?.matches(&bad)
    {
        return Ok(vec![]);
    }
    for d in compare(w, b) {
        let set = std::slice::from_ref(&d);
        let fixed = substitute(b, w, set);
        if !run(&fixed)?.matches(&good) {
            continue;
        }
        let reverse = substitute(w, b, set);
        if run(&reverse)?.matches(&bad)
            && run(&fixed)?.matches(&good)
            && run(&reverse)?.matches(&bad)
        {
            return Ok(vec![d]);
        }
    }
    Ok(vec![])
}

fn main() -> io::Result<()> {
    let mut seed = 0x50415241u32;
    for (i, name) in CASES.iter().enumerate() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let (w, b, truth) = fixture(i, (seed >> 16) as usize % 48);
        for after in [i % 2 == 0, i % 2 != 0] {
            let runs = AtomicUsize::new(0);
            let attempts = AtomicUsize::new(0);
            let run = |s: &Spec| {
                runs.fetch_add(1, Ordering::Relaxed);
                // Deterministically inject a transient failure on every second good run.
                if i == 18
                    && s.env.contains_key("GOOD")
                    && attempts.fetch_add(1, Ordering::Relaxed) % 2 == 1
                {
                    return capture(&b);
                }
                capture(s)
            };
            let start = Instant::now();
            let found = if after {
                let result = isolate(&w, &b, 128, run)?;
                assert_eq!(result.runs, runs.load(Ordering::Relaxed));
                assert_eq!(
                    result.verdict,
                    if truth.is_some() {
                        Verdict::ConfirmedCause
                    } else {
                        Verdict::Inconclusive
                    },
                    "{name}"
                );
                result.cause
            } else {
                linear(&w, &b, &run)?
            };
            let micros = start.elapsed().as_micros();
            let correct = found == truth.as_slice();
            println!(
                "{name} {after} {} {micros} {correct} {}",
                runs.load(Ordering::Relaxed),
                !found.is_empty() && !correct
            );
            if after {
                assert!(correct, "{name}: {found:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn fixtures_run_without_a_posix_shell() {
    for i in 0..CASES.len() {
        let (good, bad, _) = fixture(i, 0);
        for spec in [good, bad] {
            assert_ne!(spec.argv[0], "/bin/sh", "{}", CASES[i]);
        }
    }
}
