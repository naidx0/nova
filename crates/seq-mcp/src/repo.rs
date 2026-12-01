//! The `repo` tool's answers (lane C): facts the checkout itself states deterministically — its commands and the
//! checks a set of changed paths selects — so a turn does not re-derive them by searching. Read-only end to end;
//! every miss is a refusal, never a guess.

use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// `repo`: one read-only action (the tool description says what each takes).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RepoArgs {
    // commands or affected.
    pub action: String,
    // affected: the changed repo-relative paths to plan checks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
}

/// The most one reply returns: the research slice's bound, so a call never costs a search chain's worth of tokens.
pub const ANSWER_MAX: usize = 2048;
/// The most docs/commands.json may hold and still be served whole.
const COMMANDS_MAX: usize = 1536;
/// The file `affected` runs: the one table of touched rules (scripts/verify.mjs plans diffs with the same `plan`).
const TOUCHED: &str = "scripts/touched.mjs";
/// The structured command list `commands` serves, kept in step with AGENTS.md by a test below.
const COMMANDS: &str = "docs/commands.json";
/// How many `rules` rows a large `affected` reply keeps before it counts the rest.
const RULES_SHOWN: usize = 16;
/// The longest reason a selected check keeps.
const WHY_MAX: usize = 140;

/// The answer to one `repo` call, or the refusal text. The action is checked first, so a call this tool never had
/// is refused before any folder is even looked at.
pub fn answer(a: &RepoArgs) -> Result<Value, String> {
    match a.action.trim() {
        "commands" | "affected" => {}
        other => return Err(unknown(other)),
    }
    answer_at(&root()?, a)
}

/// `answer` against a known checkout root (tests give the worktree; `answer` finds it from the run's folder).
pub fn answer_at(root: &Path, a: &RepoArgs) -> Result<Value, String> {
    match a.action.trim() {
        "commands" => commands(root),
        "affected" => affected(root, a.paths.as_deref().unwrap_or(&[])),
        other => Err(unknown(other)),
    }
}

/// The checkout this run works in: the nearest ancestor of the current folder that has the touched rules. `seqd mcp`
/// is spawned in the run's folder (the project or its worktree); anywhere else is a refusal, not a wrong repo.
pub fn root() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("repo: no current folder: {e}"))?;
    root_from(&cwd)
}

pub fn root_from(start: &Path) -> Result<PathBuf, String> {
    start
        .ancestors()
        .find(|d| d.join(TOUCHED).is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            format!(
                "repo: no checkout above {} ({TOUCHED} not found)",
                start.display()
            )
        })
}

fn unknown(action: &str) -> String {
    format!("repo has no action {action:?}: use commands or affected")
}

/// The reply must fit ANSWER_MAX even in the worst case; a plan that cannot be shrunk is refused rather than cut
/// mid-word into something misleading.
fn sized(v: Value) -> Result<Value, String> {
    let s = v.to_string();
    if s.len() <= ANSWER_MAX {
        Ok(v)
    } else {
        Err(format!(
            "repo: answer would be {} B (over {ANSWER_MAX})",
            s.len()
        ))
    }
}

fn commands(root: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(root.join(COMMANDS))
        .map_err(|e| format!("repo commands: cannot read {COMMANDS}: {e}"))?;
    if text.len() > COMMANDS_MAX {
        return Err(format!(
            "repo commands: {COMMANDS} is {} B (over {COMMANDS_MAX})",
            text.len()
        ));
    }
    let commands: Value = crate::json_from_str(&text)
        .map_err(|e| format!("repo commands: {COMMANDS} is not JSON: {e}"))?;
    sized(json!({"source": ["AGENTS.md", COMMANDS], "commands": commands}))
}

