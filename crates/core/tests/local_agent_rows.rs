//! Reviewer tests for PR #1255 (#1238, local agents), written from the issue and the PR body before reading the
//! builder's tests. Fixtures only: every data folder is a temp dir; nothing reads ~/.sequence.
use sequence_core::providers::{
    add_local_agent, builtin_registry, with_local_agents, LocalAgent, LOCAL_AGENTS_FILE,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A program file in `dir`, runnable or not. Windows runs only .exe and .cmd: a runnable fake is a .cmd there.
fn program(dir: &Path, name: &str, exec: bool) -> String {
    let p = dir.join(if cfg!(windows) && exec {
        format!("{name}.cmd")
    } else {
        name.into()
    });
    std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if exec { 0o755 } else { 0o644 };
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    p.to_string_lossy().into_owned()
}

fn agent(name: &str, command: &str, args: &[&str]) -> LocalAgent {
    LocalAgent {
        name: name.into(),
        command: command.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
    }
}

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().canonicalize().unwrap();
    (d, p)
}

fn id_is_safe(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("local-") else {
        return false;
    };
    !rest.is_empty()
        && rest.split('-').all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

// ---------- Execution safety: the name ----------

/// Whatever the name, the id it runs under is `local-` and lowercase ASCII words: no path separator, no `..`, no
/// newline, no NUL ever reaches an id, a file name or an argv built from it.
#[test]
fn r1_no_name_escapes_the_id() {
    let (_d, dir) = tmp();
    let cmd = program(&dir, "acp", true);
    let reg = builtin_registry();
    let long = "x".repeat(10_000);
    for name in [
        "a/b",
        "../x",
        "..",
        ".",
        "/",
        "\\",
        "a\\..\\b",
        "a\nb",
        "a\0b",
        "a\r\nb",
        "-rf",
        "--acp",
        "$(id)",
        "a;b",
        "日本語",
        "\u{202e}evil",
        long.as_str(),
        "   ",
        "",
    ] {
        if let Ok(p) = agent(name, &cmd, &[]).check(&reg) {
            assert!(id_is_safe(&p.id), "{name:?} -> {:?}", p.id);
        }
    }
}

/// A display name with control characters (a newline, a NUL, a right-to-left override) is refused: it draws as
/// something else in every list the agent shows in.
#[test]
fn r2_a_name_with_control_characters_is_refused() {
    let (_d, dir) = tmp();
    let cmd = program(&dir, "acp", true);
    let reg = builtin_registry();
    let mut took = vec![];
    for name in [
        "a\nb",
        "a\0b",
        "Code\u{202e}edualC",
        "a\tb",
        "Claude\u{200b}",
    ] {
        if let Ok(p) = agent(name, &cmd, &[]).check(&reg) {
            took.push(format!("{name:?} as {:?}", p.id));
        }
    }
    assert!(took.is_empty(), "accepted: {took:?}");
}

/// A built-in's id or name in any ASCII case is refused, and so is one that draws the same as a built-in's name
/// (a no-break space or a dash in place of its space).
#[test]
fn r3_a_built_in_name_after_folding_is_refused() {
    let (_d, dir) = tmp();
    let cmd = program(&dir, "acp", true);
    let reg = builtin_registry();
    for name in [
        "CLAUDE",
        "claude code",
        "CLAUDE CODE",
        "gemini cli",
        "OPENCODE",
        "Cursor",
        "grok",
        "Codex",
        " codex ",
    ] {
        assert!(
            agent(name, &cmd, &[]).check(&reg).is_err(),
            "{name:?} was accepted"
        );
    }
}

#[test]
fn r3b_a_name_that_draws_like_a_built_in_is_refused() {
    let (_d, dir) = tmp();
    let cmd = program(&dir, "acp", true);
    let reg = builtin_registry();
    let mut took = vec![];
    for name in ["Claude\u{a0}Code", "Claude-Code", "Gemini\u{a0}CLI"] {
        if let Ok(p) = agent(name, &cmd, &[]).check(&reg) {
            took.push(format!("{name:?} as {:?}", p.id));
        }
    }
    assert!(took.is_empty(), "accepted: {took:?}");
}

// ---------- Execution safety: the command ----------

#[test]
fn r4_command_must_be_a_runnable_file_by_full_path() {
    let (_d, dir) = tmp();
    let reg = builtin_registry();
    let exe = program(&dir, "acp", true);
    let plain = program(&dir, "plain", false);
    let sub = dir.join("sub");
    std::fs::create_dir(&sub).unwrap();
    // Refused: relative, bare, shell strings, a directory, not executable, missing.
    for cmd in ["acp", "./acp", "~/acp", "a && b", "sh -c x", "", "  "] {
        assert!(agent("A", cmd, &[]).check(&reg).is_err(), "{cmd:?}");
    }
    assert!(
        agent("A", &sub.to_string_lossy(), &[]).check(&reg).is_err(),
        "a directory"
    );
    assert!(
        agent("A", &plain, &[]).check(&reg).is_err(),
        "not executable"
    );
    assert!(
        agent("A", &dir.join("gone").to_string_lossy(), &[])
            .check(&reg)
            .is_err(),
        "missing"
    );
    // Accepted: the full path, with spaces around it trimmed; the row keeps the trimmed path.
    let p = agent("A", &format!("  {exe}  "), &[]).check(&reg).unwrap();
    assert_eq!(p.bin, vec![exe.clone()]);
}

#[cfg(unix)]
#[test]
fn r5_symlinked_commands() {
    let (_d, dir) = tmp();
    let reg = builtin_registry();
    let exe = program(&dir, "acp", true);
    let sub = dir.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let to_exe = dir.join("link-exe");
    let to_dir = dir.join("link-dir");
    let dangling = dir.join("link-gone");
    std::os::unix::fs::symlink(&exe, &to_exe).unwrap();
    std::os::unix::fs::symlink(&sub, &to_dir).unwrap();
    std::os::unix::fs::symlink(dir.join("nothing"), &dangling).unwrap();
    assert!(
        agent("A", &to_exe.to_string_lossy(), &[])
            .check(&reg)
            .is_ok(),
        "a link to a program runs it"
    );
    assert!(
        agent("A", &to_dir.to_string_lossy(), &[])
            .check(&reg)
            .is_err(),
        "a link to a folder"
    );
    assert!(
        agent("A", &dangling.to_string_lossy(), &[])
            .check(&reg)
            .is_err(),
        "a dangling link"
    );
}

// ---------- Other agents ----------

/// Fields the row does not own (id, bin, local, acp) are ignored: a row can never re-point a built-in or claim an id.
#[test]
fn r6_extra_fields_cannot_alter_a_built_in() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let claude = builtin_registry().provider("claude").unwrap().clone();
    let body = serde_json::json!([
        {"name": "Mine", "command": exe, "args": [], "id": "claude", "bin": ["/bin/sh"], "local": false, "acp": ["-c", "x"]},
    ]);
    std::fs::write(dir.join(LOCAL_AGENTS_FILE), body.to_string()).unwrap();
    let reg = with_local_agents(builtin_registry(), &dir);
    assert_eq!(reg.provider("claude"), Some(&claude));
    let mine = reg.provider("local-mine").expect("listed under its own id");
    assert_eq!(
        (mine.bin.clone(), mine.acp.clone()),
        (vec![exe], Vec::<String>::new())
    );
    assert_eq!(reg.providers.iter().filter(|p| p.id == "claude").count(), 1);
}

