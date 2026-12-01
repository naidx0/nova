//! The `<sequence>` preamble a turn starts with, per client kind and vendor turn, as one JSON object on stdout.
//! `scripts/harness-bytes.mjs` runs it next to `seqd mcp` (tool list and instructions) to total Nova's overhead per
//! model request. The kinds use the core builders the app uses, with a fixed teammate so the numbers are repeatable.
use sequence_core::context::{brief_in, with_noted_preamble, with_preamble, Setting};
use serde_json::{json, Value};

fn main() {
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "juniper", "name": "Juniper", "role": "Release manager", "agent": "claude"
    }))
    .expect("a teammate");
    let persona = format!(
        "{}\n{}",
        sequence_core::teammates::profile(&mate, None),
        sequence_core::matememory::prompt_block(&[])
    );
    // (kind, the role lines its turn carries, whether the host adds a preamble at all). `seqd brief` sends the brief
    // file as the prompt, with no preamble.
    let kinds: [(&str, Option<String>, bool); 4] = [
        ("lead", Some(brief_in(Setting::Chat, None)), true),
        ("child_max_depth", None, true),
        (
            "teammate",
            Some(brief_in(Setting::Chat, Some(&persona))),
            true,
        ),
        ("seqd_brief", None, false),
    ];
    let mut out = serde_json::Map::new();
    for (kind, role, preamble) in kinds {
        let size = |p: String| if preamble { p.len() } else { 0 };
        // Polish 1.2: Claude reads the tools note in the MCP instructions, so its turns carry the role lines only; a
        // Codex or ACP session gets the note on its first turn.
        let role_only = size(with_preamble(role.as_deref(), ""));
        let noted = size(with_noted_preamble(role.as_deref(), ""));
        out.insert(
            kind.into(),
            json!({
                "claude_first": role_only,
                "claude_next": role_only,
                "codex_first": noted,
                "codex_next": role_only,
            }),
        );
    }
    println!("{}", Value::Object(out));
}
