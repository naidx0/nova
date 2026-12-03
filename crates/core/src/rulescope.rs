//! What an "Always allow" rule covers, in words the card and the Rules page can say (ticket 49, council Oct 31, P3).
//!
//! The rule itself is [`approval::rule_key`] and matching stays the hub's (`rule_answers`): a call is answered by a rule
//! equal to its own key, or by its exact command. This module only reads `rule_key`. A rule covers "any arguments" when
//! the same command with one more plain argument still has that rule as its key: true for the two-word prefix of a plain
//! command (`git fetch`), false for an exact rule (a runner, an interpreter, a command with more in it) and for a
//! one-word rule (`make` answers `make` only, since `make build` keys as `make build`).

use crate::approval::rule_key;
use serde::Serialize;
use serde_json::{json, Value};

/// The rule an "Always allow" saves and whether it answers the same command with other arguments.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuleScope {
    pub rule: String,
    pub any_args: bool,
}

/// Whether the saved rule `rule` (`<tool>:<command>`) answers its command with any further arguments. A rule with no
/// command (an edit tool's name, `connector:<id>`, `browser:<host>`) is not a command rule: false.
pub fn covers_any_arguments(rule: &str) -> bool {
    // A rule kept for one Pilot covers what its key covers.
    let rule = crate::approval::rule_parts(rule).1;
    let Some((tool, cmd)) = rule.split_once(':') else {
        return false;
    };
    if tool == crate::connectors::APPROVAL_TOOL || tool == "browser" || cmd.trim().is_empty() {
        return false;
    }
    rule_key(tool, &json!({ "command": format!("{cmd} x") })) == rule
}

/// The rule an "Always allow" on this call would save, and its scope.
pub fn scope_of(tool: &str, input: &Value) -> RuleScope {
    let rule = rule_key(tool, input);
    let any_args = covers_any_arguments(&rule);
    RuleScope { rule, any_args }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(cmd: &str) -> RuleScope {
        scope_of("Bash", &json!({ "command": cmd }))
    }

    #[test]
    fn a_plain_two_word_command_saves_a_rule_for_any_arguments() {
        for cmd in [
            "git fetch",
            "git fetch origin",
            "git fetch --all",
            "git log --oneline",
        ] {
            let s = bash(cmd);
            assert!(s.any_args, "{cmd}: {s:?}");
            // Matching agrees: the same command with other arguments has the very same key.
            assert_eq!(
                rule_key("Bash", &json!({ "command": format!("{cmd} --other") })),
                s.rule,
                "{cmd}"
            );
        }
        assert_eq!(bash("git fetch origin").rule, "Bash:git fetch");
    }

    #[test]
    fn an_exact_rule_says_exact() {
        // Interpreters, runners and shells keep their exact command; so do lists, pipes, options as the second word and
        // one-word commands (whose rule answers the bare command only).
        for cmd in [
            "python build.py",
            "cargo test -p core",
            "node scripts/x.mjs",
            "npx vite",
            "bash -c ls",
            "ls -la",
            "git fetch && git push",
            "cat a | grep b",
            "make",
            "./run.sh",
        ] {
            let s = bash(cmd);
            assert!(!s.any_args, "{cmd}: {s:?}");
            assert_ne!(
                rule_key("Bash", &json!({ "command": format!("{cmd} x") })),
                s.rule,
                "{cmd}: another argument asks again"
            );
        }
    }

    #[test]
    fn a_rule_with_no_command_is_not_a_command_rule() {
        assert!(!covers_any_arguments("Write"));
        assert!(!covers_any_arguments("browser:example.com"));
        assert!(!covers_any_arguments(&format!(
            "{}:github",
            crate::connectors::APPROVAL_TOOL
        )));
        assert!(!covers_any_arguments("Bash:"));
        assert!(!scope_of("Write", &json!({ "file_path": "src/main.rs" })).any_args);
    }

    /// Review of #128: a rule kept for one Pilot (`@<id>/<key>`) covers what its key covers.
    #[test]
    fn a_pilots_rule_covers_what_its_key_covers() {
        for key in ["Bash:git fetch", "PowerShell:begin x", "Write"] {
            let mine = crate::approval::pilot_rule("ada", key);
            assert_eq!(
                covers_any_arguments(&mine),
                covers_any_arguments(key),
                "{mine}"
            );
        }
        assert!(
            covers_any_arguments(&crate::approval::pilot_rule("ada", "Bash:git fetch")),
            "control: it covers any arguments"
        );
        assert!(
            !covers_any_arguments("PowerShell:begin x"),
            "control: PowerShell's `begin` keeps the exact command"
        );
    }

    #[test]
    fn the_scope_of_a_saved_rule_is_the_scope_the_card_showed() {
        // Subject set: every command above, read back from its saved rule string as the Rules page does.
        for cmd in [
            "git fetch origin",
            "git log --oneline",
            "cargo test -p core",
            "python build.py",
            "ls -la",
            "make",
            "git status",
        ] {
            let s = bash(cmd);
            assert_eq!(covers_any_arguments(&s.rule), s.any_args, "{cmd}");
        }
    }
}