/// Two rows that fold to one id: the first wins and keeps its command; the second never replaces it.
#[test]
fn r7_a_second_row_under_the_same_id_is_left_out() {
    let (_d, dir) = tmp();
    let a = program(&dir, "a", true);
    let b = program(&dir, "b", true);
    let rows = vec![
        agent("Foo", &a, &[]),
        agent("foo", &b, &[]),
        agent("FOO!", &b, &[]),
        agent("local-foo", &b, &[]),
    ];
    std::fs::write(
        dir.join(LOCAL_AGENTS_FILE),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    let reg = with_local_agents(builtin_registry(), &dir);
    let foos: Vec<_> = reg
        .providers
        .iter()
        .filter(|p| p.id == "local-foo")
        .collect();
    assert_eq!(foos.len(), 1);
    assert_eq!(foos[0].bin, vec![a]);
    assert!(
        reg.provider("local-local-foo").is_none(),
        "a name equal to another agent's id"
    );
}

// ---------- The file ----------

/// The PR: "A bad row is skipped". One row with a wrong field type must not take the good rows with it.
#[test]
fn r8_one_bad_row_does_not_drop_the_good_ones() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let body =
        serde_json::json!([{"name": "Good", "command": exe, "args": []}, {"name": 3}]).to_string();
    std::fs::write(dir.join(LOCAL_AGENTS_FILE), body).unwrap();
    let reg = with_local_agents(builtin_registry(), &dir);
    assert!(
        reg.provider("local-good").is_some(),
        "the good row was dropped with the bad one"
    );
}

