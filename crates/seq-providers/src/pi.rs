//! Pi over `pi --mode rpc`: newline-delimited JSON commands and events on stdio.
//! Modeled on Pi's RPC host contract: requests carry a unique string id, responses are
//! `{"type":"response","id":...,"success":true,"data":...}`, and every other object is an event.
use crate::{proc, AgentEvent, Decision, Error, Result, Session, SessionSpec};
use async_trait::async_trait;
use process_wrap::tokio::ChildWrapper;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, Mutex as AMutex};

type Answer = oneshot::Sender<std::result::Result<Value, String>>;
type Pending = Arc<Mutex<HashMap<String, (bool, Answer)>>>;

fn fail_pending(pending: &Pending, why: &str) {
    for (_, (_, tx)) in pending.lock().unwrap().drain() {
        let _ = tx.send(Err(why.into()));
    }
}

fn step_status(v: &Value) -> sequence_core::StepStatus {
    match v["status"].as_str().unwrap_or("") {
        "failed" | "error" => sequence_core::StepStatus::Failed,
        _ => sequence_core::StepStatus::Done,
    }
}

/// The run's model and effort asks travel as `seq-pi:` markers in providers.json, because Pi takes both over RPC after
/// its session exists, never as process argv. They are read here and filtered before spawn.
const PI_MARK: &str = "seq-pi:";

fn wanted_options(args: &[String]) -> (Option<String>, Option<String>) {
    let mut model = None;
    let mut effort = None;
    for a in args {
        let Some(rest) = a.strip_prefix(PI_MARK) else {
            continue;
        };
        let Some((kind, value)) = rest.split_once('=') else {
            continue;
        };
        match kind {
            "model" => model = Some(value.to_string()),
            "effort" => effort = Some(value.to_string()),
            _ => {}
        }
    }
    (model, effort)
}

fn usage(v: &Value) -> Option<AgentEvent> {
    let u = v.get("usage")?.as_object()?;
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    Some(AgentEvent::Usage {
        input_tokens: n("input"),
        output_tokens: n("output"),
        cache_read_tokens: n("cacheRead"),
        cache_creation_tokens: n("cacheWrite"),
        reasoning_tokens: n("reasoning"),
        context_tokens: n("totalTokens"),
        context_window: n("contextWindow"),
        calls: Default::default(),
        cost_micro_usd: u
            .get("cost")
            .and_then(Value::as_f64)
            .map(|c| (c * 1_000_000.0).round() as u64),
    })
}

/// One Pi event as Sequence events. Unknown and lifecycle-only events are intentionally silent.
pub fn map_event(v: &Value) -> Vec<AgentEvent> {
    match v["type"].as_str().unwrap_or("") {
        "message_update" => {
            let d = &v["assistantMessageEvent"];
            match d["type"].as_str().unwrap_or("") {
                "text_delta" => vec![AgentEvent::Text {
                    delta: d["delta"].as_str().unwrap_or("").into(),
                    phase: None,
                }],
                "thinking_delta" => vec![AgentEvent::Thinking {
                    text: d["delta"].as_str().unwrap_or("").into(),
                }],
                _ => vec![],
            }
        }
        "tool_execution_start" | "tool_execution_update" | "tool_execution_end" => {
            let id = v["toolCallId"]
                .as_str()
                .or_else(|| v["id"].as_str())
                .map(str::to_string);
            let input = v.get("args").cloned().unwrap_or(Value::Null);
            let label = v["title"]
                .as_str()
                .or_else(|| v["toolName"].as_str())
                .or_else(|| v["name"].as_str())
                .unwrap_or("Tool")
                .to_string();
            let status = if v["type"].as_str() == Some("tool_execution_end") {
                step_status(v)
            } else {
                sequence_core::StepStatus::Running
            };
            vec![AgentEvent::Step {
                kind: sequence_core::StepKind::Tool,
                label,
                target: input["command"].as_str().unwrap_or("").into(),
                status,
                id,
                detail: None,
                added: None,
                removed: None,
                patch: None,
                exit_code: v["exitCode"].as_i64().map(|n| n as i32),
                output_hash: None,
                duration_ms: v["durationMs"].as_u64(),
                place: None,
                output: None,
                output_bytes: None,
                tool: None,
                result: None,
            }]
        }
        "message_end" => {
            let mut out = vec![];
            let message = &v["message"];
            if message["role"].as_str() == Some("assistant")
                && message["stopReason"].as_str() == Some("error")
            {
                out.push(AgentEvent::Error {
                    message: message["errorMessage"]
                        .as_str()
                        .unwrap_or("Pi's model call failed")
                        .into(),
                });
            }
            out.extend(usage(message));
            out
        }
        "extension_ui_request" if v["method"].as_str() == Some("confirm") => {
            let title = v["title"].as_str().unwrap_or("Pi asks to continue");
            let tool = title
                .strip_prefix("Allow ")
                .and_then(|t| t.strip_suffix('?'))
                .unwrap_or("")
                .to_string();
            vec![AgentEvent::Approval {
                id: v["id"].as_str().unwrap_or_default().into(),
                label: title.into(),
                tool,
                input: v.clone(),
            }]
        }
        "extension_ui_request" => vec![],
        "agent_settled" => vec![AgentEvent::Done {
            summary: String::new(),
        }],
        "error" => vec![AgentEvent::Error {
            message: v["message"]
                .as_str()
                .or_else(|| v["error"].as_str())
                .unwrap_or("Pi reported an error")
                .into(),
        }],
        _ => vec![],
    }
}

