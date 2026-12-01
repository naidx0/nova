//! Gemini CLI's `GEMINI_CLI_HOME` stands in for the person's home: the CLI keeps its files in `$GEMINI_CLI_HOME/.gemini`
//! (checked against gemini 0.70: a run with it set made `<it>/.gemini/` and its OAuth sign-in writes
//! `<it>/.gemini/oauth_creds.json`). An account's home is the folder Gemini signs in to, so an adopted `~/.gemini` must
//! hand Gemini `~`, and a signed-in account of its own (`<home>/.gemini/oauth_creds.json`) must read as signed in.
use seq_accounts::*;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqa-gem-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn var(env: &[(String, String)]) -> Option<String> {
    env.iter()
        .find(|(k, _)| k == "GEMINI_CLI_HOME")
        .map(|(_, v)| v.clone())
}

#[test]
fn the_adopted_gemini_home_hands_the_cli_the_folder_that_holds_dot_gemini() {
    let d = tmp("adopt");
    let home = d.join("home");
    std::fs::create_dir_all(home.join(".gemini")).unwrap();
    std::fs::write(home.join(".gemini/oauth_creds.json"), "").unwrap();
    let s = Accounts::open(d.join("data"), home.clone()).unwrap();
    let a = s.add("gemini", "Default", None, true).unwrap();
    assert_eq!(a.home, home.join(".gemini"));
    assert_eq!(
        var(&env_for(&a, &home)).map(PathBuf::from),
        Some(home.clone()),
        "never ~/.gemini/.gemini"
    );
    let st = s.status(&a.id, None).unwrap();
    assert_eq!(st.state, SignInState::SignedIn, "{}", st.detail);
}

#[test]
fn a_gemini_account_of_its_own_reads_its_sign_in_inside_dot_gemini() {
    let d = tmp("own");
    let home = d.join("home");
    let s = Accounts::open(d.join("data"), home.clone()).unwrap();
    let a = s.add("gemini", "Account 1", None, false).unwrap();
    assert_eq!(
        var(&env_for(&a, &home)).map(PathBuf::from),
        Some(a.home.clone())
    );
    assert_eq!(s.status(&a.id, None).unwrap().state, SignInState::SignedOut);
    std::fs::create_dir_all(a.home.join(".gemini")).unwrap();
    std::fs::write(a.home.join(".gemini/oauth_creds.json"), "").unwrap();
    let st = s.status(&a.id, None).unwrap();
    assert_eq!(st.state, SignInState::SignedIn, "{}", st.detail);
    assert_eq!(login_dir("gemini", &a.home), a.home.join(".gemini"));
    assert_eq!(
        login_dir("gemini", &home.join(".gemini")),
        home.join(".gemini")
    );
    assert_eq!(login_dir("codex", &a.home), a.home);
}