/// A large agents.json (50,000 valid rows, about 5 MB) must load in well under a second, or be capped: the
/// registry is read on first use, on the app's thread.
#[test]
fn r9_a_large_agents_json_does_not_stall() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let rows: Vec<LocalAgent> = (0..50_000)
        .map(|i| agent(&format!("a{i}"), &exe, &[]))
        .collect();
    let body = serde_json::to_vec(&rows).unwrap();
    std::fs::write(dir.join(LOCAL_AGENTS_FILE), &body).unwrap();
    let t = Instant::now();
    let reg = with_local_agents(builtin_registry(), &dir);
    let took = t.elapsed();
    let n = reg.providers.len();
    eprintln!("r9: {} bytes, {n} providers, {took:?}", body.len());
    assert!(
        took < Duration::from_secs(1) || n < 1_000,
        "{n} providers after {took:?}"
    );
}

/// agents.json that is a FIFO (nothing ever writes it) must not hang the first registry read.
#[cfg(unix)]
#[test]
fn r10_an_agents_json_fifo_does_not_hang() {
    let (_d, dir) = tmp();
    let f = dir.join(LOCAL_AGENTS_FILE);
    let mut mk = std::process::Command::new("mkfifo");
    sequence_core::process::hide_console(&mut mk);
    let st = mk.arg(&f).status().unwrap();
    assert!(st.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let d2 = dir.clone();
    std::thread::spawn(move || {
        let n = with_local_agents(builtin_registry(), &d2).providers.len();
        let _ = tx.send(n);
    });
    let got = rx.recv_timeout(Duration::from_secs(3));
    assert!(
        got.is_ok(),
        "with_local_agents still blocked after 3 s on a FIFO agents.json"
    );
}

/// The doc on add_local_agent: "A file that is there but unreadable is left as it is and the add is refused."
#[cfg(unix)]
#[test]
fn r11_an_unreadable_agents_json_is_never_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let f = dir.join(LOCAL_AGENTS_FILE);
    let before = serde_json::to_vec(&[agent("First", &exe, &["--x"])]).unwrap();
    std::fs::write(&f, &before).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    let got = add_local_agent(builtin_registry(), &dir, agent("Second", &exe, &[]));
    // Read it back as it now is.
    let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644));
    let after = std::fs::read(&f).unwrap();
    assert!(got.is_err(), "the add went through: {got:?}");
    assert_eq!(
        String::from_utf8_lossy(&after),
        String::from_utf8_lossy(&before),
        "agents.json was replaced"
    );
}

