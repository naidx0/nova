//! Reviewer baseline for PR 1093: runs on main and on the PR head; must pass on both.
use sequence_core::groupchat::named_model;
use sequence_core::providers::{registry, Provider};

fn claude() -> &'static Provider {
    registry().provider("claude").expect("claude")
}

/// What a lead agent writes resolves to the same id as before the rename.
#[test]
fn r6_lead_agent_names_resolve_as_before() {
    assert_eq!(
        claude().resolve_model("Opus 5.5").as_deref(),
        Some("default")
    );
    assert_eq!(
        claude().resolve_model("Haiku 5.5").as_deref(),
        Some("claude-haiku-5-5")
    );
    assert_eq!(
        claude().resolve_model("Sonnet 5.5").as_deref(),
        Some("claude-sonnet-5-5")
    );
    assert_eq!(
        named_model("claude", "use Opus 5.5 medium")
            .map(|m| m.model)
            .as_deref(),
        Some("default")
    );
}
