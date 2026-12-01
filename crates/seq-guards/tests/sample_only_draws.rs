//! A `.when(cond, ..)` under `native/scenes/src` whose condition can hold only when `ui(cx).real`
//! is `None` draws only in the sample scenes - a screenshot can certify a control the running app
//! lacks (docs/design/architect-review.md 2E, ticket 552). Counted: every top-level `||` operand
//! has a `&&` conjunct that forces the sample - `*real*.is_none()`, `Source::Sample`, the `!` of a
//! real form (`*real*.is_some()`, `Source::Real`), or a `let` flag bound to one. Not counted: a
//! gate that can also draw on real data (`real.is_none() || this_pc`), a `match`/`if` data pick.

use std::{collections::BTreeMap, path::Path};

/// `(file, count)` of sample-only `.when` gates, Nov 10 2026 recount: 8 in 4 files of the 56
/// sample/real branch points; the rest can also draw on the person's data. 1037: General's sample-only
/// "Open at login" gave way to the real Start at login switch, and Tools' sample-only "Add MCP server"
/// the real one.
const RATCHET: &[(&str, usize)] = &[
    ("native/scenes/src/pages/settings/system.rs", 4),
    ("native/scenes/src/pages/settings/where_.rs", 2),
];

#[derive(Clone, Copy, PartialEq)]
enum P {
    S, // holds only on sample data
    R, // holds only on real data
}

fn split<'a>(s: &'a str, op: &str) -> Vec<&'a str> {
    let (mut d, mut st, mut v) = (0i32, 0, vec![]);
    for (i, c) in s.char_indices() {
        d += i32::from(matches!(c, '(' | '[' | '{'));
        d -= i32::from(matches!(c, ')' | ']' | '}'));
        if d == 0 && s[i..].starts_with(op) {
            v.push(&s[st..i]);
            st = i + 2;
        }
    }
    v.push(&s[st..]);
    v
}

fn conj(c: &str, w: P, src: &str, depth: u8) -> bool {
    let t = c.trim();
    if split(t, "||").len() > 1 || split(t, "&&").len() > 1 {
        return forces(t, w, src, depth);
    }
    if let Some(r) = t.strip_prefix('!') {
        return forces(r, if w == P::S { P::R } else { P::S }, src, depth);
    }
    if (t.contains("real") && t.contains(".is_none()")) || t.contains("Source::Sample") {
        return w == P::S;
    }
    if (t.contains("real") && t.contains(".is_some()")) || t.contains("Source::Real") {
        return w == P::R;
    }
    if depth == 0 || !t.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return false;
    }
    ["let ", "let mut "].iter().any(|p| {
        src.find(&format!("{p}{t} =")).is_some_and(|i| {
            let rhs = &src[i + p.len() + t.len() + 2..];
            forces(rhs.split(';').next().unwrap_or(""), w, src, depth - 1)
        })
    })
}

fn forces(e: &str, w: P, src: &str, depth: u8) -> bool {
    let ors = split(e, "||");
    ors.iter()
        .all(|o| split(o, "&&").iter().any(|c| conj(c, w, src, depth)))
}

/// Line numbers of `.when(cond,` gates whose `cond` can hold only on sample data; test mods skipped.
fn draws(src: &str) -> Vec<usize> {
    let src = &src[..src
        .match_indices("#[cfg(test)]")
        .find(|&(i, _)| src[i + 12..].trim_start().starts_with("mod "))
        .map_or(src.len(), |(i, _)| i)];
    let (mut v, mut i) = (vec![], 0);
    while let Some(p) = src[i..].find(".when(") {
        i += p + 6;
        let mut d = 1;
        let end = src[i..].char_indices().find(|&(_, c)| {
            d += i32::from(matches!(c, '(' | '[' | '{'));
            d -= i32::from(matches!(c, ')' | ']' | '}'));
            d == 0 || (c == ',' && d == 1)
        });
        if let Some((j, ',')) = end {
            if forces(&src[i..i + j], P::S, src, 4) {
                v.push(src[..i].matches('\n').count() + 1);
            }
        }
    }
    v
}

fn collect(dir: &Path, base: &Path, hits: &mut BTreeMap<String, Vec<usize>>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, base, hits);
            continue;
        }
        let test = p.file_name().unwrap().to_string_lossy().contains("test");
        if p.extension().is_some_and(|x| x == "rs") && !test {
            let ls = draws(&std::fs::read_to_string(&p).unwrap());
            if !ls.is_empty() {
                let f = p.strip_prefix(base).unwrap().to_string_lossy();
                hits.insert(f.replace('\\', "/"), ls);
            }
        }
    }
}
/// The controls: planted sample-only gates are caught; real branches and data picks are not.
#[test]
fn flags_sample_only_gates() {
    for (src, want) in [
        ("x.when(ui(cx).real.is_none(), |d| d)", 1),
        ("let s = ui(cx).real.is_none();\nx.when(s, |d| d)", 1),
        ("let r = ui(cx).real.is_some();\nx.when(!r, |d| d)", 1),
        ("x.when(ui(cx).real.is_none() || this_pc, |d| d)", 0),
        ("x.when(ui(cx).real.is_some(), |d| d)", 0),
        ("match s { Source::Sample => a, _ => b }", 0),
    ] {
        assert_eq!(draws(src).len(), want, "{src}");
    }
}

#[test]
fn sample_only_draws_only_shrink() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    collect(&base.join("native/scenes/src"), &base, &mut found);
    let allowed: BTreeMap<&str, usize> = RATCHET.iter().copied().collect();
    let mut bad = vec![];
    for (f, m) in &allowed {
        let (n, first) = found.remove(*f).map_or((0, 0), |l| (l.len(), l[0]));
        if n < *m {
            bad.push(format!("{f}: stale ({m} listed, {n} found) - lower it"));
        } else if n > *m {
            bad.push(format!("{f}:{first}: {n} gates over ratchet {m}"));
        }
    }
    for (f, ls) in &found {
        bad.push(format!("{f}:{ls:?}: sample-only `.when` gates"));
    }
    assert!(
        bad.is_empty(),
        "a scene must not draw a control the running app lacks (docs/design/architect-review.md 2E):\n{}",
        bad.join("\n")
    );
}