pub struct PiSession {
    id: Option<String>,
    child: Option<Box<dyn ChildWrapper>>,
    stdin: Arc<AMutex<ChildStdin>>,
    pending: Pending,
    events: mpsc::Receiver<AgentEvent>,
    next: Arc<AtomicU64>,
}

impl PiSession {
    /// Start `pi --mode rpc`, attach or create its session and learn the session file Pi persists.
    pub async fn start(spec: SessionSpec) -> Result<Self> {
        let (asked_model, asked_effort) = wanted_options(&spec.args);
        let mut spec = spec;
        spec.args.retain(|a| !a.starts_with(PI_MARK));
        let mut transport = vec!["--mode".into(), "rpc".into()];
        if let Some(file) = spec.resume.as_deref() {
            transport.extend(["--session".into(), file.into()]);
        }
        let (mut child, tail) = proc::spawn_tailed(&spec, &transport)?;
        let stdin = Arc::new(AMutex::new(child.stdin().take().ok_or(Error::Closed)?));
        let stdout = child.stdout().take().ok_or(Error::Closed)?;
        let pending: Pending = Arc::default();
        let (tx, events) = mpsc::channel(256);
        let init_events = tx.clone();
        let p2 = pending.clone();
        let dialog_stdin = stdin.clone();
        let tail2 = tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut handled = false;
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        // Pi frames end at LF only; U+2028/U+2029 are ordinary characters here.
                        let line = line.strip_suffix('\r').unwrap_or(&line);
                        if line.trim().is_empty() {
                            continue;
                        }
                        let Ok(v) = serde_json::from_str::<Value>(line) else {
                            let _ = tx
                                .send(AgentEvent::Raw {
                                    line: line.to_string(),
                                })
                                .await;
                            continue;
                        };
                        if v["type"].as_str() == Some("response") {
                            if let Some(id) = v["id"].as_str() {
                                let pending = p2.lock().unwrap().remove(id);
                                if let Some((prompt, answer)) = pending {
                                    let result = if v["success"].as_bool() == Some(true) {
                                        Ok(v.get("data").cloned().unwrap_or(Value::Null))
                                    } else {
                                        Err(v["error"]
                                            .as_str()
                                            .unwrap_or("Pi command failed")
                                            .to_string())
                                    };
                                    if prompt {
                                        handled = result
                                            .as_ref()
                                            .is_ok_and(|data| data["disposition"] == "handled");
                                    }
                                    let _ = answer.send(result);
                                    if prompt && handled {
                                        let _ = tx
                                            .send(AgentEvent::Done {
                                                summary: String::new(),
                                            })
                                            .await;
                                    }
                                }
                            }
                            continue;
                        }
                        // A handled command may also be followed by a settlement for the same prompt.
                        if handled && v["type"] == "agent_settled" {
                            continue;
                        }
                        if v["type"] == "extension_ui_request"
                            && matches!(v["method"].as_str(), Some("select" | "input" | "editor"))
                        {
                            let cancel = json!({"type":"extension_ui_response","id":v["id"],"cancelled":true});
                            if Self::write_command(&dialog_stdin, cancel).await.is_err() {
                                let _ = tx
                                    .send(AgentEvent::Error {
                                        message: "Could not cancel the Pi dialog.".into(),
                                    })
                                    .await;
                                break;
                            }
                            continue;
                        }
                        for ev in map_event(&v) {
                            if tx.send(ev).await.is_err() {
                                return;
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
            fail_pending(&p2, "pi process closed stdout");
            let mut ev = crate::exited();
            if let AgentEvent::Exit { stderr_tail, .. } = &mut ev {
                *stderr_tail = tail2.settled(std::time::Duration::from_millis(250)).await;
            }
            let _ = tx.send(ev).await;
        });
        let mut s = Self {
            id: spec.resume.clone(),
            child: Some(child),
            stdin,
            pending,
            events,
            next: Arc::new(AtomicU64::new(1)),
        };
        if spec.resume.is_none() {
            s.request(json!({"type":"new_session"})).await?;
        }
        if let Some(model) = asked_model.as_deref().filter(|m| *m != "default") {
            let inventory = s
                .request(json!({"type":"get_available_models"}))
                .await
                .unwrap_or(Value::Null);
            let models = inventory["models"].as_array();
            let found = models.and_then(|list| {
                list.iter().find_map(|m| {
                    let provider = m["provider"].as_str()?;
                    let id = m["id"].as_str()?;
                    (format!("{provider}/{id}") == model)
                        .then(|| (provider.to_string(), id.to_string()))
                })
            });
            let (provider, model_id) = found
                .or_else(|| {
                    let (provider, id) = model.split_once('/')?;
                    (!provider.is_empty() && !id.is_empty())
                        .then(|| (provider.to_string(), id.to_string()))
                })
                .ok_or_else(|| {
                    Error::Protocol(format!("Pi model {model:?} must use provider/model format"))
                })?;
            s.request(json!({
                "type": "set_model",
                "provider": provider,
                "modelId": model_id
            }))
            .await?;
        }
        if let Some(effort) = asked_effort.as_deref() {
            s.request(json!({"type":"set_thinking_level","level":effort}))
                .await?;
        }
        let state = s.request(json!({"type":"get_state"})).await?;
        let file = state["sessionFile"]
            .as_str()
            .ok_or_else(|| Error::Protocol("Pi get_state returned no sessionFile".into()))?;
        s.id = Some(file.into());
        let model = state["model"]["id"].as_str().unwrap_or("").to_string();
        let _ = init_events
            .send(AgentEvent::Session {
                session_id: file.into(),
                model,
            })
            .await;
        Ok(s)
    }

