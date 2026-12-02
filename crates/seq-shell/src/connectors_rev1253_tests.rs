//! Reviewer tests for PR #1253 (#1051), written from the review lenses before reading the builder's tests, adopted in
//! the PR. A child module of `seq_shell::connectors` so it reaches `catalog` and `connect` as Tools does.
//!
//! Contract change: no client IDs or client secrets; people connect a service through their agents. Nova's
//! own Sign in with Google is gone with its client, and its lenses (the client secret, the sign-in lifecycle, the scope)
//! with it. The migration of old pasted-token rows stays.
//!
//! No network leaves the process, and the vault is an in-memory recorder (no keychain item is read or written).

use super::*;
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors::Secrets as _;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

const OLD: &str = concat!("GOOGLE_", "ACCESS_TOKEN");

/// An in-memory credential store that records every item by `<id>/<key>`.
#[derive(Default)]
struct Rec {
    items: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl seq_vault::Store for Rec {
    fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
        Ok(self.items.lock().unwrap().get(&n.account).cloned())
    }
    fn put(&self, n: &seq_vault::Name, s: &[u8]) -> Result<(), seq_vault::VaultError> {
        self.items
            .lock()
            .unwrap()
            .insert(n.account.clone(), s.to_vec());
        Ok(())
    }
    fn delete(&self, n: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
        self.items.lock().unwrap().remove(&n.account);
        Ok(())
    }
}

impl Rec {
    fn val(&self, id: &str, key: &str) -> Option<String> {
        seq_vault::connector_load_from(self, id, key).unwrap()
    }
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        self.items.lock().unwrap().clone()
    }
}

/// The connector-secrets view of a [`Rec`], counting writes and deletes.
struct Sx<'a> {
    v: &'a Rec,
    puts: AtomicUsize,
    deletes: AtomicUsize,
}
fn sx(v: &Rec) -> Sx<'_> {
    Sx {
        v,
        puts: AtomicUsize::new(0),
        deletes: AtomicUsize::new(0),
    }
}
impl cx::Secrets for Sx<'_> {
    fn put(&self, id: &str, k: &str, val: &str) -> Result<(), String> {
        self.puts.fetch_add(1, Ordering::SeqCst);
        seq_vault::connector_store_in(self.v, id, k, val).map_err(e)
    }
    fn get(&self, id: &str, k: &str) -> Result<Option<String>, String> {
        seq_vault::connector_load_from(self.v, id, k).map_err(e)
    }
    fn delete(&self, id: &str, k: &str) -> Result<(), String> {
        self.deletes.fetch_add(1, Ordering::SeqCst);
        seq_vault::connector_delete_in(self.v, id, k).map_err(e)
    }
}

// ---- Lens 3: the migration of old pasted-token rows ----

/// Old Gmail and Drive rows move to the sign-in's variable and lose the dead pasted token (a sign-in token already
/// kept stays); a custom connector and a Notion row naming the old variable are untouched (row and value); a second
/// run (Tools, then Connect) changes nothing and deletes nothing.
#[test]
fn rev1253_the_migration_moves_only_google_rows_and_runs_once() {
    let s = sequence_core::Store::memory_db().unwrap();
    let v = Rec::default();
    let x = sx(&v);
    let env = |k: &str| cx::SecretKey {
        key: k.into(),
        place: cx::Place::Env,
    };
    let mut g = connect(&s, &x, "gmail", None, PROVIDERS).unwrap();
    g.secrets = vec![env(OLD), env(GOOGLE_TOKEN_VAR)];
    s.put_connector(&g).unwrap();
    x.put(&g.id, OLD, "ya29-pasted-gmail").unwrap();
    x.put(&g.id, GOOGLE_TOKEN_VAR, "ya29-signin-gmail").unwrap();
    let mut d = connect(&s, &x, "drive", None, PROVIDERS).unwrap();
    d.secrets = vec![env(OLD)];
    s.put_connector(&d).unwrap();
    x.put(&d.id, OLD, "ya29-pasted-drive").unwrap();
    let draft = Draft {
        name: "Mail Tool".into(),
        kind: cx::Kind::Stdio,
        command: "npx".into(),
        args: vec!["-y".into(), "some-gmail-server".into()],
        url: String::new(),
    };
    let sv = SecretValue {
        key: OLD.into(),
        place: cx::Place::Env,
        value: "custom-1253".into(),
    };
    let custom = cx::add(&s, &x, &draft, &[sv]).unwrap();
    let mut n = connect(&s, &x, "notion", Some("ntn-1253"), PROVIDERS).unwrap();
    n.secrets.push(env(OLD));
    s.put_connector(&n).unwrap();
    x.put(&n.id, OLD, "notion-old-1253").unwrap();
    let custom_before = serde_json::to_value(s.connector(&custom.id).unwrap()).unwrap();
    let notion_before = serde_json::to_value(s.connector(&n.id).unwrap()).unwrap();

    let rows = catalog(&s, &x, &[], "").unwrap();
    let keys = |id: &str| -> Vec<String> {
        let c = s.connector(id).unwrap().unwrap();
        c.secrets.iter().map(|k| k.key.clone()).collect()
    };
    assert_eq!(keys(&g.id), [GOOGLE_TOKEN_VAR]);
    assert_eq!(keys(&d.id), [GOOGLE_TOKEN_VAR]);
    assert_eq!(v.val(&g.id, OLD), None, "Gmail's pasted token went");
    assert_eq!(v.val(&d.id, OLD), None, "Drive's pasted token went");
    assert_eq!(
        v.val(&g.id, GOOGLE_TOKEN_VAR).as_deref(),
        Some("ya29-signin-gmail"),
        "the sign-in's token stays"
    );
    let st = |k: &str| rows.iter().find(|r| r.known.id == k).unwrap().state;
    assert_eq!(st("gmail"), ToolState::Connected);
    assert_eq!(st("drive"), ToolState::NeedsSignIn);
    assert_eq!(
        serde_json::to_value(s.connector(&custom.id).unwrap()).unwrap(),
        custom_before
    );
    assert_eq!(
        serde_json::to_value(s.connector(&n.id).unwrap()).unwrap(),
        notion_before
    );
    assert_eq!(v.val(&custom.id, OLD).as_deref(), Some("custom-1253"));
    assert_eq!(v.val(&n.id, OLD).as_deref(), Some("notion-old-1253"));

    let rows_once = crate::json_to_string(&s.connectors().unwrap()).unwrap();
    let vault_once = v.snapshot();
    let again = sx(&v);
    catalog(&s, &again, &[], "").unwrap();
    connect(&s, &again, "drive", None, PROVIDERS).unwrap();
    assert_eq!(
        again.deletes.load(Ordering::SeqCst),
        0,
        "a second run deletes nothing"
    );
    assert_eq!(
        again.puts.load(Ordering::SeqCst),
        0,
        "a second run writes no secret"
    );
    assert_eq!(
        crate::json_to_string(&s.connectors().unwrap()).unwrap(),
        rows_once
    );
    assert_eq!(v.snapshot(), vault_once);
}
