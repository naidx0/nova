//! Reviewer tests for PR 1093 (1035), written from the done-when before reading the builder's tests.
use sequence_core::providers::{exact_label, registry, Model, Provider};

fn claude() -> &'static Provider {
    registry().provider("claude").expect("claude")
}

fn bare(name: &str, desc: &str) -> Model {
    Model {
        id: name.to_lowercase(),
        name: name.into(),
        desc: desc.into(),
        context: 200_000,
        efforts: vec![],
        recommended: None,
        label: None,
        speeds: vec![],
    }
}

fn shown(m: &Model) -> String {
    m.label.clone().unwrap_or_else(|| m.name.clone())
}

/// A bare alias with a versioned note reads "Opus 5.5"; its id and name (what the CLI and the store see) are untouched.
#[test]
fn r1_bare_alias_with_note_gets_exact_label_and_keeps_its_id() {
    let opus = claude().model("opus").expect("opus alias still listed");
    assert_eq!(opus.id, "opus");
    assert_eq!(opus.name, "Opus");
    assert_eq!(shown(opus), "Opus 5.5");
    assert_eq!(
        claude()
            .args("opus", Some("high"))
            .first()
            .map(String::as_str),
        Some("--model")
    );
    assert_eq!(
        claude().args("opus", None),
        vec!["--model".to_string(), "opus".into()]
    );
    for (id, want) in [
        ("sonnet", "Sonnet 5.5"),
        ("haiku", "Haiku 5.5"),
        ("fable", "Fable 5.1"),
    ] {
        assert_eq!(shown(claude().model(id).unwrap()), want, "{id}");
    }
}

/// An alias with no note, or a note without a version, is left alone (no invented version).
#[test]
fn r2_alias_without_versioned_note_is_left_alone() {
    assert_eq!(exact_label(&bare("Opus", "")), None);
    assert_eq!(exact_label(&bare("Opus", "complex reasoning")), None);
    assert_eq!(exact_label(&bare("Opus", "Sonnet 5.5, other family")), None);
    assert_eq!(
        exact_label(&bare("Opus", "Opus plans, Sonnet builds")),
        None
    );
    // A label already given is never replaced.
    let mut m = bare("Opus", "Opus 5.5, x");
    m.label = Some("Mine".into());
    assert_eq!(exact_label(&m), None);
    // Case of the family in the note does not matter; the name's own case is kept.
    assert_eq!(
        exact_label(&bare("Opus", "opus 5.5")).as_deref(),
        Some("Opus 5.5")
    );
}

/// Unknown ids keep their old readings: a listed-nowhere Claude id reads family + version, anything else is itself.
#[test]
fn r3_unknown_model_ids_are_unchanged() {
    assert_eq!(claude().model_label("claude-opus-9-9"), "Opus 9.9");
    assert_eq!(claude().model_label("mystery-1"), "mystery-1");
    assert_eq!(claude().resolve_model("Opus").as_deref(), Some("opus"));
    assert_eq!(claude().resolve_model("opus").as_deref(), Some("opus"));
    assert_eq!(
        claude().resolve_model("claude-opus-5-5").as_deref(),
        Some("claude-opus-5-5")
    );
}

/// A saved model stored as the bare alias still resolves to the same model and reads as the row the picker shows.
/// The picker turns a row's text back into an id by the first model whose label or name equals it (scenes
/// `turn::model_ids`, also used by `dm::save_model`): that must give back the same id for every listed model.
#[test]
fn r4_every_shown_name_round_trips_to_its_own_id() {
    let p = claude();
    let mut bad = vec![];
    for m in &p.models {
        let text = shown(m);
        let back = p
            .models
            .iter()
            .find(|x| x.label.as_deref() == Some(text.as_str()) || x.name == text)
            .map(|x| x.id.clone());
        if back.as_deref() != Some(m.id.as_str()) {
            bad.push(format!("{} shows {text:?} which picks {back:?}", m.id));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// No two rows of one provider show the same text (the picker then cannot tell them apart).
#[test]
fn r5_one_provider_never_shows_two_rows_with_one_name() {
    for p in &registry().providers {
        let mut seen: Vec<String> = vec![];
        for m in &p.models {
            let s = shown(m);
            assert!(!seen.contains(&s), "{}: {s:?} twice", p.id);
            seen.push(s);
        }
    }
}
