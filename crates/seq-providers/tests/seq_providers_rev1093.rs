//! Reviewer test for PR 1093: the CLI-merged list keeps one row per id, labels set once, ids untouched.
use seq_providers::models::{merged, Cache, CacheEntry};
use sequence_core::providers::{registry, Model};
use std::collections::BTreeMap;

fn m(id: &str, name: &str, desc: &str, label: Option<&str>) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        desc: desc.into(),
        context: 200_000,
        efforts: vec!["low".into(), "high".into()],
        recommended: Some("high".into()),
        label: label.map(String::from),
        speeds: vec![],
    }
}

#[test]
fn r7_cli_merged_list_has_no_duplicate_ids_and_keeps_ids() {
    let base = registry();
    let mut cache = Cache::default();
    cache.providers.insert(
        "claude".into(),
        CacheEntry {
            at_ms: 0,
            version: Some("9.9.9".into()),
            models: vec![
                m("default", "Default", "Best for everyday", Some("Opus 5.5")),
                m("opus", "Opus", "Opus 5.5, complex", None),
                m("fable", "Fable", "Fable 5.1, hardest", None),
                m("claude-fable-5-1", "Fable 5.1", "full id", None),
                m("haiku", "Haiku", "", None),
            ],
        },
    );
    let r = merged(base, &cache, &BTreeMap::new());
    let p = r.provider("claude").unwrap();
    let ids: Vec<&str> = p.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        ["default", "opus", "fable", "claude-fable-5-1", "haiku"],
        "no rows added or dropped"
    );
    let shown: Vec<String> = p
        .models
        .iter()
        .map(|m| m.label.clone().unwrap_or(m.name.clone()))
        .collect();
    assert_eq!(
        shown,
        ["Opus 5.5", "Opus 5.5", "Fable 5.1", "Fable 5.1", "Haiku"]
    );
    // Merging twice (merged over an already-labelled registry) is idempotent.
    let again = merged(&r, &Cache::default(), &BTreeMap::new());
    assert_eq!(again.provider("claude").unwrap().models, p.models);
    // The args the CLI gets are by id.
    assert_eq!(
        p.args("fable", None),
        vec!["--model".to_string(), "fable".into()]
    );
}