fn affected(root: &Path, paths: &[String]) -> Result<Value, String> {
    if paths.is_empty() {
        return Err("repo affected needs paths: the changed repo-relative paths".into());
    }
    let mut clean = Vec::with_capacity(paths.len());
    for p in paths {
        let p = p.replace('\\', "/");
        if p.is_empty()
            || p.starts_with('/')
            || p.contains(':')
            || p.split('/').any(|part| part == "..")
        {
            return Err(format!("repo affected: not a repo-relative path: {p:?}"));
        }
        clean.push(p);
    }
    let mut node =
        std::process::Command::new(std::env::var("NODE").unwrap_or_else(|_| "node".into()));
    sequence_core::process::hide_console(&mut node);
    let out = node
        .arg(TOUCHED)
        .arg("--json")
        .args(&clean)
        .current_dir(root)
        .output()
        .map_err(|e| format!("repo affected: cannot run node {TOUCHED}: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr)
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        return Err(format!(
            "repo affected: {TOUCHED} failed ({}, {why})",
            out.status
        ));
    }
    let plan: Value = crate::json_from_slice(&out.stdout)
        .map_err(|e| format!("repo affected: {TOUCHED} answered no JSON: {e}"))?;
    sized(affected_json(&plan))
}

/// The plan the touched rules give, shaped for an agent: each path's rule, the checks selected and why, and the
/// checks skipped. Long plans shrink in stages so the reply stays under ANSWER_MAX.
fn affected_json(plan: &Value) -> Value {
    let rules: Vec<Value> = plan["rules"]
        .as_array()
        .map(|rs| {
            rs.iter()
                .take(RULES_SHOWN)
                .map(|r| json!({"path": r["path"], "rule": r["rule"]}))
                .collect()
        })
        .unwrap_or_default();
    let total_rules = plan["rules"].as_array().map_or(0, Vec::len);
    let mut selected = serde_json::Map::new();
    if let Some(sel) = plan["selected"].as_object() {
        for (check, why) in sel {
            let why = why.as_str().unwrap_or_default();
            selected.insert(
                check.clone(),
                json!(if why.len() <= WHY_MAX {
                    why.to_string()
                } else {
                    format!("{}...", &why[..WHY_MAX])
                }),
            );
        }
    }
    let skipped: Vec<Value> = plan["skipped"]
        .as_object()
        .map(|s| s.keys().map(|k| json!(k)).collect())
        .unwrap_or_default();
    let mut rules_v = rules;
    if total_rules > RULES_SHOWN {
        rules_v.push(json!({"more": total_rules - RULES_SHOWN}));
    }
    let full = json!({
        "affected": {
            "rules": rules_v,
            "selected": selected,
            "skipped": skipped,
            "everything": plan["everything"].as_bool().unwrap_or(false),
        }
    });
    if full.to_string().len() <= ANSWER_MAX {
        return full;
    }
    // Still too big (a very long path list): names only, never half a reason.
    json!({
        "affected": {
            "rules": total_rules,
            "selected": selected.keys().cloned().collect::<Vec<_>>(),
            "skipped": skipped,
            "everything": plan["everything"].as_bool().unwrap_or(false),
            "truncated": true,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This worktree's root (the crate's manifest dir two up).
    fn worktree() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .to_path_buf()
    }

    /// docs/commands.json cannot drift from the prose the same agents read (the codemap.test.mjs pattern): small,
    /// a JSON object, and every command it names is a verbatim command AGENTS.md gives.
    #[test]
    fn commands_json_is_small_and_mirrors_agents_md() {
        let root = worktree();
        let text = std::fs::read_to_string(root.join(COMMANDS)).unwrap();
        assert!(text.len() <= COMMANDS_MAX, "{} B", text.len());
        let v: Value = crate::json_from_str(&text).unwrap();
        assert!(v.is_object());
        let agents = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        fn leaves(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::String(s) => out.push(s.clone()),
                Value::Array(a) => a.iter().for_each(|x| leaves(x, out)),
                Value::Object(m) => m.values().for_each(|x| leaves(x, out)),
                _ => {}
            }
        }
        let mut cmds = vec![];
        leaves(&v, &mut cmds);
        assert!(cmds.len() >= 10, "{cmds:?}");
        for c in &cmds {
            assert!(agents.contains(c.as_str()), "not in AGENTS.md: {c}");
        }
    }

    /// The shrink stages keep a huge plan inside the budget with names, never half a reason.
    #[test]
    fn affected_json_shrinks_a_huge_plan_without_half_answers() {
        let rules: Vec<Value> = (0..40)
            .map(|i| json!({"path": format!("crates/core/src/f{i}.rs"), "rule": "rust-crate"}))
            .collect();
        let selected: serde_json::Map<String, Value> = (0..8)
            .map(|i| (format!("check{i}"), json!("x".repeat(WHY_MAX + 50))))
            .collect();
        let plan = json!({
            "everything": false,
            "rules": rules,
            "selected": selected,
            "skipped": {"site tests": "not affected"},
        });
        let v = affected_json(&plan);
        assert!(v.to_string().len() <= ANSWER_MAX, "{}", v.to_string().len());
        for r in plan["rules"].as_array().unwrap() {
            assert!(r["path"].as_str().unwrap().len() < 200);
        }
    }

    /// The root walk finds the checkout from inside a nested folder and refuses outside one.
    #[test]
    fn root_from_finds_the_checkout_and_refuses_nowhere() {
        let root = worktree();
        assert_eq!(root_from(&root.join("crates/seq-mcp/src")).unwrap(), root);
        assert!(root_from(Path::new("/")).is_err());
    }
}
