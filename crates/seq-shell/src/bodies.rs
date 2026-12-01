//! Describe your own Pilot (docs/pilot-states-plan.md slice 6b): the person's own Pilot writes a body definition from
//! a few words, using open-bot-avatar's design prompt (MIT, Dominik Scholz: `skills/generate-avatar/references/
//! system-prompt.md`, kept verbatim in `assets/marks/bodies/design-prompt.md`). The shell asks and returns the JSON
//! object the answer carries; the app checks it with `nova_kit::marks::body::validate`, and when that refuses it, asks
//! once more with the errors ([`brief`]'s repair form, upstream `buildRepairBrief`).

use crate::Api;
use sequence_core::chatapi::ApiError;

/// The design prompt: the schema, the geometry rules and the proportions a body must keep.
pub const DESIGN_PROMPT: &str = include_str!("../../../assets/marks/bodies/design-prompt.md");
/// How long a description may run, in characters.
pub const MAX_WORDS: usize = 400;
/// How long the Pilot may take to answer.
const WAIT: std::time::Duration = std::time::Duration::from_secs(150);

/// The prompt for one definition (upstream `buildBrief`): the design prompt, then the person's description verbatim. With
/// `repair` (the definition that failed and the validator's errors) it asks for that one fixed instead.
pub fn brief(description: &str, repair: Option<(&str, &[String])>) -> String {
    let task = match repair {
        None => format!(
            "Create one avatar definition from this description:\n\n{}\n\nReturn only the JSON definition, nothing else.",
            description.trim()
        ),
        Some((source, errors)) => format!(
            "This avatar definition failed validation. Fix it while keeping the same character.\n\nValidation errors:\n{}\n\nDefinition:\n{}\n\nReturn only the corrected JSON definition, nothing else.",
            errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n"),
            source.trim()
        ),
    };
    format!("{}\n\n---\n\n{task}", DESIGN_PROMPT.trim())
}

/// The first whole JSON object in a model's answer: a code fence or a line of prose around it is dropped. Braces inside
/// strings do not count. `None` when the answer holds no closed object.
pub fn json_object(answer: &str) -> Option<String> {
    let start = answer.find('{')?;
    let (mut depth, mut in_str, mut escaped) = (0usize, false, false);
    for (i, c) in answer[start..].char_indices() {
        match (in_str, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') => in_str = false,
            (true, false, _) => {}
            (false, _, '"') => in_str = true,
            (false, _, '{') => depth += 1,
            (false, _, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(answer[start..start + i + 1].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

impl Api {
    /// Asks the person's own Pilot (as [`Api::board_ask`] does: the default Pilot, else the planning model, else the
    /// naming model; one shot, no tools, no thread) for a body definition from `description`, or with `repair` (the
    /// definition that failed and the validator's errors) for that one fixed. Returns the JSON object of its answer,
    /// unchecked: the app validates it.
    pub async fn pilot_body_describe(
        &self,
        description: String,
        repair: Option<(String, Vec<String>)>,
    ) -> Result<String, ApiError> {
        let description = description.trim().to_string();
        if description.is_empty() && repair.is_none() {
            return Err(ApiError::invalid("Describe the Pilot first."));
        }
        if description.chars().count() > MAX_WORDS {
            return Err(ApiError::invalid(format!(
                "Keep the description under {MAX_WORDS} characters."
            )));
        }
        let ask = brief(
            &description,
            repair.as_ref().map(|(s, e)| (s.as_str(), e.as_slice())),
        );
        let answer = self
            .ask_own_pilot(&ask, WAIT, "Connect an agent so your Pilot can draw.")
            .await?;
        json_object(&answer).ok_or_else(|| {
            ApiError::conflict("Your Pilot answered without a definition. Try again.")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brief_carries_the_design_prompt_and_the_words_verbatim() {
        let b = brief("  a teapot with a curly spout  ", None);
        assert!(
            b.starts_with("# Avatar geometry designer"),
            "the design prompt leads"
        );
        assert!(
            b.contains("## Hard rules") && b.contains("Reference examples"),
            "all of it"
        );
        assert!(b.contains("\n\n---\n\nCreate one avatar definition from this description:\n\na teapot with a curly spout\n\nReturn only the JSON definition, nothing else."));
        let errors = vec![
            "eyes must lie on solid fill".to_string(),
            "path too long".to_string(),
        ];
        let r = brief("", Some(("{\"version\":1}", &errors)));
        assert!(
            r.contains("failed validation")
                && r.contains("- eyes must lie on solid fill\n- path too long")
                && r.contains("Definition:\n{\"version\":1}")
        );
        assert!(
            !r.contains("Create one avatar"),
            "a repair asks for the fix, not a new one"
        );
    }

    #[test]
    fn the_definition_is_found_in_a_fenced_or_chatty_answer() {
        let def = r#"{"version":1,"id":"teapot","name":"Teapot","body":{"path":"M10 10H90V90H10Z"},"eyes":{"x":50,"y":46,"spacing":15,"scale":1}}"#;
        assert_eq!(json_object(def).as_deref(), Some(def));
        assert_eq!(
            json_object(&format!("```json\n{def}\n```")).as_deref(),
            Some(def)
        );
        assert_eq!(
            json_object(&format!("Here it is:\n{def}\nEnjoy {{this}}")).as_deref(),
            Some(def)
        );
        // A brace inside a string does not close the object.
        let tricky = r#"{"version":1,"name":"Curly } brace","id":"x"}"#;
        assert_eq!(json_object(tricky).as_deref(), Some(tricky));
        assert_eq!(
            json_object(r#"{"name":"quote \" and } inside"}"#).as_deref(),
            Some(r#"{"name":"quote \" and } inside"}"#)
        );
        for none in ["", "no json here", "{\"open\": true", "}{"] {
            assert_eq!(json_object(none), None, "{none:?}");
        }
    }
}
