//! The words of each protocol that a driver relies on, counted in what the installed programs really said.

use std::{collections::BTreeMap, fs, path::Path};

const CLAUDE: &[&str] = &[
    "claude_code_version",
    "supportedEffortLevels",
    "displayName",
    "\"type\":\"control_response\"",
    "\"subtype\":\"init\"",
    "\"isReplay\":true",
    "message_start",
    "content_block_start",
    "text_delta",
    "thinking_delta",
    "message_delta",
    "\"type\":\"tool_use\"",
    "\"type\":\"tool_result\"",
    "tool_use_result",
    "structuredPatch",
    "\"is_error\":true",
    "parent_tool_use_id",
    "\"subtype\":\"can_use_tool\"",
    "AskUserQuestion",
    "permission_suggestions",
    "decision_reason",
    "TaskCreate",
    "TaskUpdate",
    "TodoWrite",
    "cancel_async_message",
    "\"cancelled\":true",
    "\"subtype\":\"interrupt\"",
    "terminal_reason",
    "total_cost_usd",
    "modelUsage",
    "contextWindow",
    "\"status\":\"rejected\"",
    "resetsAt",
    "api_error_status",
    "startup_failure_reason",
    "set_model",
    "apply_flag_settings",
    "numMatches",
    "numFiles",
];
const CODEX: &[&str] = &[
    "requiresOpenaiAuth",
    "supportedReasoningEfforts",
    "displayName",
    "thread/start",
    "thread/resume",
    "turn/started",
    "turn/completed",
    "item/agentMessage/delta",
    "item/reasoning/summaryTextDelta",
    "item/reasoning/summaryPartAdded",
    "commandExecution",
    "commandActions",
    "aggregatedOutput",
    "exitCode",
    "fileChange",
    "mcpToolCall",
    "dynamicToolCall",
    "webSearch",
    "collabAgentToolCall",
    "imageView",
    "turn/plan/updated",
    "thread/tokenUsage/updated",
    "modelContextWindow",
    "turn/steer",
    "turn/interrupt",
    "\"status\":\"interrupted\"",
    "item/tool/requestUserInput",
    "\"isOther\"",
    "item/commandExecution/requestApproval",
    "item/fileChange/requestApproval",
    "item/permissions/requestApproval",
    "mcpServer/elicitation/request",
    "account/rateLimits/updated",
    "usedPercent",
    "usageLimitExceeded",
    "no rollout",
];
const ACP: &[&str] = &[
    "agentInfo",
    "agentVersion",
    "agentCapabilities",
    "\"steering\"",
    "configOptions",
    "thought_level",
    "availableModels",
    "reasoningEfforts",
    "session/new",
    "session/resume",
    "session/load",
    "session/delete",
    "session/set_config_option",
    "session/set_model",
    "agent_message_chunk",
    "agent_thought_chunk",
    "\"sessionUpdate\":\"tool_call\"",
    "\"sessionUpdate\":\"tool_call_update\"",
    "\"sessionUpdate\":\"plan\"",
    "usage_update",
    "config_option_update",
    "rawInput",
    "rawOutput",
    "locations",
    "\"type\":\"diff\"",
    "\"exit\"",
    "exit_code",
    "exitCode",
    "session/request_permission",
    "allow_once",
    "allow_always",
    "reject_once",
    "_x.ai/ask_user_question",
    "session/cancel",
    "_session/steering",
    "\"injected\"",
    "\"stopReason\":\"end_turn\"",
    "\"stopReason\":\"cancelled\"",
    "cachedReadTokens",
    "\"code\":-32000",
];

pub fn print(raw: &Path) {
    let mut logs: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for file in fs::read_dir(raw).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if let Some((agent, _)) = name.split_once('-').filter(|_| !name.contains("events")) {
            logs.entry(agent.into())
                .or_default()
                .push((name.clone(), fs::read_to_string(file.path()).unwrap_or_default()));
        }
    }
    for (agent, logs) in logs {
        let words = match &*agent {
            "claude" => CLAUDE,
            "codex" => CODEX,
            _ => ACP,
        };
        println!("\n## {}\n", logs[0].1.lines().next().unwrap_or_default().trim_start_matches("$ "));
        println!("| Shape | Lines | First seen in |\n|---|---|---|");
        for word in words {
            let count: usize =
                logs.iter().map(|(_, text)| text.lines().filter(|line| line.contains(word)).count()).sum();
            let first = logs.iter().find(|(_, text)| text.contains(word)).map_or("not seen for real", |(name, _)| name);
            println!("| `{}` | {count} | {first} |", word.replace('|', ""));
        }
    }
}
