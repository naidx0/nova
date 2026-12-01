//! Spaces slice 2: Personal is the same workspace on every computer of a person. Its id is derived from the device
//! circle's id (the hash of the founding entry), so two computers holding the circle's entries compute one id, and a
//! computer's local Personal is re-keyed to it once, when it founds or joins the circle.
use seq_peer::circle::Circle;
use seq_peer::Identity;
use sequence_core::workspaces::personal_id;
use sequence_core::Store;

const T0: i64 = 1_792_600_000_000;

#[test]
fn two_computers_of_one_circle_compute_the_same_personal_id() {
    let (laptop, studio) = (Identity::from_seed(&[1; 32]), Identity::from_seed(&[2; 32]));
    let mut c = Circle::found(&laptop, "Laptop", T0);
    c.add(&laptop, studio.key(), "Studio", T0 + 1).unwrap();
    let mut entries = c.entries().to_vec();
    entries.reverse();
    let on_studio = Circle::from_entries(&entries).unwrap();
    assert_eq!(
        on_studio.id(),
        c.id(),
        "the circle's id is its founding entry's hash"
    );
    assert_eq!(personal_id(on_studio.id()), personal_id(c.id()));
    let other = Circle::found(&studio, "Studio", T0);
    assert_ne!(
        personal_id(other.id()),
        personal_id(c.id()),
        "another circle, another Personal"
    );
    assert_ne!(
        personal_id(c.id()),
        c.id(),
        "domain-separated, not the circle id itself"
    );

    // Each computer starts with a local Personal; founding or joining re-keys it, once.
    let stores = [Store::memory_db().unwrap(), Store::memory_db().unwrap()];
    assert_ne!(
        stores[0].personal_workspace().unwrap(),
        stores[1].personal_workspace().unwrap(),
        "local ids"
    );
    for s in &stores {
        s.workspace_link(
            &s.personal_workspace().unwrap(),
            "me",
            sequence_core::workspaces::LinkKind::Project,
            "/site",
        )
        .unwrap();
        assert_eq!(s.rekey_personal(c.id()).unwrap(), personal_id(c.id()));
        assert_eq!(
            s.rekey_personal(other.id()).unwrap(),
            personal_id(c.id()),
            "re-keyed once only"
        );
        let w = s
            .workspace(&personal_id(c.id()))
            .unwrap()
            .expect("Personal under its new id");
        assert!(w.personal && w.projects == ["/site"], "{w:?}");
    }
}
