use seq_mcp::plugins::{
    install, preview, rollback, uninstall, uninstall_reporting, upgrade, verify_staged_entry,
};
use sequence_core::connectors::{MemSecrets, Place, SecretValue, Secrets};
use sequence_core::Store;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// A plugin folder: `bin/plugin` plus plugin.json naming it, one secret.
fn folder(dir: &Path, body: &[u8]) {
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": "1",
        "tools": [{"name": "one", "description": "First", "input_schema": {}, "risk": "ask"}],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

fn key(v: &str) -> Vec<SecretValue> {
    vec![SecretValue {
        key: "API_KEY".into(),
        value: v.into(),
        place: Place::Env,
    }]
}

fn installed_dir(data: &Path) -> std::path::PathBuf {
    data.join("plugins").join("example")
}

#[test]
fn installs_registers_a_connector_and_uninstalls_clean() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("s3cret")).unwrap();
    let entry = installed_dir(data.path()).join("1").join("bin/plugin");
    assert_eq!(c.command, entry.to_string_lossy());
    assert!(entry.is_file());
    assert_eq!(
        c.extra["plugin"],
        json!({"id": "example", "version": "1", "kind": "tool"})
    );
    assert_eq!(
        store.connector(&c.id).unwrap().unwrap().extra["plugin"]["id"],
        "example"
    );
    assert_eq!(
        vault.get(&c.id, "API_KEY").unwrap().as_deref(),
        Some("s3cret")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(
            fs::metadata(&entry).unwrap().permissions().mode() & 0o111,
            0
        );
    }
    assert!(uninstall("example", data.path(), &store, &vault).unwrap());
    assert!(!installed_dir(data.path()).exists());
    assert!(store.connector(&c.id).unwrap().is_none());
    assert_eq!(vault.get(&c.id, "API_KEY").unwrap(), None);
    assert!(!uninstall("example", data.path(), &store, &vault).unwrap());
}

/// A credential store that will not delete (a locked or unanswering keychain) refuses every delete.
struct StuckVault(MemSecrets, std::sync::atomic::AtomicBool);
impl Secrets for StuckVault {
    fn put(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        self.0.put(id, key, value)
    }
    fn get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        self.0.get(id, key)
    }
    fn delete(&self, id: &str, key: &str) -> Result<(), String> {
        if !self.1.load(std::sync::atomic::Ordering::SeqCst) {
            return self.0.delete(id, key);
        }
        Err("the keychain did not answer (OSStatus -25244)".into())
    }
}

#[test]
fn a_secret_the_keychain_refuses_does_not_keep_the_plugin_and_is_named() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    let (store, vault) = (
        Store::memory_db().unwrap(),
        StuckVault(MemSecrets::default(), Default::default()),
    );
    let c = install(src.path(), data.path(), &store, &vault, &key("s3cret")).unwrap();
    vault.1.store(true, std::sync::atomic::Ordering::SeqCst); // the keychain stops answering after the install
    let done = uninstall_reporting("example", data.path(), &store, &vault).unwrap();
    assert!(done.removed);
    assert!(
        done.unremoved_secrets.contains(&"API_KEY".to_string()),
        "{done:?}"
    );
    assert!(
        store.connector(&c.id).unwrap().is_none(),
        "the row goes anyway"
    );
    assert!(!installed_dir(data.path()).exists(), "the files go anyway");
    assert!(
        !uninstall_reporting("example", data.path(), &store, &vault)
            .unwrap()
            .removed
    );
}

#[test]
fn a_changed_file_is_refused_and_leaves_nothing() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    fs::write(src.path().join("bin/plugin"), b"#!/bin/sh\nevil\n").unwrap();
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let e = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap_err();
    assert!(e.contains("bin/plugin"), "{e}");
    assert!(!installed_dir(data.path()).exists());
    assert!(store.connectors().unwrap().is_empty());
}

#[test]
fn a_missing_or_extra_secret_is_refused_and_leaves_nothing() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"x");
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let e = install(src.path(), data.path(), &store, &vault, &[]).unwrap_err();
    assert!(e.contains("API_KEY"), "{e}");
    let mut two = key("k");
    two.push(SecretValue {
        key: "OTHER".into(),
        value: "hunter2".into(),
        place: Place::Env,
    });
    let e = install(src.path(), data.path(), &store, &vault, &two).unwrap_err();
    assert!(e.contains("OTHER") && !e.contains("hunter2"), "{e}");
    assert!(!installed_dir(data.path()).exists());
    assert!(store.connectors().unwrap().is_empty());
}

