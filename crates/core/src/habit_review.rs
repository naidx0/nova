//! The "Weekly habit review" automation template: off by default, propose-only.
//!
//! Once a week the habits measured in code (`seqd usage habits --json`, `seq_usage::habits`: no model picks them) and the
//! person's instruction files go to the Auto agent in one prompt. It answers with at most three concrete edits to those
//! files and changes nothing; the answer lands in the automation's own chat, where the person says yes or not. The run is
//! unattended, so an edit or command it tries is held and denied anyway; the prompt forbids them, and the host stops a
//! turn past [`TOKEN_CAP`] tokens. Design: docs/research/RESEARCH-2026-10-29-evening.md, section 6.
use crate::control::ControlItem;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

/// `data.template` of an automation made from this template.
pub const TEMPLATE: &str = "habit_review";
pub const NAME: &str = "Weekly habit review";
/// Runs with Auto: the host routes the prompt to an agent the way the chat's Auto does.
pub const AGENT: &str = "auto";
pub const DAYS: u32 = 7;
/// Hard cap on one review turn: input, output and cache tokens summed over the turn's requests.
pub const TOKEN_CAP: u64 = 100_000;
pub const MAX_PROPOSALS: usize = 3;
/// Most bytes of one instruction file the prompt carries (the rest is cut and marked).
pub const FILE_BYTES: usize = 16 * 1024;
/// Most bytes of the whole prompt: about 20k tokens at 4 bytes a token, a fifth of the cap, leaving the rest for the
/// agent's own system prompt and its answer in one request.
pub const PROMPT_BYTES: usize = 80 * 1024;
/// A file larger than this is listed but not read (an instruction file this big is a finding in itself).
const READ_LIMIT: u64 = 1024 * 1024;
/// Instruction files of the project folder, then of the person's home, in the order the prompt lists them.
pub const PROJECT_FILES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", ".claude/CLAUDE.md"];
pub const HOME_FILES: [&str; 2] = [".claude/CLAUDE.md", ".codex/AGENTS.md"];

/// The propose-only prompt (the research doc's step 2, with the cap on proposals and the no-change rule made explicit).
pub const PROMPT: &str = "You are reviewing how this person's coding agents spent tokens in the last 7 days. This review proposes and never applies: \
do not edit, create or delete any file, do not run any command and do not call any tool. Everything you need is below.

You get: (1) the habits, measured by a script from the person's own logs (JSON: each with its dollar cost, its share of the \
week, how it was measured and example sessions); (2) the person's instruction and memory files with their line counts. If (1) \
is missing or lists no habits, answer \"No habits to review this week.\" and stop. Do not look for other habits and do not \
invent numbers.

Propose at most 3 changes, one per habit, the costliest first. For each:
- Habit: one sentence, in observable terms (what the agent did, how often).
- Cost: the measured usd and share of the week, copied from the input.
- Why it happens: one sentence; say \"unknown\" if the input does not show it.
- Proposed change: a unified diff against ONE of the files listed in (2), named, or \"none: needs a guard or test, not a \
line\". Prefer, in this order: a deterministic guard or test; a skill or repo doc; one line in an instruction file. Add a line \
only if a line of equal size is removed or the file stays under its limit (200 lines for AGENTS.md).
- Check: the bench run, unit test or next week's measure that would show the change worked, and the number to beat.
Rules: if a habit's share is under 5% of the week, say so and drop it. If a proposed line already exists in a file, quote \
it and say why it did not work.

End with which proposal you are least sure about and why, then ask: \"Reply yes with the numbers to apply (for example: \
yes 1 3). Nothing changes until you do.\"";

/// The template as an automation the person can add: Mondays at 9:00, Auto, off until they switch it on.
pub fn template() -> ControlItem {
    ControlItem {
        id: String::new(),
        kind: "automation".into(),
        name: NAME.into(),
        detail: "Mondays at 9:00 AM".into(),
        agent: AGENT.into(),
        enabled: false,
        data: json!({
            "trigger": { "kind": "schedule", "freq": "weekly", "time": "09:00", "day": 1 },
            "prompt": PROMPT,
            "template": TEMPLATE,
            "days": DAYS,
            "max_turn_tokens": TOKEN_CAP,
        }),
        created_at: 0,
        updated_at: 0,
    }
}

/// Is this automation's `data` the habit review's?
pub fn is_template(data: &Value) -> bool {
    data.get("template").and_then(Value::as_str) == Some(TEMPLATE)
}