    async fn write_command(stdin: &AMutex<ChildStdin>, command: Value) -> Result<()> {
        let mut line =
            crate::json_to_string(&command).map_err(|e| Error::Protocol(e.to_string()))?;
        line.push('\n');
        let mut stdin = stdin.lock().await;
        stdin.write_all(line.as_bytes()).await.map_err(Error::Spawn)
    }

    async fn request(&mut self, mut command: Value) -> Result<Value> {
        let id = format!("seq-{}", self.next.fetch_add(1, Ordering::SeqCst));
        command["id"] = json!(id);
        let (tx, rx) = oneshot::channel();
        let prompt = command["type"] == "prompt";
        self.pending
            .lock()
            .unwrap()
            .insert(id.clone(), (prompt, tx));
        if let Err(e) = Self::write_command(&self.stdin, command).await {
            self.pending.lock().unwrap().remove(&id);
            return Err(e);
        }
        match rx.await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(Error::Protocol(e)),
            Err(_) => Err(Error::Closed),
        }
    }
}

#[async_trait]
impl Session for PiSession {
    fn id(&self) -> Option<String> {
        self.id.clone()
    }

    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.events
    }

    async fn prompt(&mut self, text: &str) -> Result<()> {
        self.request(json!({
            "type": "prompt",
            "message": text,
            "streamingBehavior": "steer"
        }))
        .await
        .map(|_| ())
    }

    async fn steer(&mut self, text: &str) -> Result<()> {
        self.prompt(text).await
    }

    async fn interrupt(&mut self) -> Result<()> {
        self.request(json!({"type":"abort"})).await.map(|_| ())
    }

    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        // Pi's extension_ui_response is input to the host, not an RPC command: it has no response of its own.
        Self::write_command(
            &self.stdin,
            json!({
                "type": "extension_ui_response",
                "id": approval_id,
                "confirmed": matches!(decision, Decision::Allow | Decision::AllowAlways),
            }),
        )
        .await
    }

    async fn fork(&mut self) -> Result<String> {
        self.request(json!({"type":"fork"})).await?;
        let state = self.request(json!({"type":"get_state"})).await?;
        let file = state["sessionFile"]
            .as_str()
            .ok_or_else(|| Error::Protocol("Pi fork returned no sessionFile".into()))?;
        if Some(file) == self.id.as_deref() {
            return Err(Error::Protocol("Pi fork kept the same session file".into()));
        }
        self.id = Some(file.into());
        Ok(file.into())
    }

    async fn close(&mut self) {
        fail_pending(&self.pending, "pi session closed");
        if let Some(child) = self.child.take() {
            drop(child);
        }
    }
}