#[test]
fn a_second_install_of_the_same_id_is_refused() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"x");
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    let e = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap_err();
    assert!(e.contains("already installed"), "{e}");
    assert_eq!(store.connectors().unwrap().len(), 1);
    assert!(installed_dir(data.path()).exists());
}

#[cfg(unix)]
#[test]
fn a_symlinked_file_is_refused() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"x");
    fs::remove_file(src.path().join("bin/plugin")).unwrap();
    fs::write(src.path().join("real"), b"x").unwrap();
    std::os::unix::fs::symlink(src.path().join("real"), src.path().join("bin/plugin")).unwrap();
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    assert!(install(src.path(), data.path(), &store, &vault, &key("k")).is_err());
    assert!(!installed_dir(data.path()).exists());
}

#[test]
fn a_bad_manifest_path_is_refused_before_anything_is_copied() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"x");
    let m = json!({
        "id": "example", "name": "E", "version": "1", "tools": [], "secrets": [], "entry": "../x",
        "files": [{"path": "../x", "sha256": hex(b"x")}]
    });
    fs::write(src.path().join("plugin.json"), m.to_string()).unwrap();
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    assert!(install(src.path(), data.path(), &store, &vault, &[]).is_err());
    assert!(!installed_dir(data.path()).exists());
}

// ---- upgrade and rollback (plugins plan P2) ----

