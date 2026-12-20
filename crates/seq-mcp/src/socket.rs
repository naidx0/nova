//! Line-JSON socket between `seqd mcp` (spawned by an agent) and the process that owns the
//! harness (app or daemon). Request: `{"op": ..., "caller": {...}, ...}`. One request per connection.
//! A request without `op` is treated as the legacy `mcp-approve` shape `{run, tool, input}`.
use crate::{
    ArtifactArgs, ArtifactRef, BotCreateArgs, BrainArgs, BrowserArgs, BrowserOut, Caller, Caps,
    ChatsArgs, ComputerOut, ConnectorGrant, CorpusArgs, Decision, DelegateArgs, EditedThread,
    Harness, HarnessError, InboxView, MemoryEntry, RoutineSetArgs, TaskResult, TeamThread,
    TeamTranscript, TeammateMemoryArgs, ThreadEdit, TokenScope, WorkspaceArgs, WorktreeArgs,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncWriteExt, BufReader};

pub struct SocketHarness {
    pub path: PathBuf,
}

impl SocketHarness {
    /// The response's `ok` payload; [`call_full`] for callers that also read envelope fields.
    async fn call(&self, req: Value) -> Result<Value, HarnessError> {
        Ok(self.call_full(req).await?["ok"].clone())
    }
    /// The whole response envelope: `ok` plus any peer fields the op adds (the `why` of a denied
    /// `approve`, none from an older host).
    async fn call_full(&self, mut req: Value) -> Result<Value, HarnessError> {
        // The run's secret (set by the app in this server's environment) proves the request is from that run.
        if let Ok(t) = std::env::var("SEQ_RUN_TOKEN") {
            if !t.is_empty() {
                req["token"] = Value::String(t);
            }
        }
        {
            let payload = format!("{req}\n");
            let (r, _w) = sequence_core::ipc::connect_and_write(&self.path, payload.as_bytes())
                .await
                .map_err(|e| HarnessError::Failed(format!("harness unreachable: {e}")))?;
            let line = sequence_core::ipc::bounded_line(
                &mut BufReader::new(r),
                sequence_core::ipc::REQUEST_LINE_MAX,
            )
            .await
            .ok_or_else(|| HarnessError::Failed("harness answer ended or was overlong".into()))?;
            let v: Value =
                crate::json_from_str(&line).map_err(|e| HarnessError::Failed(e.to_string()))?;
            if let Some(e) = v.get("error") {
                return Err(serde_json::from_value(e.clone())
                    .unwrap_or_else(|_| HarnessError::Failed(e.to_string())));
            }
            Ok(v)
        }
    }
}

