//! Reviewer probe for PR #1232: the PR says `forget_sign_in` now runs for every kind "so a stdio Google connector under
//! a reused id never finds an old grant". The refresh item goes; does the sign-in's access token (the variable the
//! server is given) go too?
use seq_shell::connectors::{catalog, connect, ToolState};
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors::{MemSecrets, Secrets, OAUTH_REFRESH_KEY};

#[test]
fn rev1232_a_reinstalled_gmail_never_finds_an_old_sign_ins_access_token() {
    let s = sequence_core::Store::memory_db().unwrap();
    let v = MemSecrets::default();
    // Left from an earlier Gmail under the same id (a sign-in that finished after a Remove, a refresh racing it).
    v.put("c-gmail", OAUTH_REFRESH_KEY, "rt-old-rev1232")
        .unwrap();
    v.put("c-gmail", GOOGLE_TOKEN_VAR, "ya29-old-rev1232")
        .unwrap();
    let c = connect(&s, &v, "gmail", None, &["claude"]).unwrap();
    assert_eq!(c.id, "c-gmail");
    assert_eq!(
        v.get("c-gmail", OAUTH_REFRESH_KEY).unwrap(),
        None,
        "the refresh item went"
    );
    let state = catalog(&s, &v, &[], "")
        .unwrap()
        .into_iter()
        .find(|r| r.known.id == "gmail")
        .unwrap()
        .state;
    assert_eq!(
        v.get("c-gmail", GOOGLE_TOKEN_VAR).unwrap(),
        None,
        "the old access token is still kept (row: {state:?})"
    );
    assert_eq!(state, ToolState::NeedsSignIn);
}