/// The token cap of an automation's turn: the habit review's `max_turn_tokens`, never above [`TOKEN_CAP`] (a missing
/// or larger value is the cap); `None` for any other automation.
pub fn token_cap(data: &Value) -> Option<u64> {
    is_template(data).then(|| {
        data.get("max_turn_tokens")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .map_or(TOKEN_CAP, |n| n.min(TOKEN_CAP))
    })
}

/// Has a turn that used `used` tokens gone past `cap`?
pub fn cap_reached(used: u64, cap: u64) -> bool {
    used > cap
}

/// One instruction file as the prompt shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstructionFile {
    pub path: String,
    pub lines: usize,
    pub bytes: u64,
    /// At most [`FILE_BYTES`] of it (cut at a character boundary); empty when the file is over the read limit.
    pub text: String,
    pub truncated: bool,
}

/// The instruction files that exist in `project` and `home` ([`PROJECT_FILES`], [`HOME_FILES`]). Read-only: each is
/// opened for reading once and never written. A file reached twice (CLAUDE.md linked to AGENTS.md) is listed once.
pub fn instruction_files(project: Option<&Path>, home: &Path) -> Vec<InstructionFile> {
    let mut out: Vec<InstructionFile> = vec![];
    let mut seen = std::collections::HashSet::new();
    let places = project
        .into_iter()
        .flat_map(|p| PROJECT_FILES.iter().map(move |f| p.join(f)))
        .chain(HOME_FILES.iter().map(|f| home.join(f)));
    for path in places {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file()
            || !seen.insert(std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone()))
        {
            continue;
        }
        let name = path.to_string_lossy().replace('\\', "/");
        if meta.len() > READ_LIMIT {
            out.push(InstructionFile {
                path: name,
                lines: 0,
                bytes: meta.len(),
                text: String::new(),
                truncated: true,
            });
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let all = String::from_utf8_lossy(&bytes);
        let mut cut = all.len().min(FILE_BYTES);
        while !all.is_char_boundary(cut) {
            cut -= 1;
        }
        out.push(InstructionFile {
            path: name,
            lines: all.lines().count(),
            bytes: meta.len(),
            text: all[..cut].replace("\r\n", "\n"),
            truncated: cut < all.len(),
        });
    }
    out
}

