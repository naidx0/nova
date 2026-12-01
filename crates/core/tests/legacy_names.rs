//! The Captain -> Pilot rename (Nov 16 2026) keeps what a person already has working: a settings key an older build
//! wrote, an old command name, an old JSON key in a stored row. Old-format data in, new behaviour out; the old row is
//! read, never rewritten and never deleted here.
use sequence_core::chatapi;
use sequence_core::pilots::PilotDefaults;
use sequence_core::store::Store;
use serde_json::json;

#[test]
fn old_pilot_defaults_under_the_captains_key_are_read_and_the_new_key_is_the_only_one_written() {
    let s = Store::memory_db().unwrap();
    s.set_kv(
        "captains.defaults",
        &json!({"agent": "claude", "model": "sonnet", "sandbox": "This Mac"}).to_string(),
    )
    .unwrap();
    let d = s.pilot_defaults().unwrap();
    assert_eq!(d.agent.as_deref(), Some("claude"), "read from the old key");
    assert_eq!(d.sandbox.as_deref(), Some("This Mac"));
    assert!(
        s.kv("pilots.defaults").unwrap().is_none(),
        "reading writes nothing"
    );
    // Saving writes the new key only; the old row stays as it was.
    let saved = s
        .set_pilot_defaults(&PilotDefaults {
            agent: Some("claude".into()),
            model: Some("haiku".into()),
            ..d
        })
        .unwrap();
    assert_eq!(saved.model.as_deref(), Some("haiku"));
    assert!(s.kv("pilots.defaults").unwrap().unwrap().contains("haiku"));
    assert!(
        s.kv("captains.defaults")
            .unwrap()
            .unwrap()
            .contains("sonnet"),
        "the old row is not touched"
    );
    // With both present the new one wins.
    assert_eq!(s.pilot_defaults().unwrap().model.as_deref(), Some("haiku"));
}

#[test]
fn an_old_command_name_with_an_old_argument_key_runs_as_the_new_one() {
    let s = Store::memory_db().unwrap();
    let old = chatapi::call(&s, "captains_status", &json!({})).unwrap();
    let new = chatapi::call(&s, "pilots_status", &json!({})).unwrap();
    assert_eq!(old, new);
    let g = chatapi::call(&s, "captain_defaults_get", &json!({})).unwrap();
    assert_eq!(
        g,
        chatapi::call(&s, "pilot_defaults_get", &json!({})).unwrap()
    );
    // pilot_set through the old name and the old nested key reaches the same row as the new spelling.
    chatapi::call(
        &s,
        "pilot_create",
        &json!({"draft": {"id": "atlas", "name": "Atlas", "agent": "claude"}}),
    )
    .unwrap();
    let a = chatapi::call(
        &s,
        "captain_set",
        &json!({"id": "atlas", "captain": {"skills": ["summaries"]}}),
    )
    .unwrap();
    let b = chatapi::call(
        &s,
        "pilot_set",
        &json!({"id": "atlas", "pilot": {"skills": ["summaries"]}}),
    )
    .unwrap();
    assert_eq!(a, b);
}

/// Negative control: a name that is neither the new nor the old one is still refused.
#[test]
fn an_unknown_command_is_still_unknown() {
    let s = Store::memory_db().unwrap();
    assert!(chatapi::call(&s, "captain_nonsense", &json!({})).is_err());
}

#[test]
fn the_old_env_name_still_scopes_a_thread_server_and_both_names_are_exported() {
    use sequence_core::threadtools::Scope;
    let only_old = |k: &str| match k {
        "SEQUENCE_THREAD_ID" => Some("7".to_string()),
        "SEQUENCE_CAPTAIN_ID" => Some("mate:ada".to_string()),
        _ => None,
    };
    assert_eq!(Scope::from_env(only_old).unwrap().pilot, "mate:ada");
    let both = |k: &str| match k {
        "SEQUENCE_THREAD_ID" => Some("7".to_string()),
        "SEQUENCE_PILOT_ID" => Some("mate:new".to_string()),
        "SEQUENCE_CAPTAIN_ID" => Some("mate:old".to_string()),
        _ => None,
    };
    assert_eq!(
        Scope::from_env(both).unwrap().pilot,
        "mate:new",
        "the new name wins"
    );
    // Negative control: neither set is still refused.
    assert!(Scope::from_env(|k| (k == "SEQUENCE_THREAD_ID").then(|| "7".to_string())).is_err());
    // What a child process gets: the new name and, for one release, the old one with the same value.
    let env = sequence_core::connectors::thread_env(7, "mate:ada", None, false, false);
    let get = |n: &str| env.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    assert_eq!(get("SEQUENCE_PILOT_ID"), Some("mate:ada"));
    assert_eq!(get("SEQUENCE_CAPTAIN_ID"), Some("mate:ada"));
}
