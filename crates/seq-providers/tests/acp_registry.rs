//! The ACP registry is read the way OpenBot reads it (Nov 20): only entries that pass every rule, each id once, and an
//! npx or uvx entry starts through that runner found on PATH. Each rule has a planted entry that breaks only it.
use seq_providers::registry::parse;
use serde_json::{json, Value};

fn good(id: &str) -> Value {
    json!({
        "id": id,
        "name": "Good Agent",
        "version": "1.2.3",
        "description": "An agent.",
        "website": "https://example.com/agent",
        "distribution": { "npx": { "package": "@example/agent@1.2.3", "args": ["--acp"] } }
    })
}

fn with(id: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let mut v = good(id);
    edit(&mut v);
    v
}

fn ids(agents: Vec<Value>) -> Vec<String> {
    let bytes = serde_json::to_vec(&json!({ "version": "1.0.0", "agents": agents })).unwrap();
    parse(&bytes).unwrap().into_iter().map(|a| a.id).collect()
}

#[test]
fn only_entries_that_pass_every_rule_are_read_each_id_once() {
    let agents = vec![
        good("good"),
        with("uv", |v| {
            v["distribution"] = json!({ "uvx": { "package": "agent==0.4.1" } })
        }),
        with(
            "bin",
            |v| v["distribution"] = json!({ "binary": { "darwin-aarch64": { "archive": "https://example.com/a.tar.gz", "cmd": "./agent", "sha256": "a".repeat(64) } } }),
        ),
        with("Bad-Id", |_| {}),
        with("http-site", |v| v["website"] = json!("http://example.com")),
        with("user-site", |v| {
            v["website"] = json!("https://me@example.com")
        }),
        with("latest", |v| {
            v["distribution"]["npx"]["package"] = json!("@example/agent@latest")
        }),
        with("range", |v| {
            v["distribution"]["npx"]["package"] = json!("agent@^1.2.0")
        }),
        with(
            "short-sha",
            |v| v["distribution"] = json!({ "binary": { "x": { "archive": "https://example.com/a", "cmd": "a", "sha256": "abc" } } }),
        ),
        with("no-way", |v| v["distribution"] = json!({})),
        with("newline", |v| {
            v["distribution"]["npx"]["args"] = json!(["a\nb"])
        }),
        with("good", |v| v["name"] = json!("Second")),
    ];
    assert_eq!(ids(agents), ["good", "uv", "bin"]);
}

#[test]
fn bytes_that_are_not_the_registry_are_refused_in_words() {
    for bytes in [&b"<html>"[..], br#"{"agents": 3}"#] {
        let e = parse(bytes).unwrap_err();
        assert!(e.contains("not its list of agents"), "{e}");
    }
}

