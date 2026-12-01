//! The sign-in row of an installed CLI with no account yet (`<provider>-detected`) signs in; it used to fail with an
//! unknown account and no reason. Not unix-gated: it runs on the owner's Windows machine.
use seq_accounts::*;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqa-det-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn a_detected_row_adopts_the_cli_default_home_and_signs_in() {
    let d = tmp("adopt");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    assert!(s.list().unwrap().is_empty());
    let a = s.resolve_for_login("claude-detected").unwrap();
    assert_eq!(a.provider, "claude");
    assert!(
        a.imported,
        "the CLI's own home, so it also works outside Sequence"
    );
    assert_eq!(a.home, default_home("claude", &d.join("home")));
    let LoginFlow::Pty { argv, env } = s.login(&a.id, &a.provider).unwrap();
    assert_eq!(&argv[1..], ["auth", "login"]);
    // The CLI's own default home sets no CLAUDE_CONFIG_DIR: with it set, Claude Code keeps the login in another
    // Keychain entry than the one it reads without it (clean-machine pass, Nov 23).
    assert!(env.iter().all(|(k, _)| k != "CLAUDE_CONFIG_DIR"), "{env:?}");
    // Asking again reuses the account.
    assert_eq!(s.resolve_for_login("claude-detected").unwrap().id, a.id);
    assert_eq!(s.list().unwrap().len(), 1);
}

#[test]
fn only_a_known_provider_stand_in_resolves() {
    let d = tmp("neg");
    let s = Accounts::open(d.join("data"), d.join("home")).unwrap();
    for bad in ["nothing", "gh-detected", "acc_claude_gone", "-detected"] {
        let e = s.resolve_for_login(bad).unwrap_err();
        assert!(matches!(e, Error::NoAccount(_)), "{bad}: {e}");
    }
    assert!(s.list().unwrap().is_empty(), "a refused id creates nothing");
    assert_eq!(detected_provider("codex-detected"), Some("codex"));
    assert_eq!(detected_provider("gh-detected"), None);
}