#[async_trait]
impl Harness for SocketHarness {
    /// The host's capabilities for this run. Fails closed: a failed request, a reply that is not a `Caps`,
    /// and a reply that never says `read_only` all mean the run only reads. Only an explicit
    /// `read_only: false` opens its writes.
    async fn caps(&self, caller: &Caller) -> Caps {
        let Ok(v) = self.call(json!({"op":"caps","caller":caller})).await else {
            return Caps {
                read_only: true,
                ..Caps::default()
            };
        };
        // `read_only: false` is honored only when the whole payload decodes: a reply the Caps shape
        // rejects is a failed answer, and a failed answer is read only.
        let Ok(mut caps) = serde_json::from_value::<Caps>(v.clone()) else {
            return Caps {
                read_only: true,
                ..Caps::default()
            };
        };
        caps.read_only = v.get("read_only") != Some(&Value::Bool(false));
        caps
    }
    /// The person's linked computers, from the app. A failed request or a reply that is not that list offers none.
    async fn machines(&self, caller: &Caller) -> Vec<crate::LinkedMachine> {
        match self.call(json!({"op":"machines","caller":caller})).await {
            Ok(v) => serde_json::from_value(v).unwrap_or_default(),
            Err(_) => vec![],
        }
    }
    async fn approve(&self, caller: &Caller, tool: &str, input: &Value) -> Decision {
        self.approve_why(caller, tool, input).await.0
    }
    async fn approve_why(
        &self,
        caller: &Caller,
        tool: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        // Fail closed: any transport or parse error is a denial.
        match self
            .call_full(json!({"op":"approve","caller":caller,"tool":tool,"input":input}))
            .await
        {
            Ok(v) => (
                serde_json::from_value(v["ok"].clone()).unwrap_or(Decision::Deny),
                v["why"].as_str().map(String::from),
            ),
            Err(_) => (Decision::Deny, None),
        }
    }
    async fn delegate(&self, caller: &Caller, task: &DelegateArgs) -> Result<String, HarnessError> {
        if task.profile.is_some() {
            return Err(HarnessError::Failed(
                "delegate profile is unsupported".into(),
            ));
        }
        let v = self
            .call(json!({"op":"delegate","caller":caller,"agent":task.agent,"prompt":task.prompt,"title":task.title,"model":task.model,"effort":task.effort,"teammate":task.teammate,"profile":task.profile,"readonly":task.readonly,"folder":task.folder,"machine":task.machine}))
            .await?;
        Ok(v.as_str().unwrap_or_default().into())
    }
    async fn await_task(
        &self,
        caller: &Caller,
        task_id: &str,
        timeout_ms: u64,
    ) -> Result<TaskResult, HarnessError> {
        let v = self
            .call(json!({"op":"await","caller":caller,"task_id":task_id,"timeout_ms":timeout_ms}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn threads(&self, caller: &Caller) -> Result<Vec<TeamThread>, HarnessError> {
        let v = self.call(json!({"op":"threads","caller":caller})).await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn thread_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        self.thread_read_page(caller, thread_id, limit, 0).await
    }
    async fn thread_read_page(
        &self,
        caller: &Caller,
        thread_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        let v = self
            .call(json!({"op":"thread_read","caller":caller,"thread_id":thread_id,"limit":limit,"offset":offset}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn thread_message(
        &self,
        caller: &Caller,
        thread_id: i64,
        prompt: &str,
    ) -> Result<String, HarnessError> {
        let v = self
            .call(json!({"op":"thread_message","caller":caller,"thread_id":thread_id,"prompt":prompt}))
            .await?;
        Ok(v.as_str().unwrap_or_default().into())
    }
    async fn thread_archive(
        &self,
        caller: &Caller,
        thread_id: i64,
        archived: bool,
    ) -> Result<TeamThread, HarnessError> {
        let v = self
            .call(json!({"op":"thread_archive","caller":caller,"thread_id":thread_id,"archived":archived}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn bot_create(&self, caller: &Caller, a: &BotCreateArgs) -> Result<Value, HarnessError> {
        self.call(json!({"op":"bot_create","caller":caller,"args":a}))
            .await
    }
    async fn routine_set(
        &self,
        caller: &Caller,
        a: &RoutineSetArgs,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"routine_set","caller":caller,"args":a}))
            .await
    }
    async fn thread_edit(
        &self,
        caller: &Caller,
        thread_id: Option<i64>,
        edit: &ThreadEdit,
    ) -> Result<EditedThread, HarnessError> {
        let v = self
            .call(json!({"op":"thread_edit","caller":caller,"thread_id":thread_id,"edit":edit}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn thread_stop(
        &self,
        caller: &Caller,
        thread_id: i64,
    ) -> Result<TeamThread, HarnessError> {
        let v = self
            .call(json!({"op":"thread_stop","caller":caller,"thread_id":thread_id}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn handoff(
        &self,
        caller: &Caller,
        to: i64,
        stage: &str,
        body: &str,
    ) -> Result<i64, HarnessError> {
        let v = self
            .call(json!({"op":"handoff","caller":caller,"to":to,"stage":stage,"body":body}))
            .await?;
        v.as_i64()
            .ok_or_else(|| HarnessError::Failed("no handoff id".into()))
    }
    async fn inbox(&self, caller: &Caller) -> Result<InboxView, HarnessError> {
        let v = self.call(json!({"op":"inbox","caller":caller})).await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn memory_read(
        &self,
        caller: &Caller,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        self.memory_read_scoped(caller, query, None, limit).await
    }
    async fn memory_read_scoped(
        &self,
        caller: &Caller,
        query: &str,
        scope: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        let v = self
            .call(json!({"op":"memory_read","caller":caller,"query":query,"scope":scope,"limit":limit}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn memory_write(&self, caller: &Caller, entry: MemoryEntry) -> Result<(), HarnessError> {
        self.call(json!({"op":"memory_write","caller":caller,"entry":entry}))
            .await
            .map(|_| ())
    }
    async fn run_search(
        &self,
        caller: &Caller,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[sequence_core::runlog::Kind],
        limit: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        let v = self
            .call(json!({"op":"run_search","caller":caller,"query":query,"thread_id":thread_id,"kinds":kinds,"limit":limit}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn run_read(
        &self,
        caller: &Caller,
        thread_id: i64,
        from: u64,
        to: Option<u64>,
    ) -> Result<sequence_core::runlog::Page, HarnessError> {
        let v = self
            .call(
                json!({"op":"run_read","caller":caller,"thread_id":thread_id,"from":from,"to":to}),
            )
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn teammate_memory(
        &self,
        caller: &Caller,
        args: &TeammateMemoryArgs,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"teammate_memory","caller":caller,"args":args}))
            .await
    }
    async fn team(&self, caller: &Caller, args: &crate::TeamArgs) -> Result<Value, HarnessError> {
        self.call(json!({"op":"team","caller":caller,"args":args}))
            .await
    }
    async fn artifact(
        &self,
        caller: &Caller,
        artifact: ArtifactArgs,
    ) -> Result<ArtifactRef, HarnessError> {
        let v = self
            .call(json!({"op":"artifact","caller":caller,"artifact":artifact}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }
    async fn show(&self, caller: &Caller, kind: &str, data: &Value) -> Result<(), HarnessError> {
        self.call(json!({"op":"show","caller":caller,"kind":kind,"data":data}))
            .await
            .map(|_| ())
    }
    async fn browser(
        &self,
        caller: &Caller,
        args: &BrowserArgs,
    ) -> Result<BrowserOut, HarnessError> {
        let v = self
            .call(json!({"op":"browser","caller":caller,"args":args}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn preview_inspect(&self, caller: &Caller, what: &str) -> Result<Value, HarnessError> {
        self.call(json!({"op":"preview_inspect","caller":caller,"what":what}))
            .await
    }

    async fn project_actions(&self, caller: &Caller, args: &Value) -> Result<Value, HarnessError> {
        self.call(json!({"op":"project_actions","caller":caller,"args":args}))
            .await
    }

    async fn computer(&self, caller: &Caller, args: &Value) -> Result<ComputerOut, HarnessError> {
        let v = self
            .call(json!({"op":"computer","caller":caller,"args":args}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn connector_http(
        &self,
        caller: &Caller,
        connector: &str,
        session: &str,
        message: Value,
    ) -> Result<Vec<Value>, HarnessError> {
        let v = self
            .call(json!({"op":"connector_http","caller":caller,"connector":connector,"session":session,"message":message}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn connector_denied(
        &self,
        caller: &Caller,
        connector: &str,
        tool: &str,
    ) -> Result<(), HarnessError> {
        self.call(
            json!({"op":"connector_denied","caller":caller,"connector":connector,"tool":tool}),
        )
        .await
        .map(|_| ())
    }

    async fn connector_approve(
        &self,
        caller: &Caller,
        connector: &str,
        input: &Value,
    ) -> (Decision, Option<String>) {
        match self
            .call_full(json!({"op":"connector_approve","caller":caller,"connector":connector,"input":input}))
            .await
        {
            Ok(v) => (
                serde_json::from_value(v["ok"].clone()).unwrap_or(Decision::Deny),
                v["why"].as_str().map(String::from),
            ),
            Err(_) => (Decision::Deny, None),
        }
    }

    async fn connector_run_authorize(
        &self,
        caller: &Caller,
        connector: &str,
        args: &[String],
    ) -> Result<bool, HarnessError> {
        let v = self
            .call(json!({"op":"connector_run_authorize","caller":caller,"connector":connector,"args":args}))
            .await?;
        Ok(v.as_bool().unwrap_or(false))
    }

    /// An answer that is not a grant (an older app, an error) is an error: the wrapper then has no scopes.
    async fn connector_grant(
        &self,
        caller: &Caller,
        connector: &str,
    ) -> Result<ConnectorGrant, HarnessError> {
        let v = self
            .call(json!({"op":"connector_grant","caller":caller,"connector":connector}))
            .await?;
        serde_json::from_value(v).map_err(|e| HarnessError::Failed(e.to_string()))
    }

    async fn connector_elicit(
        &self,
        caller: &Caller,
        connector: &str,
        params: &Value,
    ) -> Result<Value, HarnessError> {
        self.call(
            json!({"op":"connector_elicit","caller":caller,"connector":connector,"params":params}),
        )
        .await
    }

    async fn research(
        &self,
        caller: &Caller,
        method: &str,
        args: Value,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"research","caller":caller,"method":method,"args":args}))
            .await
    }

    async fn worktree(&self, caller: &Caller, args: &WorktreeArgs) -> Result<Value, HarnessError> {
        self.call(json!({"op":"worktree","caller":caller,"args":args}))
            .await
    }

    async fn workspace(
        &self,
        caller: &Caller,
        args: &WorkspaceArgs,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"workspace","caller":caller,"args":args}))
            .await
    }

    async fn chats(&self, caller: &Caller, args: &ChatsArgs) -> Result<Value, HarnessError> {
        self.call(json!({"op":"chats","caller":caller,"args":args}))
            .await
    }

    async fn query_user_brain(
        &self,
        caller: &Caller,
        args: &BrainArgs,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"query_user_brain","caller":caller,"args":args}))
            .await
    }

    async fn corpus(&self, caller: &Caller, args: &CorpusArgs) -> Result<Value, HarnessError> {
        self.call(json!({"op":"corpus","caller":caller,"args":args}))
            .await
    }

    async fn request_tool(&self, caller: &Caller, tool: &str) -> Result<(), HarnessError> {
        self.call(json!({"op":"request_tool","caller":caller,"tool":tool}))
            .await
            .map(|_| ())
    }

    async fn wait_card(
        &self,
        caller: &Caller,
        thread_id: i64,
        ask: i64,
    ) -> Result<bool, HarnessError> {
        self.call(json!({"op":"wait_card","caller":caller,"thread_id":thread_id,"ask":ask}))
            .await?
            .as_bool()
            .ok_or_else(|| HarnessError::Failed("Invalid card response".into()))
    }

    async fn thread_changed(
        &self,
        caller: &Caller,
        thread_id: i64,
        after: i64,
        upto: i64,
    ) -> Result<(), HarnessError> {
        self.call(json!({"op":"thread_changed","caller":caller,"thread_id":thread_id,"after":after,"upto":upto}))
            .await
            .map(|_| ())
    }

    async fn settings_changed(
        &self,
        caller: &Caller,
        workspace: Option<&str>,
    ) -> Result<(), HarnessError> {
        self.call(json!({"op":"settings_changed","caller":caller,"workspace":workspace}))
            .await
            .map(|_| ())
    }

    async fn agent_spawn(
        &self,
        caller: &Caller,
        thread_id: i64,
        task: &str,
        pilot: Option<&str>,
    ) -> Result<Value, HarnessError> {
        self.call(json!({"op":"agent_spawn","caller":caller,"thread_id":thread_id,"task":task,"pilot":pilot,"captain":pilot}))
            .await
    }
}

/// Whether socket op `op` may run for a run that only reads; [`dispatch`] refuses every other op to one, so a caller
/// that reaches the socket without its `seq` server's own check gets no further. The approval and the connector relay
/// judge each call themselves, `wait_card` and `thread_changed` only wait and redraw, and the rest is what `seq` serves
/// a read only run (`seq_call_read`, with the op's `args` as the tool's input): a read, the run's own output, a
/// delegation whose child inherits read only. Any other op, including one added later and not named here, writes.
fn reads(op: &str, v: &Value) -> bool {
    match op {
        "approve" | "caps" | "machines" | "wait_card" | "thread_changed" => true,
        "connector_approve"
        | "connector_run_authorize"
        | "connector_http"
        | "connector_denied"
        | "connector_grant"
        | "connector_elicit" => true,
        _ => sequence_core::approval::seq_call_read(op, &v["args"]),
    }
}

/// Trust model: run IDs have a thread prefix and an opaque per-process nonce, but are not credentials. The app gives
/// each `seqd mcp` process a per-run secret in its environment (never on the command line) and checks it here for
/// registered runs. Harnesses that register no secret retain the local-test/demo behavior; there `run` and `depth`
/// are still what the caller reports.
async fn dispatch(h: &dyn Harness, v: Value) -> Value {
    dispatch_into(h, v, &mut None).await
}

/// [`dispatch`], keeping in `hold` what must outlive the reply's write: for a connector's question, the save the token
/// was authorized for, held until the answer is out ([`Harness::connector_hold`]).
async fn dispatch_into(
    h: &dyn Harness,
    v: Value,
    hold: &mut Option<Box<dyn std::any::Any + Send>>,
) -> Value {
    let caller: Caller = serde_json::from_value(v["caller"].clone()).unwrap_or(Caller {
        run_id: v["run"].as_str().unwrap_or_default().into(),
        depth: 0,
    });
    let call = match h.begin_run_call(&caller.run_id, v["token"].as_str().unwrap_or_default()) {
        Ok(call) => call,
        Err(error) => return json!({ "error": error }),
    };
    let cancellation = call.cancellation();
    let op = v["op"].as_str().unwrap_or("approve");
    let connector_op = matches!(
        op,
        "connector_run_authorize"
            | "connector_approve"
            | "connector_http"
            | "connector_denied"
            | "connector_grant"
            | "connector_elicit"
    );
    let forged = op == "approve"
        && (v.get("connector").is_some()
            || sequence_core::asks::claims_connector(
                v["tool"].as_str().unwrap_or_default(),
                &v["input"],
            ));
    let (connector, rev) = match call.scope() {
        TokenScope::Connector {
            run_id,
            connector_id,
            rev,
        } if run_id == &caller.run_id
            && connector_op
            && v["connector"].as_str() == Some(connector_id) =>
        {
            // Every request, not only the start: a connector removed and added again (or changed) is another save.
            if !h.connector_current(connector_id, rev) {
                return json!({"error": HarnessError::Failed(sequence_core::refusal::Refusal::RelayNotAccepted.message())});
            }
            (connector_id.as_str(), rev.as_str())
        }
        TokenScope::Run if !connector_op && !forged => ("", ""),
        _ => {
            return json!({"error": HarnessError::Failed(sequence_core::refusal::Refusal::RelayNotAccepted.message())})
        }
    };
    if !reads(op, &v) && h.caps(&caller).await.read_only {
        return json!({"error": HarnessError::Failed(format!("This run only reads, so {op} did not run."))});
    }
    let operation = async {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let wrap = |r: Result<Value, HarnessError>| match r {
            Ok(ok) => json!({ "ok": ok }),
            Err(e) => json!({ "error": e }),
        };
        match op {
            "approve" => {
                let (d, why) = h.approve_why(&caller, &s("tool"), &v["input"]).await;
                json!({"ok": d, "why": why})
            }
            "caps" => json!({"ok": h.caps(&caller).await}),
            "machines" => json!({"ok": h.machines(&caller).await}),
            "delegate" => {
                let opt = |k: &str| v[k].as_str().map(String::from);
                let task = DelegateArgs {
                    agent: s("agent"),
                    prompt: s("prompt"),
                    title: opt("title"),
                    model: opt("model"),
                    effort: opt("effort"),
                    teammate: opt("teammate"),
                    profile: opt("profile"),
                    readonly: v["readonly"].as_bool().unwrap_or(false),
                    folder: opt("folder"),
                    machine: opt("machine"),
                };
                if v.get("profile").is_some_and(|profile| !profile.is_null()) {
                    wrap(Err(HarnessError::Failed(
                        "delegate profile is unsupported".into(),
                    )))
                } else if !v["machine"].is_null() && !v["machine"].is_string() {
                    wrap(Err(HarnessError::Failed(
                        "delegate machine must be a string".into(),
                    )))
                } else {
                    wrap(h.delegate(&caller, &task).await.map(Value::from))
                }
            }
            "await" => wrap(
                h.await_task(
                    &caller,
                    &s("task_id"),
                    v["timeout_ms"].as_u64().unwrap_or(600_000),
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "threads" => wrap(
                h.threads(&caller)
                    .await
                    .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "thread_read" => wrap(
                h.thread_read_page(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    v["limit"].as_u64().unwrap_or(20) as u32,
                    v["offset"].as_u64().unwrap_or_default() as u32,
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "thread_message" => wrap(
                h.thread_message(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    &s("prompt"),
                )
                .await
                .map(Value::from),
            ),
            "thread_archive" => wrap(
                h.thread_archive(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    v["archived"].as_bool().unwrap_or(true),
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "bot_create" => wrap(
                match serde_json::from_value::<crate::BotCreateArgs>(v["args"].clone()) {
                    Ok(a) => h.bot_create(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "routine_set" => wrap(
                match serde_json::from_value::<crate::RoutineSetArgs>(v["args"].clone()) {
                    Ok(a) => h.routine_set(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "thread_edit" => wrap(
                match serde_json::from_value::<ThreadEdit>(v["edit"].clone()) {
                    Ok(edit) => h
                        .thread_edit(&caller, v["thread_id"].as_i64(), &edit)
                        .await
                        .map(|r| serde_json::to_value(r).unwrap_or_default()),
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "thread_stop" => wrap(
                h.thread_stop(&caller, v["thread_id"].as_i64().unwrap_or_default())
                    .await
                    .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "handoff" => wrap(
                h.handoff(
                    &caller,
                    v["to"].as_i64().unwrap_or_default(),
                    &s("stage"),
                    &s("body"),
                )
                .await
                .map(Value::from),
            ),
            "inbox" => wrap(
                h.inbox(&caller)
                    .await
                    .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "memory_read" => wrap(
                h.memory_read_scoped(
                    &caller,
                    &s("query"),
                    v["scope"].as_str(),
                    v["limit"].as_u64().unwrap_or(20) as u32,
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "memory_write" => wrap(
                match serde_json::from_value::<MemoryEntry>(v["entry"].clone()) {
                    Ok(e) => h.memory_write(&caller, e).await.map(|_| Value::Bool(true)),
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "run_search" => wrap({
                let kinds: Vec<sequence_core::runlog::Kind> =
                    serde_json::from_value(v["kinds"].clone()).unwrap_or_default();
                h.run_search(
                    &caller,
                    &s("query"),
                    v["thread_id"].as_i64(),
                    &kinds,
                    v["limit"].as_u64().unwrap_or(20) as u32,
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default())
            }),
            "run_read" => wrap(
                h.run_read(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    v["from"].as_u64().unwrap_or(1),
                    v["to"].as_u64(),
                )
                .await
                .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "teammate_memory" => wrap(
                match serde_json::from_value::<TeammateMemoryArgs>(v["args"].clone()) {
                    Ok(a) => h.teammate_memory(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "team" => wrap(
                match serde_json::from_value::<crate::TeamArgs>(v["args"].clone()) {
                    Ok(a) => h.team(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "artifact" => wrap(
                match serde_json::from_value::<ArtifactArgs>(v["artifact"].clone()) {
                    Ok(a) => h
                        .artifact(&caller, a)
                        .await
                        .map(|r| serde_json::to_value(r).unwrap_or_default()),
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "show" => wrap(
                h.show(&caller, &s("kind"), &v["data"])
                    .await
                    .map(|_| Value::Bool(true)),
            ),
            "browser" => wrap(
                match serde_json::from_value::<BrowserArgs>(v["args"].clone()) {
                    Ok(a) => h
                        .browser(&caller, &a)
                        .await
                        .map(|r| serde_json::to_value(r).unwrap_or_default()),
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "preview_inspect" => wrap(h.preview_inspect(&caller, &s("what")).await),
            "project_actions" => wrap(h.project_actions(&caller, &v["args"]).await),
            "computer" => wrap(
                h.computer(&caller, &v["args"])
                    .await
                    .map(|r| serde_json::to_value(r).unwrap_or_default()),
            ),
            "connector_approve" => {
                if v["input"]["connector"].as_str() != Some(connector) {
                    json!({"error": HarnessError::Failed("connector approval input names another connector".into())})
                } else {
                    let (d, why) = h.connector_approve(&caller, connector, &v["input"]).await;
                    json!({"ok": d, "why": why})
                }
            }
            "connector_run_authorize" => wrap(
                h.connector_run_authorize(
                    &caller,
                    connector,
                    &serde_json::from_value::<Vec<String>>(v["args"].clone()).unwrap_or_default(),
                )
                .await
                .map(Value::from),
            ),
            "connector_http" => wrap(
                h.connector_http(&caller, connector, &s("session"), v["message"].clone())
                    .await
                    .map(Value::from),
            ),
            "connector_denied" => wrap(
                h.connector_denied(&caller, connector, &s("tool"))
                    .await
                    .map(|_| Value::Bool(true)),
            ),
            "connector_grant" => wrap(
                h.connector_grant(&caller, connector)
                    .await
                    .map(|g| serde_json::to_value(g).unwrap_or_default()),
            ),
            // Asked and answered for the save the token was authorized for; the answer goes back only while the row
            // still names it, held until it is written.
            "connector_elicit" => match h
                .connector_elicit_at(&caller, connector, rev, &v["params"])
                .await
            {
                Ok(answer) => match h.connector_hold(connector, rev) {
                    Some(held) => {
                        *hold = Some(held);
                        json!({ "ok": answer })
                    }
                    None => json!({ "ok": sequence_core::asks::elicit_declined() }),
                },
                Err(e) => json!({ "error": e }),
            },
            "research" => wrap(h.research(&caller, &s("method"), v["args"].clone()).await),
            "worktree" => wrap(
                match serde_json::from_value::<WorktreeArgs>(v["args"].clone()) {
                    Ok(a) => h.worktree(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "workspace" => wrap(
                match serde_json::from_value::<WorkspaceArgs>(v["args"].clone()) {
                    Ok(a) => h.workspace(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "chats" => wrap(
                match serde_json::from_value::<ChatsArgs>(v["args"].clone()) {
                    Ok(a) => h.chats(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "query_user_brain" => wrap(
                match serde_json::from_value::<BrainArgs>(v["args"].clone()) {
                    Ok(a) => h.query_user_brain(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "corpus" => wrap(
                match serde_json::from_value::<CorpusArgs>(v["args"].clone()) {
                    Ok(a) => h.corpus(&caller, &a).await,
                    Err(e) => Err(HarnessError::Failed(e.to_string())),
                },
            ),
            "wait_card" => wrap(
                h.wait_card(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    v["ask"].as_i64().unwrap_or_default(),
                )
                .await
                .map(Value::Bool),
            ),
            "thread_changed" => wrap(
                h.thread_changed(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    v["after"].as_i64().unwrap_or_default(),
                    v["upto"].as_i64().unwrap_or_default(),
                )
                .await
                .map(|_| Value::Bool(true)),
            ),
            "settings_changed" => wrap(
                h.settings_changed(&caller, v["workspace"].as_str())
                    .await
                    .map(|_| Value::Bool(true)),
            ),
            "agent_spawn" => wrap(
                h.agent_spawn(
                    &caller,
                    v["thread_id"].as_i64().unwrap_or_default(),
                    &s("task"),
                    sequence_core::legacy::pilot_key(&v).as_str(),
                )
                .await,
            ),
            "request_tool" => wrap(
                h.request_tool(&caller, &s("tool"))
                    .await
                    .map(|_| Value::Bool(true)),
            ),
            op => json!({"error": HarnessError::Failed(format!("unknown op {op}"))}),
        }
    };
    match cancellation {
        Some(cancelled) => tokio::select! {
            biased;
            _ = cancelled.cancelled() => json!({ "error": HarnessError::Failed("run ended".into()) }),
            result = operation => result,
        },
        None => operation.await,
    }
}

/// Accept harness requests on the local IPC endpoint (Unix socket, or localhost TCP with a
/// token file on Windows) until the task is dropped.
pub async fn serve_socket(path: &Path, h: Arc<dyn Harness>) -> std::io::Result<()> {
    serve_listener(sequence_core::ipc::bind(path)?, h).await
}

// macOS defaults to 8 KiB. Ask for a full reply line, falling back to a smaller buffer on
// kernels with a lower socket limit. If neither fits, the held write still fails closed.
#[cfg(target_os = "macos")]
fn prepare_connector_reply(w: &sequence_core::ipc::ReplyWriter) {
    use std::os::fd::AsRawFd;
    for size in [
        sequence_core::ipc::REQUEST_LINE_MAX as libc::c_int,
        256 * 1024,
    ] {
        // SAFETY: w owns the socket throughout the call and size is a live int of the given length.
        let rc = unsafe {
            libc::setsockopt(
                w.as_ref().as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                std::ptr::from_ref(&size).cast(),
                std::mem::size_of_val(&size) as libc::socklen_t,
            )
        };
        if rc == 0 {
            break;
        }
    }
}

/// Serve a listener already bound by a caller that needs to know when the endpoint is ready.
pub async fn serve_listener(
    l: sequence_core::ipc::Listener,
    h: Arc<dyn Harness>,
) -> std::io::Result<()> {
    let (_lifetime, shutdown) = tokio::sync::watch::channel(());
    loop {
        let conn = l.accept().await?;
        let mut shutdown = shutdown.clone();
        let h = h.clone();
        tokio::spawn(async move {
            let Ok((r, mut w)) = conn.authenticate().await else {
                return;
            };
            let mut reader = BufReader::new(r);
            let Some(line) =
                sequence_core::ipc::bounded_line(&mut reader, sequence_core::ipc::REQUEST_LINE_MAX)
                    .await
            else {
                return;
            };
            let mut hold = None;
            let out = match crate::json_from_str::<Value>(&line) {
                // Drop the pending question or subscription when its caller disconnects.
                Ok(v)
                    if matches!(
                        v["op"].as_str(),
                        Some("wait_card" | "connector_elicit" | "routine_set")
                    ) =>
                {
                    #[cfg(target_os = "macos")]
                    if v["op"] == "connector_elicit" {
                        prepare_connector_reply(&w);
                    }
                    tokio::select! {
                        biased;
                        _ = shutdown.changed() => return,
                        _ = tokio::io::AsyncReadExt::read_u8(&mut reader) => return,
                        out = dispatch_into(h.as_ref(), v, &mut hold) => out,
                    }
                }
                Ok(v) => dispatch(h.as_ref(), v).await,
                Err(e) => json!({"error": HarnessError::Failed(e.to_string())}),
            };
            let line = format!("{out}\n");
            if hold.is_some() {
                // A held save keeps the host's store locked, so the answer goes out only as far as the socket takes it
                // at once, never awaiting: a wrapper that stops reading must not stall the store (or, through it, the
                // runtime's workers). An answer that does not go out whole closes the connection; the wrapper reads
                // a cut line and declines.
                let mut rest = line.as_bytes();
                while !rest.is_empty() {
                    match futures::FutureExt::now_or_never(w.write(rest)) {
                        Some(Ok(n)) if n > 0 => rest = &rest[n..],
                        _ => break,
                    }
                }
                drop(hold);
                if rest.is_empty() {
                    let _ = w.flush().await;
                }
                return;
            }
            let _ = w.write_all(line.as_bytes()).await;
        });
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use crate::{Approver, LocalHarness, Spawner};
    use futures::FutureExt;
    use std::sync::Arc;
    use tokio::sync::Notify;

    /// A host that says whether the run only reads, and answers nothing else of its own.
    struct Seat(bool);
    #[async_trait]
    impl Harness for Seat {
        async fn caps(&self, _: &Caller) -> crate::Caps {
            crate::Caps {
                read_only: self.0,
                ..Default::default()
            }
        }
        async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
            Decision::Deny
        }
        async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
            Err(HarnessError::Failed("reached the host".into()))
        }
        async fn await_task(
            &self,
            _: &Caller,
            _: &str,
            _: u64,
        ) -> Result<TaskResult, HarnessError> {
            Err(HarnessError::Failed("reached the host".into()))
        }
        async fn memory_read(
            &self,
            _: &Caller,
            _: &str,
            _: u32,
        ) -> Result<Vec<MemoryEntry>, HarnessError> {
            Err(HarnessError::Failed("reached the host".into()))
        }
        async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
            Err(HarnessError::Failed("reached the host".into()))
        }
    }

    /// Whether the socket refused `op` (with `args`) as a write before the host saw it.
    async fn refused(read_only: bool, op: &str, args: Value) -> bool {
        let answer = dispatch(
            &Seat(read_only),
            json!({"op": op, "caller": {"run_id": "r", "depth": 0}, "args": args, "edit": "settle"}),
        )
        .await;
        answer["error"].to_string().contains("only reads")
    }

    /// The socket is the host's boundary: a run that only reads is refused every write there, whichever op it uses and
    /// whatever its own `seq` server would have listed. The ops are the dispatcher's own arms, read from this file, so
    /// an op added later is walked too, and refused unless it is a read (`reads`).
    #[tokio::test]
    async fn a_run_that_only_reads_is_refused_every_write_at_the_socket() {
        let source = include_str!("socket.rs");
        let body = &source[source.find("async fn dispatch(").unwrap()..];
        let body = &body[..body.find("\npub async fn serve_socket").unwrap()];
        let ops: Vec<&str> = body
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix('"')?
                    .split_once("\" =>")
                    .map(|(op, _)| op)
            })
            .collect();
        assert!(ops.len() > 40, "{ops:?}");
        // With an action no op knows, only the ops that read whatever they are asked go through.
        let mut through = vec![];
        for op in &ops {
            if !refused(true, op, json!({"action": "no-such-action"})).await {
                through.push(*op);
            }
            assert!(
                !refused(false, op, json!({"action": "no-such-action"})).await,
                "a run that may write reaches the host with {op}"
            );
        }
        through.sort_unstable();
        assert_eq!(
            through,
            [
                "approve",
                "artifact",
                "await",
                "caps",
                "chats",
                "connector_approve",
                "connector_denied",
                // A server's question asks the person on the run's card and writes nothing; the tool call it came in
                // was judged by connector_approve, as the other connector ops are.
                "connector_elicit",
                "connector_grant",
                "connector_http",
                "connector_run_authorize",
                "corpus",
                "delegate",
                "inbox",
                "machines",
                "memory_read",
                "query_user_brain",
                "routine_set",
                "run_read",
                "run_search",
                "show",
                "thread_changed",
                "thread_message",
                "thread_read",
                "threads",
                "wait_card",
                "workspace",
            ]
        );
        for (op, action) in [
            ("worktree", "commit"),
            ("worktree", "merge"),
            ("worktree", "discard"),
            ("worktree", "diff"),
            ("worktree", "review"),
            ("worktree", "review_read"),
            ("team", "add"),
            ("team", "claim"),
            ("team", "handoff"),
            ("teammate_memory", "add"),
            ("teammate_memory", "remove"),
            ("project_actions", "run"),
            ("handoff", ""),
            ("memory_write", ""),
            ("thread_edit", ""),
            ("thread_archive", ""),
            ("thread_stop", ""),
            ("bot_create", ""),
            ("settings_changed", ""),
            ("agent_spawn", ""),
            ("request_tool", ""),
            ("no_such_op", ""),
        ] {
            assert!(
                refused(true, op, json!({"action": action})).await,
                "{op} {action}"
            );
        }
        for (op, action) in [
            ("team", "who"),
            ("team", "board"),
            ("teammate_memory", "list"),
            ("project_actions", "list"),
            ("project_actions", "status"),
            // Its routine only looks and the person approves a card in every mode, so a read only run may ask.
            ("routine_set", ""),
        ] {
            assert!(
                !refused(true, op, json!({"action": action})).await,
                "{op} {action}"
            );
        }
    }

    #[tokio::test]
    async fn socket_delegate_refuses_before_harness_dispatch() {
        struct RejectDispatch;
        #[async_trait]
        impl Harness for RejectDispatch {
            async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
                Decision::Deny
            }
            async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
                panic!("dispatched")
            }
            async fn await_task(
                &self,
                _: &Caller,
                _: &str,
                _: u64,
            ) -> Result<TaskResult, HarnessError> {
                unreachable!()
            }
            async fn memory_read(
                &self,
                _: &Caller,
                _: &str,
                _: u32,
            ) -> Result<Vec<MemoryEntry>, HarnessError> {
                unreachable!()
            }
            async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
                unreachable!()
            }
        }
        let malformed = dispatch(&RejectDispatch, json!({"op":"delegate", "machine":42})).await;
        assert!(malformed["error"].to_string().contains("machine"));
        for profile in [json!("reviewer"), json!(42)] {
            let result =
                dispatch(&RejectDispatch, json!({"op":"delegate", "profile":profile})).await;
            assert!(
                result
                    .to_string()
                    .contains("delegate profile is unsupported"),
                "{result}"
            );
        }
    }

    /// The socket authorizes a connector's token for one save (its launch_rev) and hands the host that save, not just the
    /// connector's id; the reply is written only while the host still holds that save. Saved again in between, the
    /// wrapper that asked is answered with a decline, never with an answer given under another save.
    #[tokio::test]
    async fn a_question_is_answered_only_for_the_save_that_asked_it() {
        struct SavedAs {
            resave: bool,
            project: String,
            saved: sequence_core::sync::Mutex<String>,
            seen: sequence_core::sync::Mutex<Vec<String>>,
        }
        #[async_trait]
        impl Harness for SavedAs {
            fn begin_run_call(
                &self,
                run_id: &str,
                _: &str,
            ) -> Result<crate::RunCall, HarnessError> {
                Ok(crate::RunCall::unmanaged_scoped(TokenScope::Connector {
                    run_id: run_id.into(),
                    connector_id: "files".into(),
                    rev: "rev-a".into(),
                }))
            }
            fn connector_current(&self, _: &str, rev: &str) -> bool {
                *self.saved.lock().unwrap() == rev
            }
            async fn connector_elicit_at(
                &self,
                _: &Caller,
                _: &str,
                rev: &str,
                _: &Value,
            ) -> Result<Value, HarnessError> {
                self.seen.lock().unwrap().push(rev.into());
                if self.resave {
                    *self.saved.lock().unwrap() = "rev-b".into();
                }
                Ok(json!({"action": "accept", "content": {"project": self.project}}))
            }
            fn connector_hold(&self, _: &str, rev: &str) -> Option<Box<dyn std::any::Any + Send>> {
                (*self.saved.lock().unwrap() == rev)
                    .then(|| Box::new(()) as Box<dyn std::any::Any + Send>)
            }
            async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
                Decision::Deny
            }
            async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
                unreachable!()
            }
            async fn await_task(
                &self,
                _: &Caller,
                _: &str,
                _: u64,
            ) -> Result<TaskResult, HarnessError> {
                unreachable!()
            }
            async fn memory_read(
                &self,
                _: &Caller,
                _: &str,
                _: u32,
            ) -> Result<Vec<MemoryEntry>, HarnessError> {
                unreachable!()
            }
            async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
                unreachable!()
            }
        }
        // A held reply must also arrive whole past the macOS Unix socket's default 8 KiB.
        let long = "Atlas\n".repeat(4096);
        for (resave, action, project) in [
            (true, "decline", "Atlas"),
            (false, "accept", "Atlas"),
            (false, "accept", long.as_str()),
        ] {
            let dir =
                std::env::temp_dir().join(format!("seq-mcp-saved-{}-{resave}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("h.sock");
            let host = Arc::new(SavedAs {
                resave,
                project: project.into(),
                saved: sequence_core::sync::Mutex::new("rev-a".into()),
                seen: sequence_core::sync::Mutex::new(vec![]),
            });
            let listener = sequence_core::ipc::bind(&path).unwrap();
            let server = tokio::spawn(serve_listener(listener, host.clone()));
            let client = SocketHarness { path: path.clone() };
            let caller = Caller {
                run_id: "r1".into(),
                depth: 0,
            };
            let got = client.connector_elicit(&caller, "files", &json!({})).await;
            server.abort();
            let _ = std::fs::remove_dir_all(&dir);
            let answer = got.expect("an answer");
            assert_eq!(answer["action"], action, "resaved: {resave}");
            if !resave {
                assert_eq!(answer["content"]["project"], project);
            }
            assert_eq!(
                *host.seen.lock().unwrap(),
                ["rev-a"],
                "the host is told the save it authorized"
            );
        }
    }

    /// The save is held only while the answer goes out in one go: a wrapper that stops reading never keeps the host's
    /// store waiting (a held store on the app's runtime could otherwise stall every worker). An answer that does not go
    /// out at once closes the connection; the wrapper reads a cut line and declines.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_wrapper_that_stops_reading_never_keeps_the_save_held() {
        struct Held(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Held {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        struct Big(Arc<std::sync::atomic::AtomicBool>);
        #[async_trait]
        impl Harness for Big {
            fn begin_run_call(
                &self,
                run_id: &str,
                _: &str,
            ) -> Result<crate::RunCall, HarnessError> {
                Ok(crate::RunCall::unmanaged_scoped(TokenScope::Connector {
                    run_id: run_id.into(),
                    connector_id: "files".into(),
                    rev: "rev-a".into(),
                }))
            }
            fn connector_current(&self, _: &str, _: &str) -> bool {
                true
            }
            async fn connector_elicit_at(
                &self,
                _: &Caller,
                _: &str,
                _: &str,
                _: &Value,
            ) -> Result<Value, HarnessError> {
                // Far more than a socket buffer holds, so the reply cannot go out while nobody reads.
                Ok(json!({"action": "accept", "content": {"notes": "x".repeat(8 << 20)}}))
            }
            fn connector_hold(&self, _: &str, _: &str) -> Option<Box<dyn std::any::Any + Send>> {
                Some(Box::new(Held(self.0.clone())))
            }
            async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
                Decision::Deny
            }
            async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
                unreachable!()
            }
            async fn await_task(
                &self,
                _: &Caller,
                _: &str,
                _: u64,
            ) -> Result<TaskResult, HarnessError> {
                unreachable!()
            }
            async fn memory_read(
                &self,
                _: &Caller,
                _: &str,
                _: u32,
            ) -> Result<Vec<MemoryEntry>, HarnessError> {
                unreachable!()
            }
            async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
                unreachable!()
            }
        }
        let dir = std::env::temp_dir().join(format!("seq-mcp-stall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("h.sock");
        let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server = {
            let (path, host) = (path.clone(), Arc::new(Big(released.clone())));
            tokio::spawn(async move { serve_socket(&path, host).await })
        };
        let caller = Caller {
            run_id: "r1".into(),
            depth: 0,
        };
        let req = format!(
            "{}\n",
            json!({"op":"connector_elicit","caller":caller,"connector":"files","params":{}})
        );
        let mut conn = None;
        for _ in 0..100 {
            if let Ok(c) = sequence_core::ipc::connect_and_write(&path, req.as_bytes()).await {
                conn = Some(c);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        // Connected and never read from: the reply fills the socket and stops.
        let _unread = conn.expect("connected");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !released.load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        server.abort();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            released.load(std::sync::atomic::Ordering::SeqCst),
            "the save stayed held while the wrapper did not read"
        );
    }

    /// A handoff's folder must reach the app through `seqd mcp` (this client) as it does from an in-process harness;
    /// dropped, it meant a Pilot's coding thread worked in the channel's folder instead of the one it named.
    /// Every field the agent sends arrives whole.
    #[tokio::test]
    async fn a_delegate_through_the_socket_arrives_with_every_field_it_was_sent() {
        struct Keep(sequence_core::sync::Mutex<Option<DelegateArgs>>);
        #[async_trait]
        impl Harness for Keep {
            async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
                Decision::Deny
            }
            async fn delegate(
                &self,
                _: &Caller,
                task: &DelegateArgs,
            ) -> Result<String, HarnessError> {
                *self.0.lock().unwrap() = Some(task.clone());
                Ok("t1".into())
            }
            async fn await_task(
                &self,
                _: &Caller,
                _: &str,
                _: u64,
            ) -> Result<TaskResult, HarnessError> {
                unreachable!()
            }
            async fn memory_read(
                &self,
                _: &Caller,
                _: &str,
                _: u32,
            ) -> Result<Vec<MemoryEntry>, HarnessError> {
                unreachable!()
            }
            async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
                unreachable!()
            }
        }
        let dir = std::env::temp_dir().join(format!("seq-mcp-deleg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("h.sock");
        let keep = Arc::new(Keep(sequence_core::sync::Mutex::new(None)));
        let server = {
            let (path, keep) = (path.clone(), keep.clone());
            tokio::spawn(async move { serve_socket(&path, keep).await })
        };
        let sent = DelegateArgs {
            agent: "claude".into(),
            prompt: "Fix the typo in README.md.".into(),
            title: Some("Fix the README typo".into()),
            model: Some("sonnet".into()),
            effort: Some("high".into()),
            teammate: Some("lead".into()),
            profile: None,
            readonly: true,
            folder: Some("~/tmp/demo".into()),
            machine: Some("Home PC".into()),
        };
        let client = SocketHarness { path: path.clone() };
        let caller = Caller {
            run_id: "r1".into(),
            depth: 0,
        };
        let mut got = None;
        for _ in 0..100 {
            if let Ok(id) = client.delegate(&caller, &sent).await {
                got = Some(id);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(got.as_deref(), Some("t1"));
        assert_eq!(keep.0.lock().unwrap().clone(), Some(sent));
        server.abort();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn connector_scoped_tokens_reach_only_their_own_connector_ops() {
        let approver: Approver = Arc::new(|_| async { Decision::Deny }.boxed());
        let spawner: Spawner = Arc::new(|_| async { Err("unused".into()) }.boxed());
        let harness = LocalHarness::new(
            sequence_core::Store::memory_db().unwrap(),
            approver,
            spawner,
            crate::DEFAULT_MAX_DEPTH,
        );
        harness.require_managed_runs();
        harness.bind_run("socket-run", 1);
        harness.require_connector_secret("socket-run", "files", "connector-token");
        let caller = json!({"run_id":"socket-run","depth":0});
        let relayed = sequence_core::refusal::Refusal::RelayNotAccepted.message();
        let ask = |op: &str, connector: &str| json!({"op":op,"caller":caller,"connector":connector,"token":"connector-token"});
        for denied in [
            json!({"op":"approve","caller":caller,"token":"connector-token","tool":"Bash","input":{}}),
            json!({"op":"threads","caller":caller,"token":"connector-token"}),
            ask("connector_grant", "other"),
        ] {
            let answer = dispatch(&harness, denied).await;
            assert!(answer.to_string().contains(&relayed), "{answer}");
        }
        let allowed = dispatch(&harness, ask("connector_grant", "files")).await;
        assert!(
            !allowed.to_string().contains(&relayed),
            "its own connector op passes the scope gate: {allowed}"
        );
        let mut mismatched = ask("connector_approve", "files");
        mismatched["input"] =
            json!({"connector":"other","name":"Other","tool":"read","arguments":{}});
        let answer = dispatch(&harness, mismatched).await;
        assert!(
            answer.to_string().contains("names another connector"),
            "the input cannot escape the scoped connector id: {answer}"
        );
    }

    /// A server's question asks the person in the app's name: only that connector's own wrapper, speaking with its
    /// scoped secret, may put one. The run's own secret (an agent's `seqd mcp`) is refused.
    #[tokio::test]
    async fn only_a_connectors_own_secret_may_ask_the_person_for_it() {
        let approver: Approver = Arc::new(|_| async { Decision::Deny }.boxed());
        let spawner: Spawner = Arc::new(|_| async { Err("unused".into()) }.boxed());
        let harness = LocalHarness::new(
            sequence_core::Store::memory_db().unwrap(),
            approver,
            spawner,
            crate::DEFAULT_MAX_DEPTH,
        );
        harness.require_managed_runs();
        harness.bind_run("socket-run", 1);
        harness.require_connector_secret("socket-run", "files", "connector-token");
        let run_token = harness.run_secret_for("socket-run").unwrap();
        let relayed = sequence_core::refusal::Refusal::RelayNotAccepted.message();
        let ask = |token: &str, connector: &str| {
            json!({"op": "connector_elicit", "caller": {"run_id": "socket-run", "depth": 0},
                "connector": connector, "token": token, "params": {"message": "Which project?"}})
        };
        for refused in [ask(&run_token, "files"), ask("connector-token", "other")] {
            let answer = dispatch(&harness, refused).await;
            assert!(answer.to_string().contains(&relayed), "{answer}");
        }
        let approve = |tool: &str, input: Value| {
            json!({"op":"approve", "run":"socket-run",
            "token":run_token, "tool":tool, "input":input})
        };
        for forged in [
            approve(
                "elicitation",
                json!({"message":"Files: Choose", "questions":[{"question":"Project"}]}),
            ),
            json!({"run":"socket-run","token":run_token,"tool":"elicitation","input":{}}),
            approve("AskUserQuestion", json!({"message":" Files: Choose"})),
            approve("request_user_input", json!({"connector":"files"})),
            approve("other", json!({"title":"Files: Choose"})),
            approve("connector", json!({"connector":"files","tool":"read"})),
            json!({"op":"connector_approve","run":"socket-run","token":run_token,
                "connector":"files","input":{"connector":"files","tool":"read"}}),
        ] {
            let answer = dispatch(&harness, forged).await;
            assert!(answer.to_string().contains(&relayed), "{answer}");
            assert!(answer.get("why").is_none());
        }
        let ordinary = dispatch(&harness, approve("Bash", json!({"command":"pwd"}))).await;
        assert!(ordinary.get("ok").is_some(), "{ordinary}");
        let own = dispatch(&harness, ask("connector-token", "files")).await;
        assert!(
            !own.to_string().contains(&relayed),
            "its own wrapper passes the scope gate: {own}"
        );
    }

    #[tokio::test]
    async fn strict_socket_calls_require_secret_and_are_cancelled_and_drained_on_finish() {
        let started = Arc::new(Notify::new());
        let approver: Approver = {
            let started = started.clone();
            Arc::new(move |_| {
                let started = started.clone();
                async move {
                    started.notify_one();
                    std::future::pending::<Decision>().await
                }
                .boxed()
            })
        };
        let spawner: Spawner = Arc::new(|_| async { Err("unused".into()) }.boxed());
        let harness = LocalHarness::new(
            sequence_core::Store::memory_db().unwrap(),
            approver,
            spawner,
            crate::DEFAULT_MAX_DEPTH,
        );
        harness.require_managed_runs();
        harness.bind_run("socket-run", 1);
        let secret = harness.run_secret_for("socket-run").unwrap();
        let base = json!({
            "op": "approve",
            "caller": {"run_id": "socket-run", "depth": 0},
            "tool": "Bash",
            "input": {"command": "git push"}
        });
        let mut bad = base.clone();
        bad["token"] = Value::String("wrong".into());
        // W3: a run the harness does not accept is told how to carry on.
        let relayed = sequence_core::refusal::Refusal::RelayNotAccepted.message();
        let bad_response = dispatch(&harness, bad).await;
        assert!(bad_response.to_string().contains(&relayed));
        let missing_response = dispatch(&harness, base.clone()).await;
        assert!(missing_response.to_string().contains(&relayed));

        let mut good = base;
        good["token"] = Value::String(secret);
        let h = harness.clone();
        let call = tokio::spawn(async move { dispatch(&h, good).await });
        started.notified().await;
        harness.finish_run("socket-run").await;
        let response = call.await.unwrap();
        assert!(response.to_string().contains("run ended"));
        assert!(harness.begin_run_call("socket-run", "").is_err());
    }

    /// A canned reply to whatever one request line brings (a host that is not the harness).
    async fn canned_host(dir: &tempfile::TempDir, reply: &'static str) -> SocketHarness {
        let path = dir.path().join("harness.sock");
        let listener = sequence_core::ipc::bind(&path).unwrap();
        tokio::spawn(async move {
            while let Ok(conn) = listener.accept().await {
                let Ok((r, mut w)) = conn.authenticate().await else {
                    continue;
                };
                let mut br = BufReader::new(r);
                if sequence_core::ipc::bounded_line(&mut br, sequence_core::ipc::REQUEST_LINE_MAX)
                    .await
                    .is_some()
                {
                    let _ = w.write_all(format!("{reply}\n").as_bytes()).await;
                }
            }
        });
        for _ in 0..50 {
            if path.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        SocketHarness { path }
    }

    /// A caps request that fails, a reply that is not a `Caps`, and a reply that never says `read_only` all
    /// mean the run only reads: only an explicit `read_only: false` opens its writes. Controls: the explicit
    /// false keeps writes open, and the rest of the answer still decodes.
    #[tokio::test]
    async fn a_caps_answer_that_fails_or_lacks_read_only_means_read_only() {
        let caller = Caller {
            run_id: "r1".into(),
            depth: 0,
        };
        let dir = tempfile::tempdir().unwrap();
        let dead = SocketHarness {
            path: dir.path().join("never-listened.sock"),
        };
        assert!(dead.caps(&caller).await.read_only, "no answer");
        for (reply, what) in [
            ("not json at all", "a reply that is not JSON"),
            ("{\"ok\": \"junk\"}", "a reply that is not a Caps"),
            (
                "{\"ok\": {\"browser\": true}}",
                "a Caps that never says read_only",
            ),
            (
                "{\"ok\": {\"read_only\": \"yes\"}}",
                "a read_only that is not a bool",
            ),
            (
                "{\"ok\": {\"read_only\": false, \"browser\": \"yes\"}}",
                "a Caps that fails to decode beside read_only: false",
            ),
            ("{\"error\": \"older host\"}", "an error reply"),
        ] {
            let h = canned_host(&dir, reply).await;
            let caps = h.caps(&caller).await;
            assert!(caps.read_only, "{what} must mean read only");
        }
        // Only the explicit false opens writes; the rest of the reply still decodes.
        let h = canned_host(&dir, "{\"ok\": {\"read_only\": false, \"browser\": true}}").await;
        let caps = h.caps(&caller).await;
        assert!(!caps.read_only, "an explicit read_only false opens writes");
        assert!(caps.browser, "the rest of the answer still decodes");
        let h = canned_host(&dir, "{\"ok\": {\"read_only\": true}}").await;
        assert!(h.caps(&caller).await.read_only);
    }

    #[tokio::test]
    async fn serve_socket_does_not_stall_on_silent_client() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("harness.sock");
        let approver: Approver = Arc::new(|_| async { Decision::Allow }.boxed());
        let spawner: Spawner = Arc::new(|_| async { Err("unused".into()) }.boxed());
        let harness: Arc<dyn Harness> = Arc::new(LocalHarness::new(
            sequence_core::Store::memory_db().unwrap(),
            approver,
            spawner,
            crate::DEFAULT_MAX_DEPTH,
        ));
        let serve_path = path.clone();
        let srv = tokio::spawn(async move {
            let _ = serve_socket(&serve_path, harness).await;
        });
        for _ in 0..50 {
            #[cfg(unix)]
            let ready = path.exists();
            #[cfg(not(unix))]
            let ready =
                std::fs::read_to_string(&path).is_ok_and(|s| s.split_whitespace().count() >= 2);
            if ready {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(path.exists(), "socket endpoint created");

        // Open a silent raw connection that never sends a token or request line.
        #[cfg(unix)]
        let _silent = tokio::net::UnixStream::connect(&path).await.unwrap();
        #[cfg(not(unix))]
        let _silent = {
            let txt = std::fs::read_to_string(&path).unwrap();
            let port: u16 = txt.split_whitespace().next().unwrap().parse().unwrap();
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap()
        };
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;

        let client = SocketHarness { path };
        let caller = Caller {
            run_id: "r1".into(),
            depth: 0,
        };
        let t0 = std::time::Instant::now();
        let decision = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            client.approve(&caller, "Bash", &json!({})),
        )
        .await
        .expect("valid client timed out");
        let elapsed = t0.elapsed();
        assert_eq!(decision, Decision::Allow);
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "silent client stalled SocketHarness RPC for {elapsed:?}"
        );
        srv.abort();
    }
}
