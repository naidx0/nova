use seq_accounts::Accounts;
use std::path::PathBuf;

#[test]
fn adopts_detected_default_logins_once_without_copying_or_switching() {
    let root = std::env::temp_dir().join(format!("seqa-adopt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
    std::fs::write(home.join(".claude/.credentials.json"), "opaque fixture").unwrap();
    std::fs::write(home.join(".codex/auth.json"), "opaque fixture").unwrap();
    std::fs::write(home.join(".pi/agent/auth.json"), "opaque fixture").unwrap();

    let accounts = Accounts::open(root.join("data"), &home).unwrap();
    let first = accounts.adopt_detected_defaults().unwrap();
    assert_eq!(
        first
            .iter()
            .map(|a| a.provider.as_str())
            .collect::<Vec<_>>(),
        ["claude", "codex", "pi"]
    );
    assert!(first.iter().all(|a| a.imported));
    assert!(first
        .iter()
        .any(|a| a.home == PathBuf::from(&home).join(".claude")));
    assert_eq!(accounts.adopt_detected_defaults().unwrap().len(), 0);
    assert_eq!(accounts.list().unwrap().len(), 3);
    assert!(home.join(".codex/auth.json").is_file());
    let pi = first.iter().find(|a| a.provider == "pi").unwrap();
    assert_eq!(pi.home, home.join(".pi/agent"));
    assert!(seq_accounts::env_for(pi, &home).contains(&(
        "PI_CODING_AGENT_DIR".into(),
        pi.home.to_string_lossy().into_owned()
    )));
    let _ = std::fs::remove_dir_all(root);
}

/// Claude Code picks its macOS Keychain entry by `CLAUDE_CONFIG_DIR`: set at all, even to `~/.claude`, it reads another
/// entry and the person's own sign-in reads as signed out (clean-machine pass, Nov 23). The adopted default home sets
/// nothing, so the CLI uses its own sign-in; an account of its own still gets its folder.
#[test]
fn the_adopted_claude_home_sets_no_config_dir() {
    let root = std::env::temp_dir().join(format!("seqa-adopt-claude-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let accounts = Accounts::open(root.join("data"), &home).unwrap();
    let adopted = accounts.add("claude", "Default", None, true).unwrap();
    assert_eq!(adopted.home, home.join(".claude"));
    let var = |a: &seq_accounts::Account| {
        seq_accounts::env_for(a, &home)
            .into_iter()
            .find(|(k, _)| k == "CLAUDE_CONFIG_DIR")
            .map(|(_, v)| v)
    };
    assert_eq!(var(&adopted), None, "the CLI's own Keychain entry");
    // Node's `os.homedir()` reads USERPROFILE on Windows: HOME there would leave Claude on the inherited home.
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    assert!(
        seq_accounts::env_for(&adopted, &home)
            .contains(&(key.into(), home.to_string_lossy().into_owned())),
        "it reads its default home under the person's own home folder"
    );
    let own = accounts.add("claude", "Work", None, false).unwrap();
    assert_eq!(var(&own), Some(own.home.to_string_lossy().into_owned()));
    let _ = std::fs::remove_dir_all(root);
}

/// Review 12: Max's Claude account read "Default" where its plan is Max. The plan is what the CLI's own status says
/// (`claude auth status --json`, no token read), and the account row carries it.
#[cfg(unix)]
#[test]
fn the_adopted_claude_account_shows_the_plan_its_status_reports() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("seqa-adopt-plan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let fake = root.join("claude");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho '{\"loggedIn\":true,\"authMethod\":\"claude.ai\",\"email\":\"max@example.com\",\"subscriptionType\":\"max\"}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let accounts = Accounts::open(root.join("data"), &home).unwrap();
    let a = accounts.add("claude", "Default", None, true).unwrap();
    accounts.status(&a.id, Some(&fake)).unwrap();
    let row = accounts
        .by_provider()
        .unwrap()
        .into_iter()
        .flat_map(|p| p.accounts)
        .find(|r| r.id == a.id)
        .unwrap();
    assert_eq!(row.plan.as_deref(), Some("Max"));
    assert_eq!(row.state(), "Max", "one state, the plan");
    let _ = std::fs::remove_dir_all(root);
}