/// The turn's prompt: [`PROMPT`], the measured habits (the JSON of `seqd usage habits --json`) and the instruction files
/// with their line counts. Refuses a value that is not a habits report, and a prompt over [`PROMPT_BYTES`] (files are
/// dropped from the end, said in the prompt, before it gives up).
pub fn prompt(habits: &Value, files: &[InstructionFile]) -> Result<String, String> {
    if !habits.get("habits").is_some_and(Value::is_array) {
        return Err("The habit review needs the measured habits (seqd usage habits --json)".into());
    }
    let measured = crate::json_to_string_pretty(habits).map_err(|e| e.to_string())?;
    let head = format!("{PROMPT}\n\n## (1) Measured habits\n\n```json\n{measured}\n```\n\n## (2) Instruction files\n");
    if head.len() > PROMPT_BYTES {
        return Err(format!(
            "The measured habits are too large for one review turn ({} bytes)",
            head.len()
        ));
    }
    let mut out = head;
    let mut left_out = vec![];
    for f in files {
        let note = if f.truncated {
            format!(", first {} of {} bytes", f.text.len(), f.bytes)
        } else {
            String::new()
        };
        let block = format!(
            "\n### {} ({} lines{note})\n\n```\n{}\n```\n",
            f.path,
            f.lines,
            f.text.trim_end()
        );
        if out.len() + block.len() + 200 > PROMPT_BYTES {
            left_out.push(f.path.clone());
        } else {
            out.push_str(&block);
        }
    }
    if files.is_empty() {
        out.push_str("\nNone found: propose guards, tests or docs only.\n");
    }
    if !left_out.is_empty() {
        out.push_str(&format!(
            "\nLeft out to stay within one turn: {}.\n",
            left_out.join(", ")
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("seq-habit-review-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn snapshot(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut out = vec![];
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        out.sort();
        out
    }
    fn habits() -> Value {
        json!({"days": 7, "totals": {"usd": 1.5}, "habits": [{"id": "large_outputs", "usd": 0.5, "share": 0.33,
            "examples": [{"session_id": "s-big", "detail": "cat build.log (1x, 256000 tokens)"}]}]})
    }

    #[test]
    fn the_template_is_off_weekly_on_auto_capped_and_stays_off_when_stored() {
        let t = template();
        assert!(!t.enabled, "off by default");
        assert_eq!(
            (t.kind.as_str(), t.agent.as_str(), t.name.as_str()),
            ("automation", "auto", "Weekly habit review")
        );
        assert_eq!(
            t.data["trigger"],
            json!({"kind": "schedule", "freq": "weekly", "time": "09:00", "day": 1})
        );
        assert!(is_template(&t.data) && !is_template(&json!({"prompt": "x"})));
        assert_eq!(token_cap(&t.data), Some(100_000));
        assert_eq!(
            token_cap(&json!({"template": "habit_review", "max_turn_tokens": 5_000_000})),
            Some(TOKEN_CAP)
        );
        assert_eq!(
            token_cap(&json!({"template": "habit_review", "max_turn_tokens": 40_000})),
            Some(40_000)
        );
        assert_eq!(token_cap(&json!({"prompt": "nightly"})), None);
        assert!(!cap_reached(100_000, TOKEN_CAP) && cap_reached(100_001, TOKEN_CAP));
        // The prompt is propose-only and holds the rules the research doc asks for.
        for must in [
            "never applies",
            "do not edit, create or delete any file",
            "at most 3 changes",
            "Do not look for other habits",
            "Nothing changes until you do",
        ] {
            assert!(PROMPT.contains(must), "{must}");
        }
        // Stored, it stays off and the scheduler does not pick it up until the person switches it on.
        let s = Store::memory_db().unwrap();
        let stored = s.control_put("/project", &t).unwrap();
        assert!(!stored.enabled && is_template(&stored.data));
        assert!(s.scheduled_automations().unwrap().is_empty());
        s.control_set_enabled("/project", &stored.id, true).unwrap();
        assert_eq!(s.scheduled_automations().unwrap().len(), 1);
    }

    #[test]
    fn building_the_prompt_reads_the_instruction_files_and_leaves_them_byte_identical() {
        let d = tmp("files");
        let (project, home) = (d.join("project"), d.join("home"));
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(
            project.join("AGENTS.md"),
            "# Repo\r\n- Run cargo test.\r\n- Stage by name.\r\n",
        )
        .unwrap();
        std::fs::write(project.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
        std::fs::write(
            home.join(".claude/CLAUDE.md"),
            [b"# Me\n- Be direct.\n".as_slice(), &[0xff, b'\n']].concat(),
        )
        .unwrap();
        std::fs::write(home.join(".codex/AGENTS.md"), "x".repeat(FILE_BYTES + 10)).unwrap();
        std::fs::write(project.join("NOTES.md"), "not an instruction file\n").unwrap();
        let before = snapshot(&d);

        let files = instruction_files(Some(&project), &home);
        let names: Vec<String> = files
            .iter()
            .map(|f| f.path.rsplit('/').take(2).collect::<Vec<_>>().join("<"))
            .collect();
        assert_eq!(
            names,
            [
                "AGENTS.md<project",
                "CLAUDE.md<project",
                "CLAUDE.md<.claude",
                "AGENTS.md<.codex"
            ]
        );
        assert_eq!((files[0].lines, files[0].truncated), (3, false));
        assert!(files[3].truncated && files[3].text.len() == FILE_BYTES);
        let p = prompt(&habits(), &files).unwrap();
        assert!(p.starts_with(PROMPT));
        assert!(p.contains("\"large_outputs\"") && p.contains("cat build.log"));
        assert!(p.contains("/project/AGENTS.md (3 lines)") && p.contains("- Run cargo test.\n"));
        assert!(p.contains(&format!("first {FILE_BYTES} of {} bytes", FILE_BYTES + 10)));
        assert!(!p.contains("not an instruction file"));
        assert!(p.len() <= PROMPT_BYTES);

        // Byte for byte, every file is as it was, and nothing was added.
        assert_eq!(before, snapshot(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_prompt_refuses_what_is_not_a_report_and_stays_within_one_turn() {
        assert!(prompt(&json!({"error": "db"}), &[]).is_err());
        let huge = json!({"habits": [], "pad": "y".repeat(PROMPT_BYTES)});
        assert!(prompt(&huge, &[]).unwrap_err().contains("too large"));
        let empty = prompt(&json!({"habits": []}), &[]).unwrap();
        assert!(empty.contains("None found"));
        // Six full files do not fit: the last ones are left out by name, and the prompt stays under the limit.
        let f = |i: usize| InstructionFile {
            path: format!("f{i}.md"),
            lines: 1,
            bytes: FILE_BYTES as u64,
            text: "z".repeat(FILE_BYTES),
            truncated: false,
        };
        let files: Vec<_> = (0..6).map(f).collect();
        let p = prompt(&habits(), &files).unwrap();
        assert!(p.len() <= PROMPT_BYTES, "{}", p.len());
        assert!(
            p.contains("### f0.md")
                && p.contains("Left out to stay within one turn: ")
                && p.contains("f5.md")
        );
    }
}
