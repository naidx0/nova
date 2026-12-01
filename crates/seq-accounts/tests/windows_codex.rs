//! Walk r6, 21 (Windows PC): "90 days, no Codex usage is obviously false. It's tracking wrong on my Windows computer".
//! Connecting Codex tries the CLI's own home first (`providers::find_login`: `detect`, then `add(.., true)`), and usage
//! reads only the homes of accounts Nova holds. Both looked in `<profile>\.codex` even when `CODEX_HOME` moved the home,
//! so the CLI's transcripts were never read. Its own binary: it sets `CODEX_HOME`.

use seq_accounts::Accounts;

#[test]
fn the_codex_home_is_where_codex_keeps_it_on_a_windows_profile() {
    let root = std::env::temp_dir().join(format!("seqa-win-codex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // A Windows profile laid out as `C:\Users\owner`, with Codex's threads under `.codex\sessions`.
    let profile = root.join("Users").join("owner");
    std::fs::create_dir_all(profile.join(".codex").join("sessions")).unwrap();
    std::env::remove_var("CODEX_HOME");
    let accounts = Accounts::open(root.join("data-1"), &profile).unwrap();
    let found = accounts.detect().found;
    assert!(
        found
            .iter()
            .any(|f| f.provider == "codex" && f.home == profile.join(".codex")),
        "control, the profile's .codex: {found:?}"
    );
    assert_eq!(
        accounts.add("codex", "Default", None, true).unwrap().home,
        profile.join(".codex")
    );

    // `CODEX_HOME` moves the home (`D:\codex` here): the CLI reads it there, and so does Nova.
    let moved = root.join("D").join("codex");
    std::fs::create_dir_all(moved.join("sessions")).unwrap();
    std::env::set_var("CODEX_HOME", &moved);
    let accounts = Accounts::open(root.join("data-2"), &profile).unwrap();
    let found = accounts.detect().found;
    assert!(
        found
            .iter()
            .any(|f| f.provider == "codex" && f.home == moved),
        "detected at CODEX_HOME: {found:?}"
    );
    assert!(accounts.detect().searched.contains(&moved));
    let codex = accounts.add("codex", "Default", None, true).unwrap();
    assert_eq!(
        codex.home, moved,
        "the adopted home is the one Codex writes to"
    );
    assert_eq!(
        accounts.add("claude", "Default", None, true).unwrap().home,
        profile.join(".claude"),
        "only Codex reads CODEX_HOME"
    );
    std::env::remove_var("CODEX_HOME");
    let _ = std::fs::remove_dir_all(&root);
}
