//! The cargo directives that name the commit the app is built from. build.rs prints them; tests/build_commit.rs
//! reads the same plan.

/// `sequence --version` names the commit it was built from. The builder may name it in `NOVA_BUILD_COMMIT` (a release
/// script; CI, which names every build the same so a new commit rebuilds nothing): `named` says it did. Otherwise the
/// name is this checkout's HEAD (a plain `cargo build`, as on the Windows PC, said "commit unknown"), and the script
/// reruns when HEAD moves. `git` runs git and gives its output.
pub fn directives(named: bool, git: impl Fn(&[&str]) -> Option<String>) -> Vec<String> {
    let mut out = vec!["cargo:rerun-if-env-changed=NOVA_BUILD_COMMIT".to_string()];
    if named {
        return out;
    }
    let Some(head) = git(&["rev-parse", "--short=12", "HEAD"]) else { return out };
    out.push(format!("cargo:rustc-env=NOVA_BUILD_COMMIT={head}"));
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "packed-refs"].into_iter().map(String::from).chain(branch) {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", &name]).filter(|p| std::path::Path::new(p).exists()) {
            out.push(format!("cargo:rerun-if-changed={p}"));
        }
    }
    out
}

/// git in the current folder: what it printed, when it succeeded and printed something.
pub fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !s.is_empty()).then_some(s)
}
