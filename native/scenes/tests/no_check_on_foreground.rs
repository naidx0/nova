//! Max (Nov 25): Continue after the first run's sign-in froze the window. `clis::refresh_one` ran the provider check
//! (which launches the CLI under a global lock) inside `cx.spawn`, the foreground. A check belongs on the background
//! executor. The checks are derived from seq-shell (every `pub fn` that takes `CHECKING`, and any that calls one); the
//! scan reads each foreground `cx.spawn` up to its first `cx.update`.

use std::path::{Path, PathBuf};

fn checks() -> Vec<String> {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/seq-shell/src/provider_status.rs")).unwrap();
    let fns: Vec<(String, &str)> = src.split("pub fn ").skip(1).map(|c| (c[..c.find('(').unwrap()].to_string(), c)).collect();
    let mut names: Vec<String> = fns.iter().filter(|(_, b)| b.contains("CHECKING.lock")).map(|(n, _)| n.clone()).collect();
    loop {
        let more: Vec<String> = fns.iter().filter(|(n, b)| !names.contains(n) && names.iter().any(|c| b.contains(&format!(".{c}(")))).map(|(n, _)| n.clone()).collect();
        if more.is_empty() {
            return names;
        }
        names.extend(more);
    }
}

/// The checks a foreground spawn in `src` calls before it hands back with `cx.update`.
fn blocking_spawns(src: &str, checks: &[String]) -> Vec<String> {
    src.match_indices("cx.spawn(async move |cx|")
        .filter_map(|(i, _)| {
            let rest = &src[i..];
            let body = &rest[..rest.find("cx.update(").unwrap_or(rest.len())];
            checks.iter().find(|c| body.contains(&format!(".{c}("))).cloned()
        })
        .collect()
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_provider_check_runs_on_the_foreground() {
    let checks = checks();
    assert!(checks.contains(&"provider_status_check_one".to_string()), "the derived checks: {checks:?}");
    // Positive control: the frozen form is caught; negative: the background form is not.
    let planted = "cx.spawn(async move |cx| {\n let row = api.provider_status_check_one(&k);\n cx.update(|cx| {});";
    assert_eq!(blocking_spawns(planted, &checks), ["provider_status_check_one"]);
    let fixed = "let task = cx.background_executor().spawn(async move { api.provider_status_check_one(&k) });\ncx.spawn(async move |cx| {\n let row = task.await;\n cx.update(|cx| {});";
    assert!(blocking_spawns(fixed, &checks).is_empty());

    let mut files = vec![];
    rs_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    assert!(files.len() > 50, "the scan reads the scenes' sources");
    let found: Vec<String> = files
        .iter()
        .flat_map(|f| blocking_spawns(&std::fs::read_to_string(f).unwrap(), &checks).into_iter().map(move |c| format!("{}: {c}", f.display())))
        .collect();
    assert!(found.is_empty(), "a provider check on the foreground freezes the window: {found:?}");
}
