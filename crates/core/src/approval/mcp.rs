//! The stdio MCP server `seqd mcp-approve` runs for Claude Code and its socket client.
use super::Decision;
use crate::refusal::Refusal;
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

pub const MCP_SERVER: &str = "seq";
pub const MCP_TOOL: &str = "approve";
/// Value for Claude's `--permission-prompt-tool`.
pub fn claude_prompt_tool() -> String {
    format!("mcp__{MCP_SERVER}__{MCP_TOOL}")
}
/// Value for Claude's `--mcp-config`.
pub fn claude_mcp_config(seqd: &str, socket: &str, run_id: &str) -> String {
    json!({"mcpServers": {MCP_SERVER: {"command": seqd, "args": ["mcp-approve", "--socket", socket, "--run", run_id]}}}).to_string()
}

/// Minimal stdio MCP server exposing one tool, `approve`, in the shape Claude Code's
/// `--permission-prompt-tool` expects. `ask` forwards (tool, input) and returns a decision.
/// Handwritten JSON-RPC (initialize, tools/list, tools/call, ping) to keep the binary small.
pub async fn serve_mcp_stdio<R, W, F, Fut>(reader: R, mut writer: W, ask: F) -> std::io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
    F: Fn(String, Value) -> Fut,
    Fut: std::future::Future<Output: Into<(Decision, Option<String>)>>,
{
    let mut lines = reader.lines();
    while let Some(line) = lines.next_line().await? {
        let Ok(msg) = crate::json_from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // notifications need no reply
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let result = match method {
            "initialize" => {
                json!({"protocolVersion": msg.pointer("/params/protocolVersion").cloned().unwrap_or(json!("2025-06-18")),
                "capabilities": {"tools": {}}, "serverInfo": {"name": "sequence-approvals", "version": env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            "tools/list" => {
                json!({"tools": [{"name": MCP_TOOL, "description": "Ask the Sequence user to approve a tool call.",
                "inputSchema": {"type": "object", "properties": {"tool_name": {"type": "string"}, "input": {"type": "object"}, "tool_use_id": {"type": "string"}}, "required": ["tool_name", "input"]}}]})
            }
            "tools/call" => {
                let args = msg
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_default();
                let tool = args
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let input = args.get("input").cloned().unwrap_or(json!({}));
                let (d, why) = ask(tool.clone(), input.clone()).await.into();
                let verdict = if d.allowed() {
                    json!({"behavior": "allow", "updatedInput": input})
                } else {
                    json!({"behavior": "deny", "message": why.unwrap_or_else(|| Refusal::refused(&tool).message())})
                };
                json!({"content": [{"type": "text", "text": verdict.to_string()}]})
            }
            _ => {
                let e = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}});
                writer.write_all(format!("{e}\n").as_bytes()).await?;
                writer.flush().await?;
                continue;
            }
        };
        writer
            .write_all(
                format!(
                    "{}\n",
                    json!({"jsonrpc": "2.0", "id": id, "result": result})
                )
                .as_bytes(),
            )
            .await?;
        writer.flush().await?;
    }
    Ok(())
}

/// Client side of the socket, used by `seqd mcp-approve`.
pub async fn ask_over_socket(
    path: &std::path::Path,
    run: &str,
    tool: &str,
    input: &Value,
) -> Decision {
    ask_over_socket_why(path, run, tool, input).await.0
}

/// [`ask_over_socket`], also reading the refusal's message the app sent with a deny (`"why"`, none
/// from an older app).
pub async fn ask_over_socket_why(
    path: &std::path::Path,
    run: &str,
    tool: &str,
    input: &Value,
) -> (Decision, Option<String>) {
    async fn go(
        path: &std::path::Path,
        line: String,
    ) -> std::io::Result<(Decision, Option<String>)> {
        let (r, mut w) = crate::ipc::connect(path).await?;
        w.write_all(line.as_bytes()).await?;
        let mut l = tokio::io::BufReader::new(r).lines();
        let resp = l.next_line().await?.unwrap_or_default();
        let v: Value = crate::json_from_str(&resp).unwrap_or_default();
        Ok((
            serde_json::from_value(v["decision"].clone()).unwrap_or(Decision::Deny),
            v["why"].as_str().map(String::from),
        ))
    }
    go(
        path,
        format!("{}\n", json!({"run": run, "tool": tool, "input": input})),
    )
    .await
    .unwrap_or((Decision::Deny, None))
}