#[cfg(unix)]
#[test]
fn an_entry_starts_through_its_runner_on_path_else_downloads_its_program() {
    use seq_providers::registry::Launch;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("seqp-registry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let npx = dir.join("npx");
    std::fs::write(&npx, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
    let both = with(
        "both",
        |v| v["distribution"]["binary"] = json!({ "darwin-aarch64": { "archive": "https://example.com/a.tar.gz", "cmd": "./a" } }),
    );
    let uv = with("uv", |v| {
        v["distribution"] = json!({ "uvx": { "package": "agent==0.4.1" } })
    });
    let musl = with(
        "musl",
        |v| v["distribution"] = json!({ "binary": { "linux-x86_64-musl": { "archive": "https://example.com/m.tar.gz", "cmd": "./m" } } }),
    );
    let env = with("env", |v| {
        v["distribution"]["npx"]["env"] = json!({ "KEY": "x" })
    });
    let bytes =
        serde_json::to_vec(&json!({ "agents": [good("good"), both, uv, musl, env] })).unwrap();
    let all = parse(&bytes).unwrap();
    let on = vec![dir.clone()];
    let none: Vec<std::path::PathBuf> = vec![];
    assert_eq!(
        all[0].launch(&on, "darwin-aarch64").unwrap(),
        Launch::Run(
            npx.clone(),
            vec!["-y".into(), "@example/agent@1.2.3".into(), "--acp".into()]
        )
    );
    assert!(
        matches!(all[1].launch(&none, "darwin-aarch64").unwrap(), Launch::Download(b) if b.cmd == "./a"),
        "no npx: its download"
    );
    assert!(
        matches!(
            all[1].launch(&on, "darwin-aarch64").unwrap(),
            Launch::Run(..)
        ),
        "npx first"
    );
    let e = all[1].launch(&none, "windows-x86_64").unwrap_err();
    assert!(
        e.contains("starts with npx, which is not on this computer"),
        "{e}"
    );
    let e = all[2].launch(&on, "darwin-aarch64").unwrap_err();
    assert!(e.contains("uvx, which is not on this computer"), "{e}");
    assert!(
        matches!(all[3].launch(&none, "linux-x86_64").unwrap(), Launch::Download(b) if b.cmd == "./m"),
        "musl when no glibc build"
    );
    let e = all[3].launch(&none, "darwin-aarch64").unwrap_err();
    assert!(
        e.contains("no download for this computer (darwin-aarch64)"),
        "{e}"
    );
    let e = all[4].launch(&on, "darwin-aarch64").unwrap_err();
    assert!(e.contains("needs settings of its own"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_named_outside_its_folder_is_skipped() {
    let bin = |cmd: &str| {
        with(
            "x",
            |v| v["distribution"] = json!({ "binary": { "darwin-aarch64": { "archive": "https://example.com/a.tar.gz", "cmd": cmd } } }),
        )
    };
    let agents = vec![
        bin("./bin/agent"),
        bin("../escape"),
        bin("/usr/bin/true"),
        bin(""),
    ];
    let bytes = serde_json::to_vec(&json!({ "agents": agents })).unwrap();
    assert_eq!(parse(&bytes).unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn unpack_checks_the_sum_and_finds_the_program_inside_its_folder() {
    use seq_providers::registry::{unpack, Binary};
    let root = std::env::temp_dir().join(format!("seqp-unpack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let src = root.join("src/bin");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("agent"), "#!/bin/sh\n").unwrap();
    let tgz = root.join("a.tar.gz");
    let mut tar = std::process::Command::new("tar");
    sequence_core::process::hide_console(&mut tar);
    assert!(tar
        .arg("-czf")
        .arg(&tgz)
        .arg("-C")
        .arg(root.join("src"))
        .arg("bin")
        .status()
        .unwrap()
        .success());
    let bytes = std::fs::read(&tgz).unwrap();
    let b = |archive: &str, cmd: &str, sha256: Option<&str>| Binary {
        archive: archive.into(),
        cmd: cmd.into(),
        sha256: sha256.map(String::from),
        args: vec![],
        env: Default::default(),
    };
    let into = |tag: &str| {
        let d = root.join(tag);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    let p = unpack(
        &bytes,
        &b("https://x/a.tar.gz", "./bin/agent", None),
        &into("ok"),
    )
    .unwrap();
    assert!(p.ends_with("bin/agent") && p.is_file());
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&p).unwrap().permissions().mode() & 0o111,
        0o111,
        "runnable"
    );
    assert!(!root.join("ok/.download.tar").exists(), "the archive goes");
    let e = unpack(
        &bytes,
        &b("https://x/a.tar.gz", "./bin/agent", Some(&"0".repeat(64))),
        &into("sum"),
    )
    .unwrap_err();
    assert!(e.contains("does not match the checksum"), "{e}");
    assert_eq!(
        std::fs::read_dir(root.join("sum")).unwrap().count(),
        0,
        "nothing written on a wrong sum"
    );
    let e = unpack(
        &bytes,
        &b("https://x/a.tar.gz", "./bin/missing", None),
        &into("missing"),
    )
    .unwrap_err();
    assert!(e.contains("has no ./bin/missing"), "{e}");
    let p = unpack(
        b"#!/bin/sh\n",
        &b("https://x/dl?file=agent-macos", "./agent", None),
        &into("bare"),
    )
    .unwrap();
    assert!(
        p.ends_with("agent") && p.is_file(),
        "a bare program is written as its cmd"
    );
    let _ = std::fs::remove_dir_all(&root);
}
