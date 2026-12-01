//! The attribution rule against the shared case file `tests/fixtures/group/attribution-cases.json`.
//! The UI test (`app/ui/tests/flows/group.test.mjs`) runs the same file against the TypeScript mirror,
//! so the two implementations cannot drift apart.
use sequence_core::group::{billing_owner, ChatMember};
use serde_json::Value;

#[test]
fn every_case_in_the_shared_file_matches() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/group/attribution-cases.json"
    );
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(cases.len() >= 5, "case file shrank");
    let mut checked = 0;
    for c in &cases {
        let members: Vec<ChatMember> = serde_json::from_value(c["members"].clone()).unwrap();
        for (id, want) in c["expect"].as_object().unwrap() {
            let got = serde_json::to_value(billing_owner(&members, id)).unwrap();
            assert_eq!(&got, want, "{}: member {id}", c["name"]);
            checked += 1;
        }
    }
    assert!(checked >= 14, "only {checked} expectations ran");
}
