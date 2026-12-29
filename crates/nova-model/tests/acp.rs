//! The wire is shared with windows that predate saved commands.
use nova_model::Get;
use serde_json::{from_value, json, to_value};

#[test]
fn a_window_can_list_add_and_remove_acp_agents() {
    for ask in [
        json!("list"),
        json!({"add": {"command": r#""My agent" serve --stdio"#, "label": "Maple"}}),
        json!({"remove": "acp-maple"}),
    ] {
        let wire = json!({"acp": ask});
        let got: Get = from_value(wire.clone()).expect("a request");
        assert!(!matches!(got, Get::Unknown(_)), "the engine does not know {wire}");
        assert_eq!(to_value(got).expect("a request"), wire);
    }
    for ask in [json!({"add": {"label": "Maple"}}), json!({"later": true})] {
        let get = from_value::<Get>(json!({"acp": ask})).expect("an unsupported request");
        assert!(matches!(get, Get::Unknown(_)));
    }
}
