// Reviewer test for PR 1254 (#1034), C6: removing a key account when the credential store refuses the delete.
// Copied to crates/seq-accounts/tests/ in the throwaway review checkout. In-memory store only; no keychain.
#![cfg(unix)]
use seq_accounts::*;
use std::sync::Arc;

/// An obvious placeholder, never a key.
const KEY: &str = "placeholder-not-a-key-1254-remove";

/// A store that keeps and reads items but refuses every delete (a locked keychain, a denied prompt).
struct NoDelete(Arc<seq_vault::MemStore>);
impl seq_vault::Store for NoDelete {
    fn get(
        &self,
        n: &seq_vault::Name,
    ) -> std::result::Result<Option<Vec<u8>>, seq_vault::VaultError> {
        self.0.get(n)
    }
    fn put(&self, n: &seq_vault::Name, s: &[u8]) -> std::result::Result<(), seq_vault::VaultError> {
        self.0.put(n, s)
    }
    fn delete(&self, _: &seq_vault::Name) -> std::result::Result<(), seq_vault::VaultError> {
        Err(seq_vault::VaultError::Locked(
            "the keychain is locked".into(),
        ))
    }
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("rev1254-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn a_removal_the_store_refuses_never_orphans_the_key() {
    // Fail closed: should anything reach for the default store, it is a throwaway profile, never the OS keychain.
    let d = tmp("orphan");
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", d.join("profile"));
    let mem = Arc::new(seq_vault::MemStore::default());
    let s = Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(NoDelete(mem.clone())));
    let a = s.add_key("claude", "Key", Key::from(KEY)).unwrap();
    let kept = || seq_vault::connector_load_from(&*mem, "endpoint-1", "PROXY_KEY").unwrap();
    assert_eq!(
        kept().as_deref(),
        Some(KEY),
        "control: the key is kept under endpoint-1"
    );

    let first = s.remove(&a.id);
    assert!(
        first.is_err(),
        "control: the store refused the delete, and the removal says so"
    );
    let listed = s.get(&a.id).is_ok();
    // Either the account stays (so Remove can be tried again) or its key is gone. Never: no account, key still kept.
    assert!(
        listed || kept().is_none(),
        "the removal failed halfway: the account row is gone (listed={listed}) while the key is still in the store"
    );

    // And a second try reaches the store again.
    let _ = s.remove(&a.id);
    assert!(
        kept().is_none() || s.get(&a.id).is_ok(),
        "a retry leaves the key orphaned for good"
    );
    let _ = std::fs::remove_dir_all(&d);
}
