//! Only the work crosses between a person's engines.
#![allow(clippy::unwrap_used)]

use nova_model::servers::{Across, FromService};
use serde_json::{Value, json};
use uuid::Uuid;

fn by() -> Value {
    json!({"id":Uuid::now_v7(),"thread":Uuid::now_v7(),"rights":"asks","depth":1,"hops":2})
}

fn start() -> Value {
    json!({"start":{"by":by(),"job":{"agent":"pretend","words":"Run the checks"}}})
}

fn accepts(value: Value) {
    let message: Across = serde_json::from_value(value.clone()).unwrap();
    let round = serde_json::to_value(message).unwrap();
    assert_eq!(round, value);
}

#[test]
fn an_older_service_request_still_fits() {
    accepts(json!({"service_list":{"workspace":Uuid::now_v7(),"reads":true}}));
    accepts(
        json!({"service_call":{"id":Uuid::now_v7(),"workspace":Uuid::now_v7(),"reads":false,"server":"local","choice":"count","arguments":{}}}),
    );
}

#[test]
fn a_job_takes_the_exact_rights_of_the_sender() {
    for word in ["reads", "asks", "auto", "all"] {
        let mut value = start();
        value["start"]["by"]["rights"] = word.into();
        accepts(value);
    }
}

#[test]
fn an_unknown_setting_never_becomes_asks() {
    for word in [Value::Null, json!(""), json!("other"), json!("read")] {
        let mut value = start();
        value["start"]["by"]["rights"] = word;
        assert!(serde_json::from_value::<Across>(value).is_err());
    }
    let mut value = start();
    value["start"]["by"].as_object_mut().unwrap().remove("rights");
    assert!(serde_json::from_value::<Across>(value).is_err());
}

#[test]
fn a_start_has_no_place_for_account_selection_or_a_repository_address() {
    for key in ["account", "origin", "sign_in", "home", "proof", "copy"] {
        let mut value = start();
        value["start"]["job"][key] = "other".into();
        assert!(serde_json::from_value::<Across>(value).is_err(), "{key}");
    }
    let mut value = start();
    value["start"]["job"]["agent"] = "pretend@2".into();
    assert!(serde_json::from_value::<Across>(value).is_err());
}

#[test]
fn a_paired_session_can_be_found_and_read() {
    accepts(json!({"find":{"by":by(),"words":"checks"}}));
    accepts(json!({"read":{"by":by(),"thread":Uuid::now_v7(),"from":30}}));
}

#[test]
fn an_agent_can_send_words_but_not_an_answer_to_a_question() {
    for when in ["now", "instead", "next"] {
        let mut value = json!({"say":{"by":by(),"to":Uuid::now_v7(),"words":"Use a clean build","when":when,"wait":true,"wake":false}});
        accepts(value.clone());
        value["say"]["answer"] = true.into();
        assert!(serde_json::from_value::<Across>(value).is_err());
    }
}

#[test]
fn acknowledging_a_turn_and_cancelling_a_start_are_different() {
    let start = Uuid::now_v7();
    accepts(json!({"watch":{"id":Uuid::now_v7(),"start":start,"received":Uuid::now_v7()}}));
    accepts(json!({"stop":{"id":Uuid::now_v7(),"start":start}}));
}

#[test]
fn an_older_list_does_not_promise_that_its_computer_can_take_work() {
    let old = json!({"list":{"computer":"Desktop","services":[]}});
    let first: FromService = serde_json::from_value(old.clone()).unwrap();
    assert!(!first.takes_work());
    assert_eq!(serde_json::to_value(first).unwrap(), old);
    let mut new = old;
    new["list"]["takes_work"] = true.into();
    let second: FromService = serde_json::from_value(new.clone()).unwrap();
    assert!(second.takes_work());
    assert_eq!(serde_json::to_value(second).unwrap(), new);
}
