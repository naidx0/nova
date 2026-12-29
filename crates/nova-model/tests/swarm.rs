#![allow(clippy::unwrap_used)]

use nova_model::{Act, ThingId};
use serde_json::json;

#[test]
fn a_window_can_send_a_measured_team_goal_as_one_act() {
    let order = json!({"swarm": {
        "thing": ThingId::new(),
        "goal": {
            "words": "Cut the total route length",
            "picks": [{"agent": "pretend", "model": null, "effort": null}],
            "command": "measure",
            "files": ["measure"],
            "lower": true,
            "attempts": 6,
            "until": 90_000,
            "share": 5,
            "target": 12.5,
            "patience": 2,
            "final_command": null
        }
    }});
    let act: Act = serde_json::from_value(order.clone()).unwrap();
    assert!(!matches!(act, Act::Unknown(_)), "the host would refuse this swarm");
    assert_eq!(serde_json::to_value(act).unwrap(), order);
}

#[test]
fn swarm_goal_preserves_both_clocks_for_an_older_receiver() {
    let order = json!({"swarm": {
        "thing": ThingId::new(), "goal": {
            "words":"Shorten the route", "picks":[], "command":"measure", "files":[],
            "lower":true, "attempts":1, "until":99_000, "duration_ms":60_000,
            "share":100, "target":null, "patience":2, "final_command":null
        }
    }});
    let act: Act = serde_json::from_value(order.clone()).unwrap();
    assert!(matches!(act, Act::Swarm { .. }));
    assert_eq!(serde_json::to_value(act).unwrap(), order);
}
