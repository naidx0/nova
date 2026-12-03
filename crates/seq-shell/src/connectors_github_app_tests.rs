//! No "add a token" after GitHub is connected: Nova signs in to GitHub with its own GitHub App (`github_app`); that
//! sign-in counts in Tools, in a chat's Connect card and when a Pilot calls the GitHub server. No keychain item is read or written (in-memory stores) and no network leaves the process.

use super::*;
use sequence_core::Store;

/// A kept GitHub App session whose token never expires, so `github_app::token` never asks GitHub to renew it.
fn signed_in_store(access: &str) -> seq_vault::MemStore {
    let m = seq_vault::MemStore::default();
    let session = json!({"access": access, "access_expires_ms": null, "refresh": null, "refresh_expires_ms": null});
    seq_vault::connector_store_in(&m, "github-app", "session", &session.to_string()).unwrap();
    m
}

fn github(rows: &[CatalogRow]) -> &CatalogRow {
    rows.iter().find(|r| r.known.id == GITHUB).unwrap()
}

#[test]
fn a_github_sign_in_connects_the_github_row_with_no_token() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    let made = github_by_app(&s, &v, true, PROVIDERS)
        .unwrap()
        .expect("the sign-in installs GitHub");
    assert!(
        made.secrets.is_empty(),
        "no token of its own: {:?}",
        made.secrets
    );
    let rows = catalog_from(
        &s.connectors().unwrap(),
        &Limits::default(),
        &v,
        &[],
        "",
        true,
    )
    .unwrap();
    assert_eq!(
        (github(&rows).state, github(&rows).connector.as_deref()),
        (ToolState::Connected, Some(made.id.as_str()))
    );
    // Every Pilot gets it, with no header secret to load: the app's bridge sends the sign-in's token.
    let all = s.connectors().unwrap();
    for p in PROVIDERS {
        let on = cx::for_run(&all, p, None, 0);
        let l = on
            .iter()
            .find(|c| c.id == made.id)
            .expect("on for every Pilot");
        let args = cx::launch(l, "seqd", "sock", Some("r1")).args.join(" ");
        assert!(!args.contains("--header"), "{p}: {args}");
    }
    assert!(
        github_by_app(&s, &v, true, PROVIDERS).unwrap().is_none(),
        "installed once"
    );
}

#[test]
fn signed_out_the_row_waits_for_the_sign_in_and_connect_says_so() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    assert!(github_by_app(&s, &v, false, PROVIDERS).unwrap().is_none());
    let e = connect_with(&s, &v, GITHUB, None, PROVIDERS, false).unwrap_err();
    assert_eq!(e, GITHUB_SIGN_IN);
    connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    let rows = catalog_from(
        &s.connectors().unwrap(),
        &Limits::default(),
        &v,
        &[],
        "",
        false,
    )
    .unwrap();
    assert_eq!(
        github(&rows).state,
        ToolState::NeedsSignIn,
        "signed out since"
    );
}

#[test]
fn the_bridge_sends_the_sign_ins_live_token() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    let c = connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    let h = header_secrets(&signed_in_store("ghu_fake_tools"), &c).unwrap();
    assert_eq!(
        h,
        vec![(
            "Authorization".to_string(),
            "Bearer ghu_fake_tools".to_string()
        )]
    );
    let e = header_secrets(&seq_vault::MemStore::default(), &c).unwrap_err();
    assert_eq!(e, GITHUB_SIGN_IN);
}

#[test]
fn a_removed_row_stays_removed_until_connect() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    github_by_app(&s, &v, true, PROVIDERS).unwrap().unwrap();
    assert!(forget(&s, &v, GITHUB).unwrap().is_some());
    assert!(
        github_by_app(&s, &v, true, PROVIDERS).unwrap().is_none(),
        "the person removed it"
    );
    connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    forget(&s, &v, GITHUB).unwrap();
    connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    assert_eq!(s.connectors().unwrap().len(), 1);
}

#[test]
fn a_pasted_token_replaces_the_sign_in_on_that_row() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    let c = connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    let c2 = connect_with(&s, &v, GITHUB, Some("ghp_fake_pasted"), PROVIDERS, true).unwrap();
    assert_eq!(c.id, c2.id);
    assert!(!by_github_app(&c2));
    let m = seq_vault::MemStore::default();
    seq_vault::connector_store_in(&m, &c2.id, "Authorization", "Bearer ghp_fake_pasted").unwrap();
    assert_eq!(
        header_secrets(&m, &c2).unwrap()[0].1,
        "Bearer ghp_fake_pasted"
    );
}

#[test]
fn a_chat_connect_card_is_not_posted_while_signed_in() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    assert!(
        !connector_for_setting(&s, &v, GITHUB, true).unwrap().1,
        "not installed, signed in"
    );
    assert!(connector_for_setting(&s, &v, GITHUB, false).unwrap().1);
    connect_with(&s, &v, GITHUB, None, PROVIDERS, true).unwrap();
    assert!(
        !connector_for_setting(&s, &v, GITHUB, true).unwrap().1,
        "installed, signed in"
    );
    assert!(
        connector_for_setting(&s, &v, GITHUB, false).unwrap().1,
        "installed, signed out"
    );
}
