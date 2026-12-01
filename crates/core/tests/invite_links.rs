//! Wave 16 (owner Oct 26): a workspace invite can be a link anyone can use a limited number of times
//! (https://trysequence.app/join#<code>), and a person can join by typing the code. A member of the workspace reaches its projects.
use sequence_core::members::{Loopback, Role};
use sequence_core::workspaces::LinkKind;
use sequence_core::Store;

fn setup() -> (Store, String) {
    let s = Store::memory_db().unwrap();
    let ws = s.create_workspace("Acme", "max").unwrap().id;
    s.workspace_link(&ws, "max", LinkKind::Project, "site")
        .unwrap();
    (s, ws)
}

#[test]
fn a_link_admits_that_many_people_and_no_more() {
    let (s, ws) = setup();
    let link = s
        .workspace_invite_link(&ws, "max", Role::Member, 2)
        .unwrap();
    assert!(link.url().starts_with("https://trysequence.app/join#inv_"));
    s.workspace_join(&link.code, "kim", "Kim").unwrap();
    s.workspace_join(&link.code, "lee", "Lee").unwrap();
    let third = s.workspace_join(&link.code, "sam", "Sam");
    assert!(third.is_err(), "the third use is refused");
    assert_eq!(
        s.workspaces(Some("kim")).unwrap().len(),
        1,
        "a person who joined sees the workspace"
    );
    assert!(
        s.access("site", "lee").unwrap().is_some(),
        "and reaches its project"
    );
    assert_eq!(s.workspaces(Some("sam")).unwrap().len(), 0);
    assert_eq!(s.workspace_links(&ws).unwrap()[0].uses, 2);
}

#[test]
fn only_a_manager_makes_a_link_and_a_member_cannot_join_twice() {
    let (s, ws) = setup();
    let link = s
        .workspace_invite_link(&ws, "max", Role::Member, 5)
        .unwrap();
    s.workspace_join(&link.code, "kim", "Kim").unwrap();
    assert!(
        s.workspace_join(&link.code, "kim", "Kim").is_err(),
        "already a member"
    );
    assert!(
        s.workspace_invite_link(&ws, "kim", Role::Member, 5)
            .is_err(),
        "a member cannot invite"
    );
    assert!(
        s.workspace_invite_link(&ws, "max", Role::Owner, 1).is_err(),
        "a link never makes an owner"
    );
    assert!(s
        .workspace_invite_link(&ws, "max", Role::Member, 0)
        .is_err());
    assert!(
        s.workspace_invite_link(&ws, "max", Role::Member, 1000)
            .is_err(),
        "a sane cap"
    );
}

#[test]
fn a_revoked_or_unknown_code_does_not_work() {
    let (s, ws) = setup();
    let link = s
        .workspace_invite_link(&ws, "max", Role::Member, 3)
        .unwrap();
    assert!(s.workspace_revoke_link(&ws, "max", &link.code).unwrap());
    assert!(s.workspace_join(&link.code, "kim", "Kim").is_err());
    assert!(s.workspace_join("inv_nope", "kim", "Kim").is_err());
    // The email and code invites keep working next to links.
    let net = Loopback::default();
    let inv = s
        .workspace_invite(&net, &ws, "max", "lee@acme.dev", Role::Member)
        .unwrap();
    s.accept_invite(&net, &inv.code, "lee", "Lee", &[]).unwrap();
    assert_eq!(s.workspaces(Some("lee")).unwrap().len(), 1);
}