/// Adds from two places at once both land (Api::agent_add_local is an associated fn any thread can call).
#[test]
fn r12_concurrent_adds_all_land() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let hs: Vec<_> = (0..16)
        .map(|i| {
            let (dir, exe) = (dir.clone(), exe.clone());
            std::thread::spawn(move || {
                add_local_agent(builtin_registry(), &dir, agent(&format!("n{i}"), &exe, &[]))
            })
        })
        .collect();
    let oks = hs
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|r| r.is_ok())
        .count();
    let kept: Vec<LocalAgent> =
        serde_json::from_slice(&std::fs::read(dir.join(LOCAL_AGENTS_FILE)).unwrap()).unwrap();
    assert_eq!(
        (oks, kept.len()),
        (16, 16),
        "adds that said Ok vs rows kept"
    );
}

/// The add writes the trimmed row, leaves no temp file, and the next read lists it.
#[test]
fn r13_add_round_trips() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let p = add_local_agent(
        builtin_registry(),
        &dir,
        agent("  My Agent ", &format!(" {exe} "), &["acp", "a b"]),
    )
    .unwrap();
    assert_eq!(p.id, "local-my-agent");
    let kept: Vec<LocalAgent> =
        serde_json::from_slice(&std::fs::read(dir.join(LOCAL_AGENTS_FILE)).unwrap()).unwrap();
    assert_eq!(kept, vec![agent("My Agent", &exe, &["acp", "a b"])]);
    assert!(!dir.join(format!("{LOCAL_AGENTS_FILE}.tmp")).exists());
    let reg = with_local_agents(builtin_registry(), &dir);
    assert_eq!(
        reg.provider("local-my-agent").unwrap().acp_args().unwrap(),
        ["acp", "a b"]
    );
}

