// Disconnect on 614b's grant row. Included into crates/seq-shell/src/connectors.rs as a child
// module. Fixtures only: `MemSecrets`, never the OS credential store.
use super::*;
use cx::Secrets;
use sequence_core::Store;

/// Plan, "How a grant is revoked": Disconnect deletes the token and refresh token from the credential store. 614b's
/// Disconnect called `api.tools_remove(tool.id)`, and `ToolRow.id` is the connector's own id (`real::connectors`:
/// `id: c.id`, "c-github"), while `tools_remove` -> `forget` looks the id up as a *catalogue* id ("github").
/// Adopted: Disconnect now calls `api.connector_remove(tool.id)` = `remove(store, vault, connector id)`; here is that
/// with exactly the id the button passes, and `forget` with it still finds nothing (it takes catalogue ids).
#[test]
fn rev_disconnect_with_the_rows_id_removes_the_connector_and_its_token() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    let c = connect(&s, &v, "github", Some("ghp_fake123"), PROVIDERS).unwrap();
    assert_ne!(c.id, "github", "the connector id is not the catalogue id");
    assert!(v.get(&c.id, "Authorization").unwrap().is_some());
    assert!(
        forget(&s, &v, &c.id).unwrap().is_none(),
        "forget takes a catalogue id, never a connector's"
    );
    // What 614b's Disconnect runs: `connector_remove(tool.id)` = `remove(store, vault, connector id)`.
    let removed = remove(&s, &v, &c.id).unwrap();
    assert!(
        removed && s.connector(&c.id).unwrap().is_none(),
        "Disconnect with the row's id removed nothing (returned {removed}); the connector is still stored"
    );
    assert_eq!(
        v.get(&c.id, "Authorization").unwrap(),
        None,
        "the token is still in the credential store"
    );
}

/// Rule 7's notice says "agents can read but not draft, change or send". For every catalogue entry (derived from
/// `CATALOG`), a tool its own server lists as read only must pass the default (read-only) grant. Drive, Linear and
/// Notion have no table, so this PR's "an unvetted server's hint counts for nothing" makes every one of their tools
/// `write`: after the flip they refuse reads too, and the only way to let an agent read is to turn on Write.
#[test]
fn rev_every_catalogue_tool_can_read_under_the_default_grant() {
    let mut cannot = vec![];
    for k in CATALOG {
        let d = Draft {
            name: k.name.into(),
            kind: k.kind,
            command: k.command.into(),
            args: k.args.iter().map(|a| a.to_string()).collect(),
            url: k.url.into(),
        };
        let mut c = cx::validate(&d, &[], &[]).unwrap();
        // Local presets are identified by their catalogue mark. A custom server may share the port.
        c.extra.insert(CATALOG_FIELD.into(), k.id.into());
        assert_eq!(c.grants, cx::read_only(), "{}", k.id);
        // A tool its server lists with `readOnlyHint: true` (any name our tables do not hold, no send word).
        c.read_hints.insert("rev_search".into());
        if !cx::allowed(&c, "rev_search", cx::hint(&c, "rev_search")) {
            cannot.push(k.id);
        }
    }
    assert!(
        cannot.is_empty(),
        "these catalogue tools can read nothing under the default grant: {cannot:?}"
    );
}

/// A connector the person added by hand (no catalogue entry) has a Disconnect button too; it must work as well.
#[test]
fn rev_disconnect_works_for_a_connector_outside_the_catalogue() {
    let s = Store::memory_db().unwrap();
    let v = cx::MemSecrets::default();
    let d = cx::Draft {
        name: "Mine".into(),
        kind: cx::Kind::Http,
        url: "https://mcp.example.test/mcp".into(),
        ..Default::default()
    };
    let sv = cx::SecretValue {
        key: "Authorization".into(),
        value: "Bearer t".into(),
        place: cx::Place::Header,
    };
    let c = cx::add(&s, &v, &d, &[sv]).unwrap();
    assert!(
        remove(&s, &v, &c.id).unwrap(),
        "a hand-added connector cannot be disconnected"
    );
    assert_eq!(v.get(&c.id, "Authorization").unwrap(), None);
}