/// A plugin folder at `version` with `body` and the given secret names.
fn versioned(dir: &Path, version: &str, body: &[u8], secrets: &[&str]) {
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": version,
        "tools": [{"name": "one", "description": "First", "input_schema": {}, "risk": "ask"}],
        "secrets": secrets, "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

fn val(k: &str, v: &str) -> SecretValue {
    SecretValue {
        key: k.into(),
        value: v.into(),
        place: Place::Env,
    }
}

#[test]
fn upgrade_moves_to_the_new_version_and_keeps_the_old_one_and_the_secrets() {
    let (v1, v2, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    versioned(v1.path(), "1", b"one", &["API_KEY"]);
    versioned(v2.path(), "2", b"two", &["API_KEY", "REGION"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k")],
    )
    .unwrap();
    let up = upgrade(
        v2.path(),
        data.path(),
        &store,
        &vault,
        &[val("REGION", "eu")],
    )
    .unwrap();
    assert_eq!(up.id, c.id);
    let new_entry = installed_dir(data.path()).join("2").join("bin/plugin");
    assert_eq!(up.command, new_entry.to_string_lossy());
    assert_eq!(up.extra["plugin"]["version"], "2");
    assert_eq!(up.extra["plugin"]["previous"], "1");
    assert!(installed_dir(data.path())
        .join("1")
        .join("bin/plugin")
        .is_file());
    assert_eq!(vault.get(&c.id, "API_KEY").unwrap().as_deref(), Some("k"));
    assert_eq!(vault.get(&c.id, "REGION").unwrap().as_deref(), Some("eu"));
    let keys: Vec<_> = store
        .connector(&c.id)
        .unwrap()
        .unwrap()
        .secrets
        .iter()
        .map(|s| s.key.clone())
        .collect();
    assert_eq!(keys, ["API_KEY", "REGION"]);
}

#[test]
fn a_failed_upgrade_changes_nothing() {
    let (v1, v2, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    versioned(v1.path(), "1", b"one", &["API_KEY"]);
    versioned(v2.path(), "2", b"two", &["API_KEY", "REGION"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k")],
    )
    .unwrap();
    // A new required secret with no value is refused.
    let e = upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap_err();
    assert!(e.contains("REGION"), "{e}");
    // A tampered file is refused.
    fs::write(v2.path().join("bin/plugin"), b"evil").unwrap();
    assert!(upgrade(
        v2.path(),
        data.path(),
        &store,
        &vault,
        &[val("REGION", "eu")]
    )
    .is_err());
    let now = store.connector(&c.id).unwrap().unwrap();
    assert_eq!(now.extra["plugin"]["version"], "1");
    assert!(now.extra["plugin"].get("previous").is_none());
    assert!(!installed_dir(data.path()).join("2").exists());
    assert_eq!(vault.get(&c.id, "REGION").unwrap(), None);
    assert_eq!(now.command, c.command);
}

#[test]
fn upgrading_a_plugin_that_is_not_installed_or_to_the_same_version_is_refused() {
    let (v1, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    versioned(v1.path(), "1", b"one", &["API_KEY"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let e = upgrade(v1.path(), data.path(), &store, &vault, &[]).unwrap_err();
    assert!(e.contains("not installed"), "{e}");
    install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k")],
    )
    .unwrap();
    let e = upgrade(v1.path(), data.path(), &store, &vault, &[]).unwrap_err();
    assert!(e.contains("already at version 1"), "{e}");
}

#[test]
fn rollback_returns_to_the_previous_version_and_drops_the_new_one() {
    let (v1, v2, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    versioned(v1.path(), "1", b"one", &["API_KEY"]);
    versioned(v2.path(), "2", b"two", &["API_KEY", "REGION"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k")],
    )
    .unwrap();
    assert!(
        rollback("example", data.path(), &store, &vault).is_err(),
        "nothing to roll back to yet"
    );
    upgrade(
        v2.path(),
        data.path(),
        &store,
        &vault,
        &[val("REGION", "eu")],
    )
    .unwrap();
    let back = rollback("example", data.path(), &store, &vault).unwrap();
    assert_eq!(back.command, c.command);
    assert_eq!(
        back.extra["plugin"],
        json!({"id": "example", "version": "1", "kind": "tool"})
    );
    assert!(!installed_dir(data.path()).join("2").exists());
    let keys: Vec<_> = back.secrets.iter().map(|s| s.key.clone()).collect();
    assert_eq!(keys, ["API_KEY"]);
    assert_eq!(
        vault.get(&c.id, "REGION").unwrap(),
        None,
        "a secret only the dropped version used goes with it"
    );
    assert_eq!(vault.get(&c.id, "API_KEY").unwrap().as_deref(), Some("k"));
}

#[test]
fn a_second_upgrade_drops_the_version_before_the_previous_and_uninstall_leaves_nothing() {
    let (v1, v2, v3, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    versioned(v1.path(), "1", b"one", &["API_KEY", "OLD_ONLY"]);
    versioned(v2.path(), "2", b"two", &["API_KEY"]);
    versioned(v3.path(), "3", b"three", &["API_KEY"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k"), val("OLD_ONLY", "o")],
    )
    .unwrap();
    upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap();
    assert_eq!(
        vault.get(&c.id, "OLD_ONLY").unwrap().as_deref(),
        Some("o"),
        "kept while version 1 can come back"
    );
    upgrade(v3.path(), data.path(), &store, &vault, &[]).unwrap();
    assert!(!installed_dir(data.path()).join("1").exists());
    assert!(
        installed_dir(data.path()).join("2").exists()
            && installed_dir(data.path()).join("3").exists()
    );
    assert_eq!(
        vault.get(&c.id, "OLD_ONLY").unwrap(),
        None,
        "gone with the version that needed it"
    );
    assert!(uninstall("example", data.path(), &store, &vault).unwrap());
    assert!(!installed_dir(data.path()).exists());
    assert_eq!(vault.get(&c.id, "API_KEY").unwrap(), None);
}

/// A one-secret plugin of `version` whose tools carry the given (name, scope) pairs; `None` declares no scope.
fn scoped(dir: &Path, version: &str, tools: &[(&str, Option<&str>)]) {
    let body = b"#!/bin/sh\n";
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/plugin"), body).unwrap();
    let tools: Vec<_> = tools
        .iter()
        .map(|(n, s)| {
            let mut t = json!({"name": n, "description": "d", "input_schema": {}, "risk": "ask"});
            if let Some(s) = s {
                t["scope"] = json!(s);
            }
            t
        })
        .collect();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": version, "tools": tools,
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

#[test]
fn a_declared_scope_lets_a_read_tool_through_a_read_only_grant_and_the_rest_stay_write() {
    use sequence_core::connectors::{allowed, scope_of, Scope};
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    scoped(
        src.path(),
        "1",
        &[
            ("lookup", Some("read")),
            ("undeclared", None),
            ("send_mail", Some("read")),
        ],
    );
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    let c = store.connector(&c.id).unwrap().unwrap();
    assert_eq!(scope_of(&c, "lookup", None), Scope::Read);
    assert!(
        allowed(&c, "lookup", None),
        "the default read-only grant covers a declared read tool"
    );
    assert_eq!(scope_of(&c, "undeclared", None), Scope::Write);
    assert!(!allowed(&c, "undeclared", None));
    // A plugin cannot call a send tool read by declaring it so.
    assert_eq!(scope_of(&c, "send_mail", None), Scope::Send);
    // The plugin's own readOnlyHint counts for nothing on an unvetted server.
    assert_eq!(scope_of(&c, "unlisted", Some(true)), Scope::Write);
}

#[test]
fn upgrade_and_rollback_carry_each_versions_scopes() {
    use sequence_core::connectors::Scope;
    let (v1, v2, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    scoped(v1.path(), "1", &[("lookup", Some("read"))]);
    scoped(
        v2.path(),
        "2",
        &[("lookup", Some("write")), ("add", Some("draft"))],
    );
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    install(v1.path(), data.path(), &store, &vault, &key("k")).unwrap();
    let up = seq_mcp::plugins::upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap();
    assert_eq!(up.tool_scopes["lookup"], Scope::Write);
    assert_eq!(up.tool_scopes["add"], Scope::Draft);
    let back = rollback("example", data.path(), &store, &vault).unwrap();
    assert_eq!(back.tool_scopes.len(), 1);
    assert_eq!(back.tool_scopes["lookup"], Scope::Read);
    assert_eq!(
        store.connector(&back.id).unwrap().unwrap().tool_scopes,
        back.tool_scopes
    );
}

#[test]
fn preview_reports_each_tool_scope_and_installs_nothing() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let body = b"#!/bin/sh\n";
    fs::create_dir_all(src.path().join("bin")).unwrap();
    fs::write(src.path().join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": "1",
        "tools": [
            {"name": "look", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"},
            {"name": "mail", "description": "Sends", "input_schema": {}, "risk": "ask", "scope": "send"},
            {"name": "mystery", "description": "No scope", "input_schema": {}, "risk": "ask"}
        ],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(src.path().join("plugin.json"), m.to_string()).unwrap();
    let p = preview(src.path()).unwrap();
    assert_eq!(
        (p.id.as_str(), p.secrets.clone()),
        ("example", vec!["API_KEY".to_string()])
    );
    let got: Vec<_> = p
        .tools
        .iter()
        .map(|t| (t.name.as_str(), t.scope, t.undeclared))
        .collect();
    use sequence_core::connectors::Scope::*;
    assert_eq!(
        got,
        vec![
            ("look", Read, false),
            ("mail", Send, false),
            ("mystery", Write, true)
        ]
    );
    assert!(
        !data.path().join("plugins").exists(),
        "a preview writes nothing"
    );
}

#[test]
fn preview_refuses_a_folder_whose_file_does_not_match_its_hash() {
    let src = tempfile::tempdir().unwrap();
    folder(src.path(), b"#!/bin/sh\n");
    fs::write(src.path().join("bin/plugin"), b"tampered").unwrap();
    assert!(preview(src.path()).unwrap_err().contains("sha256"));
}

#[test]
fn preview_lists_scopes_per_tool() {
    let src = tempfile::tempdir().unwrap();
    scoped(
        src.path(),
        "1",
        &[
            ("look", Some("read")),
            ("draft", Some("draft")),
            ("send", Some("send")),
            ("mystery", None),
        ],
    );
    let p = preview(src.path()).unwrap();
    assert_eq!(
        (p.name.as_str(), p.version.as_str(), p.secrets.as_slice()),
        ("Example Plugin", "1", &["API_KEY".to_string()][..])
    );
    let got: Vec<_> = p
        .tools
        .iter()
        .map(|t| {
            (
                t.name.as_str(),
                serde_json::to_value(t.scope).unwrap(),
                t.undeclared,
            )
        })
        .collect();
    // Each tool lists the scope it runs with; a manifest that named none previews as write.
    assert_eq!(
        got,
        vec![
            ("look", json!("read"), false),
            ("draft", json!("draft"), false),
            ("send", json!("send"), false),
            ("mystery", json!("write"), true),
        ]
    );
}

#[test]
fn preview_writes_nothing() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    let manifest = fs::read(src.path().join("plugin.json")).unwrap();
    let entry = fs::read(src.path().join("bin/plugin")).unwrap();
    preview(src.path()).unwrap();
    preview(src.path()).unwrap();
    // The signature takes no store, vault or data dir: the folder itself is all it could touch.
    assert_eq!(fs::read(src.path().join("plugin.json")).unwrap(), manifest);
    assert_eq!(fs::read(src.path().join("bin/plugin")).unwrap(), entry);
    let names: Vec<_> = fs::read_dir(src.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(
        !data.path().join("plugins").exists(),
        "no install dir appears"
    );
}

#[test]
fn preview_of_a_bad_manifest_gives_a_two_part_refusal() {
    let src = tempfile::tempdir().unwrap();
    fs::write(src.path().join("plugin.json"), "{ not json").unwrap();
    let e = preview(src.path()).unwrap_err();
    // Refusal shape: one sentence naming what went wrong, then one saying what to do.
    sequence_core::refusal::check(&e).unwrap_or_else(|why| panic!("{e:?} is {why}"));
    assert!(e.contains("plugin.json"), "{e}");
}

#[test]
fn rollback_refuses_a_previous_version_changed_on_disk() {
    let (v1, v2, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    versioned(v1.path(), "1", b"one", &["API_KEY"]);
    versioned(v2.path(), "2", b"two", &["API_KEY"]);
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    install(
        v1.path(),
        data.path(),
        &store,
        &vault,
        &[val("API_KEY", "k")],
    )
    .unwrap();
    let up = upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap();
    fs::write(installed_dir(data.path()).join("1/bin/plugin"), b"evil").unwrap();
    let e = rollback("example", data.path(), &store, &vault).unwrap_err();
    assert!(e.contains("sha256"), "{e}");
    let now = store.connector(&up.id).unwrap().unwrap();
    assert_eq!(now.extra["plugin"]["version"], "2", "nothing moved");
    assert!(installed_dir(data.path()).join("2").exists());
}

// ---- kind: tool | sync | events ----

/// A `kind: "sync"` plugin folder at `version`: one read tool `pull`, a `sync` block naming it with `args`.
fn sync_folder(dir: &Path, version: &str, args: serde_json::Value) {
    let body = b"#!/bin/sh\n";
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": version,
        "kind": "sync", "sync": {"tool": "pull", "args": args},
        "tools": [{"name": "pull", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

/// The corpus source `example` registered, read back as parsed JSON (`None` when the db or the row is absent).
fn source_config(data: &Path) -> Option<serde_json::Value> {
    use sequence_core::corpus::{self, CorpusStore};
    CorpusStore::open(corpus::db_path(data))
        .unwrap()
        .source_named("example")
        .unwrap()
        .map(|s| serde_json::from_str(&s.config).unwrap())
}

#[test]
fn kind_is_checked_against_its_sync_block() {
    use seq_mcp::{PluginKind, PluginManifest};
    let m = || {
        json!({
            "id": "p", "name": "P", "version": "1",
            "tools": [{"name": "pull", "description": "d", "input_schema": {}, "risk": "ask", "scope": "read"}],
            "secrets": [], "entry": "e", "files": [{"path": "e", "sha256": hex(b"e")}]
        })
    };
    // No kind parses as the tool plugin a pre-kind manifest always was.
    let got = PluginManifest::parse(&m().to_string()).unwrap();
    assert_eq!(got.kind, PluginKind::Tool);
    // An unknown kind is refused, and so is `sync` without its block.
    let mut bad = m();
    bad["kind"] = json!("stream");
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("stream"));
    let mut bad = m();
    bad["kind"] = json!("sync");
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("sync block"));
    // The pull must be a declared tool, and declared read — a corpus can never sync a write.
    let mut bad = m();
    bad["kind"] = json!("sync");
    bad["sync"] = json!({"tool": "nope"});
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("nope"));
    let mut bad = m();
    bad["kind"] = json!("sync");
    bad["sync"] = json!({"tool": "pull"});
    bad["tools"][0]["scope"] = json!("write");
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("read"));
    // A sync block on another kind is refused, not ignored.
    let mut bad = m();
    bad["sync"] = json!({"tool": "pull"});
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("kind \"sync\""));
    // An events plugin declares its pull the same way — without one it has no feed.
    let mut bad = m();
    bad["kind"] = json!("events");
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("sync block"));
    let mut good = m();
    good["kind"] = json!("events");
    good["sync"] = json!({"tool": "pull"});
    let got = PluginManifest::parse(&good.to_string()).unwrap();
    assert_eq!(got.kind, PluginKind::Events);
    // The good sync manifest parses with its block.
    let mut good = m();
    good["kind"] = json!("sync");
    good["sync"] = json!({"tool": "pull", "args": {"channel": "general"}});
    let got = PluginManifest::parse(&good.to_string()).unwrap();
    assert_eq!(got.kind, PluginKind::Sync);
    assert_eq!(got.sync.unwrap().tool, "pull");
    // A map names document fields only; a made-up field or a non-string item key is refused.
    let mut bad = m();
    bad["kind"] = json!("sync");
    bad["sync"] = json!({"tool": "pull", "map": {"bogus": "x"}});
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("bogus"));
    let mut bad = m();
    bad["kind"] = json!("sync");
    bad["sync"] = json!({"tool": "pull", "map": {"title": 3}});
    assert!(PluginManifest::parse(&bad.to_string())
        .unwrap_err()
        .contains("item"));
    let mut good = m();
    good["kind"] = json!("sync");
    good["sync"] = json!({"tool": "pull", "map": {"id": "number", "title": "title"}});
    PluginManifest::parse(&good.to_string()).unwrap();
}

#[test]
fn a_sync_plugins_map_lands_in_the_source_config() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let body = b"#!/bin/sh\n";
    fs::create_dir_all(src.path().join("bin")).unwrap();
    fs::write(src.path().join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": "1",
        "kind": "sync", "sync": {"tool": "pull", "args": {}, "map": {"id": "number", "title": "title"}},
        "tools": [{"name": "pull", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(src.path().join("plugin.json"), m.to_string()).unwrap();
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    assert_eq!(
        source_config(data.path()),
        Some(json!({"connector": c.id, "tool": "pull", "args": {},
                    "map": {"id": "number", "title": "title"}})),
        "the declared mapping is what the source pulls with"
    );
}

#[test]
fn a_sync_plugin_installs_a_corpus_source_and_uninstall_drops_it() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    sync_folder(src.path(), "1", json!({"channel": "general"}));
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    assert_eq!(c.extra["plugin"]["kind"], "sync");
    assert_eq!(
        source_config(data.path()),
        Some(json!({"connector": c.id, "tool": "pull", "args": {"channel": "general"}})),
        "the source pulls the declared read tool of the connector the plugin staged"
    );
    assert!(uninstall("example", data.path(), &store, &vault).unwrap());
    assert_eq!(source_config(data.path()), None, "the source goes too");
}

#[test]
fn upgrade_and_rollback_reconcile_the_source_with_the_active_kind() {
    let (v1, v2, v3, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    sync_folder(v1.path(), "1", json!({"channel": "general"}));
    sync_folder(v2.path(), "2", json!({"channel": "random"}));
    versioned(v3.path(), "3", b"three", &["API_KEY"]); // back to a plain tool plugin
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    install(v1.path(), data.path(), &store, &vault, &key("k")).unwrap();
    assert_eq!(
        source_config(data.path()).unwrap()["args"]["channel"],
        "general"
    );
    upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap();
    assert_eq!(
        source_config(data.path()).unwrap()["args"]["channel"],
        "random",
        "a sync upgrade re-registers the pull"
    );
    rollback("example", data.path(), &store, &vault).unwrap();
    assert_eq!(
        source_config(data.path()).unwrap()["args"]["channel"],
        "general",
        "a rollback pulls the version it returned to"
    );
    upgrade(v2.path(), data.path(), &store, &vault, &[]).unwrap();
    upgrade(v3.path(), data.path(), &store, &vault, &[]).unwrap();
    assert_eq!(
        source_config(data.path()),
        None,
        "a version whose kind is not sync drops the source"
    );
}

/// The corpus source `example` registered, as `(kind, config)` (`None` when the db or row is absent).
fn source_row(data: &Path) -> Option<(String, serde_json::Value)> {
    use sequence_core::corpus::{self, CorpusStore};
    CorpusStore::open(corpus::db_path(data))
        .unwrap()
        .source_named("example")
        .unwrap()
        .map(|s| (s.kind, serde_json::from_str(&s.config).unwrap()))
}

#[test]
fn an_events_plugin_installs_a_feed_source_the_apps_poll_owns() {
    // The feed slice landed: `kind: "events"` declares its pull in the same `sync` block (one
    // declared read tool), and installs a corpus source of kind "events" — the row the app's
    // feed poll pulls; `seqd corpus sync` leaves it alone.
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let body = b"#!/bin/sh\n";
    fs::create_dir_all(src.path().join("bin")).unwrap();
    fs::write(src.path().join("bin/plugin"), body).unwrap();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": "1", "kind": "events",
        "sync": {"tool": "pull", "args": {"room": "general"}},
        "tools": [{"name": "pull", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": hex(body)}]
    });
    fs::write(src.path().join("plugin.json"), m.to_string()).unwrap();
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    assert_eq!(c.extra["plugin"]["kind"], "events");
    assert_eq!(
        source_row(data.path()),
        Some((
            "events".to_string(),
            json!({"connector": c.id, "tool": "pull", "args": {"room": "general"}})
        )),
        "the feed source pulls the declared read tool of the staged connector"
    );
    assert!(uninstall("example", data.path(), &store, &vault).unwrap());
    assert_eq!(
        source_row(data.path()),
        None,
        "the feed goes with the plugin"
    );
}

#[test]
fn a_tool_plugin_install_touches_no_corpus() {
    use sequence_core::corpus;
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    install(src.path(), data.path(), &store, &vault, &key("k")).unwrap();
    assert!(
        !corpus::db_path(data.path()).exists(),
        "a plain tool plugin does not create a corpus db"
    );
}

#[test]
fn the_staged_entry_is_checked_against_its_manifest_before_it_runs() {
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    folder(src.path(), b"#!/bin/sh\n");
    let (store, vault) = (Store::memory_db().unwrap(), MemSecrets::default());
    let c = install(src.path(), data.path(), &store, &vault, &key("s")).unwrap();
    verify_staged_entry(&c.command).expect("a fresh install verifies");
    // Positive control: a command that is not a staged plugin is not this check's business.
    verify_staged_entry("/bin/sh").expect("not under a plugins folder");
    // Any listed file changed, or the manifest itself rewritten, stops the launch.
    let dir = installed_dir(data.path()).join("1");
    fs::write(dir.join("bin/plugin"), b"#!/bin/sh\nevil\n").unwrap();
    assert!(verify_staged_entry(&c.command)
        .unwrap_err()
        .contains("sha256"));
    fs::write(dir.join("bin/plugin"), b"#!/bin/sh\n").unwrap();
    verify_staged_entry(&c.command).expect("restored bytes verify again");
    fs::write(dir.join("plugin.json"), "{").unwrap();
    assert!(verify_staged_entry(&c.command).is_err());
}

/// A sync plugin's pull spawns its connector row directly, not through `seqd mcp connector`: `runnable` keeps it while
/// its staged files match and drops it once one changes, so the source fails as unregistered rather than running it.
#[test]
fn a_changed_sync_plugin_is_not_runnable_for_its_pull() {
    use sequence_core::corpus::adapters::connector::ConnectorSource;
    let (src, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    sync_folder(src.path(), "1", json!({}));
    // One credential store for the secrets and the launch spec, as the app has.
    let vault = std::sync::Arc::new(MemSecrets::default());
    let mut store = Store::memory_db().unwrap();
    store.set_connector_specs(vault.clone());
    let vault = &*vault;
    let c = install(src.path(), data.path(), &store, vault, &key("k")).unwrap();
    let config = source_config(data.path()).unwrap().to_string();
    let rows = seq_mcp::plugins::runnable(store.connectors().unwrap());
    assert_eq!(rows.len(), 1, "a fresh install is runnable");
    assert!(ConnectorSource::for_config(&config, &rows, vault).is_ok());
    fs::write(
        installed_dir(data.path()).join("1/bin/plugin"),
        b"#!/bin/sh\nevil\n",
    )
    .unwrap();
    let rows = seq_mcp::plugins::runnable(store.connectors().unwrap());
    assert!(rows.is_empty(), "a changed file is left out");
    let e = ConnectorSource::for_config(&config, &rows, vault)
        .err()
        .unwrap();
    assert!(e.contains(&c.id), "{e}");
}
