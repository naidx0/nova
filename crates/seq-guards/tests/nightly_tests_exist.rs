//! The load and scale tests that `.config/nextest.toml` leaves to the nightly (its default-filter) are real tests, and the
//! nightly still runs them: a renamed test would otherwise drop out of every tier without a sound.

use seq_guards::repo_root;

/// The `test(=module::name)` names in the default profile's default-filter.
fn nightly_names(config: &str) -> Vec<String> {
    let line = config
        .lines()
        .find(|l| l.trim_start().starts_with("default-filter") && l.contains("not ("))
        .unwrap_or("");
    line.split("test(=")
        .skip(1)
        .filter_map(|s| s.split(')').next())
        .map(str::to_string)
        .collect()
}

/// True when a `fn <last segment>` is in a Rust file under `dir`.
fn defined_under(dir: &std::path::Path, name: &str) -> bool {
    let want = format!("fn {}(", name.rsplit("::").next().unwrap());
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            p.file_name().is_some_and(|n| n != "target") && defined_under(&p, name)
        } else {
            p.extension().is_some_and(|x| x == "rs")
                && std::fs::read_to_string(&p).is_ok_and(|t| t.contains(&want))
        }
    })
}

#[test]
fn nightly_tests_exist() {
    // Controls: a planted filter yields its names; a planted name no test defines is not found.
    let planted = "default-filter = 'not (test(=a::b::c) | test(=d::e))'\n";
    assert_eq!(nightly_names(planted), ["a::b::c", "d::e"]);
    let root = repo_root();
    let crates = root.join("crates");
    assert!(!defined_under(
        &crates,
        "x::no_test_is_named_this_planted_name"
    ));
    assert!(
        defined_under(&crates, "x::nightly_tests_exist"),
        "the scan finds this test"
    );

    let config = std::fs::read_to_string(root.join(".config/nextest.toml")).unwrap();
    let names = nightly_names(&config);
    assert!(!names.is_empty(), "read the real default-filter");
    let missing: Vec<_> = names
        .iter()
        .filter(|n| !defined_under(&crates, n))
        .collect();
    assert!(
        missing.is_empty(),
        "nightly-only names no test defines: {missing:?}"
    );
    assert!(
        config.contains("[profile.nightly]\ndefault-filter = 'all()'"),
        "the nightly profile runs every test"
    );
    let verify = std::fs::read_to_string(root.join("scripts/verify.mjs")).unwrap();
    assert!(
        verify.contains(r#""nextest", "run", "--workspace", "--profile", "nightly""#),
        "verify rust (the nightly) runs the workspace under the nightly profile"
    );

    // The native workspace leaves its test programs that take the screen to the nightly, by binary id.
    let native = std::fs::read_to_string(root.join("native/.config/nextest.toml")).unwrap();
    let ids: Vec<&str> = native
        .lines()
        .filter(|l| l.trim_start().starts_with("default-filter") && l.contains("not "))
        .flat_map(|l| l.split("binary_id(").skip(1))
        .filter_map(|s| s.split(')').next())
        .collect();
    assert!(!ids.is_empty(), "read the native default-filter");
    for id in ids {
        let (pkg, bin) = id.split_once("::").expect("package::binary");
        let dir = match pkg {
            "sequence" => "native/app",
            _ => panic!("{pkg}: add its directory here"),
        };
        let manifest = std::fs::read_to_string(root.join(dir).join("Cargo.toml")).unwrap();
        assert!(
            manifest.contains(&format!("name = \"{bin}\"")),
            "{id} is a [[test]] of {dir}/Cargo.toml"
        );
    }
    assert!(
        native.contains("[profile.nightly]\ndefault-filter = 'all()'"),
        "the native nightly profile runs every test"
    );
    assert!(
        verify.contains(
            r#""--manifest-path", "native/Cargo.toml", "--workspace", "--profile", "nightly""#
        ),
        "the nightly runs the native workspace under its nightly profile"
    );
}