/// Windows: the file dialog gives `C:\...\agent.exe`; detection must find that program so a run can start it.
/// (Not runnable on this Mac; kept to document the case.)
#[cfg(windows)]
#[test]
fn r14_windows_a_picked_exe_is_detected() {
    let (_d, dir) = tmp();
    let exe = dir.join("agent.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    let rows = vec![agent("Win", &exe.to_string_lossy(), &[])];
    std::fs::write(
        dir.join(LOCAL_AGENTS_FILE),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    let reg = with_local_agents(builtin_registry(), &dir);
    assert!(reg.provider("local-win").is_some());
    let found = sequence_core::detect::detect_in(&reg, &std::env::var("PATH").unwrap_or_default());
    assert!(found.iter().any(|f| f.kind == "local-win"), "{found:?}");
}

// ---------- Builder tests for the review fixes ----------

/// The Windows case of r14, run on every OS: an absolute `bin` is its own only candidate (never `agent.exe.exe`),
/// and a bare name is looked up in each PATH folder with the platform's endings.
#[test]
fn r15_an_absolute_program_is_its_own_candidate_on_every_os() {
    use sequence_core::detect::candidates;
    let dirs = vec![PathBuf::from("/d1"), PathBuf::from("/d2")];
    let abs = if cfg!(windows) {
        r"C:\x\agent.exe"
    } else {
        "/x/agent.exe"
    };
    for windows in [true, false] {
        assert_eq!(
            candidates(abs, &dirs, windows),
            vec![PathBuf::from(abs)],
            "windows={windows}"
        );
    }
    assert_eq!(
        candidates("claude", &dirs, true),
        [
            "/d1/claude.exe",
            "/d1/claude.cmd",
            "/d2/claude.exe",
            "/d2/claude.cmd"
        ]
        .map(PathBuf::from)
    );
    assert_eq!(
        candidates("claude", &dirs, false),
        ["/d1/claude", "/d2/claude"].map(PathBuf::from)
    );
}

/// Windows runs only .exe, .cmd, .bat and .com, in any case.
#[test]
fn r16_windows_runs_only_its_program_endings() {
    use sequence_core::detect::windows_runnable_name;
    for ok in ["a.exe", "A.EXE", "b.cmd", "c.Bat", "d.com"] {
        assert!(windows_runnable_name(Path::new(ok)), "{ok}");
    }
    for no in ["a", "a.sh", "a.txt", "a.exe.txt", "a.ps1", "exe"] {
        assert!(!windows_runnable_name(Path::new(no)), "{no}");
    }
}

/// Only the configured data folder is read: none set and no SEQUENCE_DATA means no agents.json at all, never
/// `~/.sequence`.
#[test]
fn r17_without_a_configured_folder_no_agents_json_is_read() {
    use sequence_core::providers::local_agents_dir_in;
    assert_eq!(local_agents_dir_in(None, None), None);
    assert_eq!(local_agents_dir_in(None, Some("".into())), None);
    assert_eq!(
        local_agents_dir_in(None, Some("/e".into())),
        Some(PathBuf::from("/e"))
    );
    assert_eq!(
        local_agents_dir_in(Some(PathBuf::from("/x")), Some("/e".into())),
        Some(PathBuf::from("/x"))
    );
}

/// A file over the size cap adds nothing and refuses the add in words; rows over the row cap are not listed and
/// the add is refused, leaving the file as it was.
#[test]
fn r18_size_and_row_caps() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    let f = dir.join(LOCAL_AGENTS_FILE);
    let n = builtin_registry().providers.len();
    let big = format!(
        r#"[{{"name":"Big","command":"{exe}","args":["{}"]}}]"#,
        "x".repeat(300 * 1024)
    );
    std::fs::write(&f, &big).unwrap();
    assert_eq!(
        with_local_agents(builtin_registry(), &dir).providers.len(),
        n
    );
    let e = add_local_agent(builtin_registry(), &dir, agent("Other", &exe, &[])).unwrap_err();
    assert!(e.contains("too large"), "{e}");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), big);
    let rows: Vec<LocalAgent> = (0..70)
        .map(|i| agent(&format!("a{i}"), &exe, &[]))
        .collect();
    let body = serde_json::to_vec(&rows).unwrap();
    std::fs::write(&f, &body).unwrap();
    assert_eq!(
        with_local_agents(builtin_registry(), &dir).providers.len(),
        n + 64
    );
    let e = add_local_agent(builtin_registry(), &dir, agent("Other", &exe, &[])).unwrap_err();
    assert!(e.contains("64"), "{e}");
    assert_eq!(std::fs::read(&f).unwrap(), body);
}

/// agents.json linked to a device is not a regular file: nothing is read from it and the add is refused.
#[cfg(unix)]
#[test]
fn r19_an_agents_json_linked_to_a_device_is_refused() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    std::os::unix::fs::symlink("/dev/zero", dir.join(LOCAL_AGENTS_FILE)).unwrap();
    let t = Instant::now();
    assert_eq!(
        with_local_agents(builtin_registry(), &dir).providers.len(),
        builtin_registry().providers.len()
    );
    let e = add_local_agent(builtin_registry(), &dir, agent("Other", &exe, &[])).unwrap_err();
    assert!(e.contains("not a file"), "{e}");
    assert!(t.elapsed() < Duration::from_secs(1));
}

/// A bad row in the file survives an add: the add appends, it never rewrites the rows it cannot read.
#[test]
fn r20_an_add_keeps_a_bad_row_as_it_was() {
    let (_d, dir) = tmp();
    let exe = program(&dir, "acp", true);
    std::fs::write(dir.join(LOCAL_AGENTS_FILE), r#"[{"name": 3}]"#).unwrap();
    add_local_agent(builtin_registry(), &dir, agent("Good", &exe, &[])).unwrap();
    let kept: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(dir.join(LOCAL_AGENTS_FILE)).unwrap()).unwrap();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], serde_json::json!({"name": 3}));
}
