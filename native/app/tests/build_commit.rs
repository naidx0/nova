//! `sequence --version` names the commit the app was built from. build.rs takes the name from `NOVA_BUILD_COMMIT` when
//! the builder set it and from this checkout's HEAD otherwise; this reads the same plan build.rs runs. CI names every
//! build the same, so the binary a CI test runs cannot show that a checkout's build reads HEAD: this does.
#[path = "../build/commit.rs"]
mod commit;

#[test]
fn a_build_from_a_checkout_reads_head_and_reruns_when_it_moves() {
    let head = commit::git(&["rev-parse", "--short=12", "HEAD"]).expect("the tests run in a git checkout");
    assert!(head.len() == 12 && head.chars().all(|c| c.is_ascii_hexdigit()), "{head:?}");
    let lines = commit::directives(false, commit::git);
    assert!(lines.contains(&format!("cargo:rustc-env=NOVA_BUILD_COMMIT={head}")), "{lines:?}");
    let watched: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix("cargo:rerun-if-changed=")).collect();
    assert!(watched.iter().any(|p| std::path::Path::new(p).ends_with("HEAD")), "a new commit reruns the script: {lines:?}");
    assert!(watched.iter().all(|p| std::path::Path::new(p).exists()), "cargo reruns every build for a watched path that is not there: {lines:?}");
}

#[test]
fn a_named_build_asks_git_nothing_and_no_commit_reruns_it() {
    let lines = commit::directives(true, |args| panic!("a named build ran git {args:?}"));
    assert_eq!(lines, ["cargo:rerun-if-env-changed=NOVA_BUILD_COMMIT"]);
}

#[test]
fn a_folder_git_cannot_read_builds_without_a_name() {
    assert_eq!(commit::directives(false, |_| None), ["cargo:rerun-if-env-changed=NOVA_BUILD_COMMIT"]);
}
