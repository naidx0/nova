//! The tools and connectors a run gets: switches, connector launches and their secrets.
use super::*;

impl Live {
    /// The `await` channel of a side thread's turn, with who runs it (agent and model label) filled in.
    /// This run's socket secret: made from the OS random source the first time it is asked for, then the same.
    pub(super) fn secret_for(&self, run_id: &str) -> String {
        self.secrets
            .guard()
            .entry(run_id.to_string())
            .or_insert_with(|| {
                let mut b = [0u8; 16];
                getrandom::fill(&mut b).expect("the OS random source");
                b.iter().map(|x| format!("{x:02x}")).collect()
            })
            .clone()
    }

    pub(super) fn mint_secret() -> String {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).expect("the OS random source");
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// A wrapper token for `(run_id, connector_id)` at the row's current save: a later save gets another token, and this
    /// one is refused from then on ([`seq_mcp::Harness::connector_current`]).
    pub(super) fn connector_secret_for(&self, run_id: &str, connector_id: &str) -> String {
        let rev = self
            .store
            .guard()
            .connector_launch_rev(connector_id)
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut tokens = self.connector_tokens.guard();
        if let Some((token, _)) = tokens.iter().find(|(_, scope)| {
            matches!(scope, TokenScope::Connector { run_id: r, connector_id: c, rev: v }
                if r == run_id && c == connector_id && *v == rev)
        }) {
            return token.clone();
        }
        loop {
            let token = Self::mint_secret();
            if tokens.contains_key(&token) || self.secrets.guard().values().any(|s| s == &token) {
                continue;
            }
            tokens.insert(
                token.clone(),
                TokenScope::Connector {
                    run_id: run_id.into(),
                    connector_id: connector_id.into(),
                    rev,
                },
            );
            return token;
        }
    }

    pub(super) fn register_connector_launches(
        &self,
        run_id: &str,
        launches: &[sequence_core::connectors::Launch],
    ) {
        let registered = launches
            .iter()
            .filter(|l| l.args.first().is_some_and(|a| a == "connector-run"))
            .map(|l| l.args[1..].to_vec())
            .collect();
        self.connector_runs
            .guard()
            .insert(run_id.into(), registered);
    }

    /// A tool count is a live, registered probe run too: its wrapper token is connector-scoped and dies with the probe.
    pub(crate) fn register_connector_probe(
        &self,
        launch: &sequence_core::connectors::Launch,
    ) -> (String, String) {
        let run_id = format!("connector-probe-{}", Self::mint_secret());
        self.fences
            .guard()
            .insert(run_id.clone(), Arc::new(RunFence::default()));
        let _ = self.secret_for(&run_id);
        self.register_connector_launches(&run_id, std::slice::from_ref(launch));
        let connector = launch
            .args
            .iter()
            .position(|a| a == "--id")
            .and_then(|i| launch.args.get(i + 1))
            .cloned()
            .unwrap_or_default();
        let token = self.connector_secret_for(&run_id, &connector);
        (run_id, token)
    }

    pub(crate) fn register_connector_probe_args(&self, run_id: &str, args: &[String]) {
        self.connector_runs
            .guard()
            .insert(run_id.into(), vec![args.to_vec()]);
    }

    pub(crate) fn release_connector_probe(&self, run_id: &str) {
        if let Some(fence) = self.fences.guard().remove(run_id) {
            fence.revoke();
        }
        self.secrets.guard().remove(run_id);
        self.connector_runs.guard().remove(run_id);
        self.connector_tokens.guard().retain(
            |_, scope| !matches!(scope, TokenScope::Connector { run_id: r, .. } if r == run_id),
        );
    }

    /// The person's connectors this run gets (Settings > Connectors): for this agent, its teammate's own switches when the
    /// thread is a teammate's, none for a delegated run unless the connector allows sub-agents; and whether only Nova's
    /// list loads. Each is a `seqd connector-run` line that names secrets, never holds them.
    /// The connectors and the thread's own tools a run launches with. `read_only` is the turn's effective read only
    /// (its Pilot's own, its plan turn's or its being outside a coding thread), decided before this call: the scope
    /// must not read it off `run_id`, which may be a warm session's identity, not the turn's run.
    pub(super) fn connector_launches(
        &self,
        agent: &str,
        thread_id: i64,
        run_id: &str,
        depth: u32,
        mate: Option<&str>,
        read_only: bool,
    ) -> (Vec<sequence_core::connectors::Launch>, bool) {
        let s = self.store.guard();
        let all = s.connectors().unwrap_or_default();
        // A group member's run is its Pilot's; any other run is its thread's teammate's, if any.
        let teammate = mate
            .map(str::to_string)
            .or_else(|| s.thread_teammate(thread_id).map(|t| t.id));
        // The person's "use only Nova's list"; `open_with` adds a run held to reads.
        let strict = s
            .kv(sequence_core::connectors::STRICT_KEY)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1");
        let seqd = self.seqd.to_string_lossy();
        let socket = self.socket.to_string_lossy();
        let workspace = s.thread_workspace(thread_id).ok().flatten();
        let tools_enabled = s.app_settings_tools_enabled(workspace.as_deref());
        let mut launches: Vec<_> =
            sequence_core::connectors::for_run(&all, agent, teammate.as_deref(), depth)
                .into_iter()
                .filter(|c| tools_enabled.get(&c.id).and_then(Value::as_bool) != Some(false))
                .filter(|c| !crate::connectors::through_agent_row(c))
                .map(|c| sequence_core::connectors::launch(c, &seqd, &socket, Some(run_id)))
                .map(|mut l| {
                    if !sequence_core::toolsearch::searches_itself(agent) {
                        let over = sequence_core::toolsearch::DEFER_OVER_BYTES.to_string();
                        l.args.splice(1..1, ["--search-over".into(), over]);
                    }
                    l
                })
                .collect();
        // Sequence's own tools for this thread (Nova MCP slice 1): a group member's run acts in its channel.
        let target = match s.thread(thread_id).ok().flatten() {
            Some(t) if t.kind == "member" => t.parent_id.unwrap_or(thread_id),
            _ => thread_id,
        };
        let pilot = teammate
            .as_deref()
            .map(sequence_core::groupchat::mate_member_id)
            .unwrap_or_else(|| agent.to_string());
        let mut tools = sequence_core::connectors::thread_launch(
            &seqd,
            target,
            &pilot,
            s.db_path().as_deref(),
            read_only,
            self.hub.run_on_its_own(run_id),
            Some((&socket, run_id)),
        );
        // Its steps show in this thread already: the tools add no second row for the same call.
        if target == thread_id {
            tools.env.push((
                sequence_core::threadtools::ENV_STEPS_HERE.into(),
                "1".into(),
            ));
        }
        launches.push(tools);
        (launches, strict)
    }
}

/// Tell the approval hub where a Claude run's CLI keeps its own scratch files (`<temp>/claude/<project slug>`), so Auto
/// treats that folder as inside bounds like the run's folder (`ApprovalHub::set_run_scratch`). `dir` is the folder the CLI
/// works in; the verbatim prefix of a canonical Windows path is dropped, since the CLI names its scratch folder after the
/// plain path. Another agent's run gets none.
pub fn set_run_scratch_for(hub: &ApprovalHub, run_id: &str, agent: &str, dir: &Path) {
    if agent != "claude" {
        return;
    }
    let s = dir.to_string_lossy();
    let plain = s.strip_prefix(r"\\?\").unwrap_or(&s);
    hub.set_run_scratch(
        run_id,
        seq_providers::claude::scratch_root(Path::new(plain)),
    );
}

/// The harness MCP server (`seqd mcp` for this run) for agents that take MCP servers at session start: ACP agents
/// (`session/new` `mcpServers`) and Codex (`thread/start` `config`). Claude gets the same server through
/// `--mcp-config`.
pub(super) fn configure_harness_mcp(
    spec: &mut SessionSpec,
    agent: &str,
    seqd: &std::path::Path,
    socket: &std::path::Path,
    run_id: &str,
    depth: u32,
) {
    if seq_providers::transport_for(agent) == seq_providers::Transport::ClaudeStreamJson {
        return;
    }
    spec.mcp_servers.push(McpServerSpec {
        name: "seq".into(),
        command: seqd.to_path_buf(),
        args: vec![
            "mcp".into(),
            "--socket".into(),
            socket.to_string_lossy().into_owned(),
            "--run".into(),
            run_id.into(),
            "--depth".into(),
            depth.to_string(),
        ],
        env: vec![],
    });
}

/// Give every real connector wrapper launch its own scoped token. A lookalike command gets none.
pub(super) fn scope_connector_launches(
    launches: &mut [sequence_core::connectors::Launch],
    seqd: &std::path::Path,
    mut token_for: impl FnMut(&str) -> String,
) {
    for l in launches.iter_mut().filter(|l| {
        std::path::Path::new(&l.command) == seqd
            && l.args.first().is_some_and(|a| a == "connector-run")
    }) {
        if let Some(id) = l
            .args
            .iter()
            .position(|a| a == "--id")
            .and_then(|i| l.args.get(i + 1))
            .cloned()
        {
            let token = token_for(&id);
            l.env
                .retain(|(key, _)| !key.eq_ignore_ascii_case("SEQ_RUN_TOKEN"));
            l.env.push(("SEQ_RUN_TOKEN".into(), token));
        }
    }
}

/// The person's connectors next to `seq`, by each agent's own mechanism: Claude's `--mcp-config` JSON gains them (and
/// `--strict-mcp-config` with only Nova's list); Codex and ACP agents get them in `mcp_servers` (Codex then replaces its
/// whole table; ACP agents have no switch, so their own servers still load). A friend's run gets Nova's harness only,
/// strict: none of the person's connectors or own servers.
pub(super) fn configure_connectors(
    spec: &mut SessionSpec,
    agent: &str,
    launches: &[sequence_core::connectors::Launch],
    strict: bool,
) {
    let (launches, strict) = if spec.asks {
        (&[][..], true)
    } else {
        (launches, strict)
    };
    if seq_providers::transport_for(agent) == seq_providers::Transport::ClaudeStreamJson {
        if let Some(i) = spec.args.iter().position(|a| a == "--mcp-config") {
            if let Some(cfg) = spec.args.get_mut(i + 1) {
                *cfg = sequence_core::connectors::claude_config(cfg, launches);
            }
        }
        if strict {
            spec.args.push("--strict-mcp-config".into());
        }
        return;
    }
    spec.mcp_strict = strict;
    for l in launches {
        spec.mcp_servers.push(McpServerSpec {
            name: l.name.clone(),
            command: l.command.clone().into(),
            args: l.args.clone(),
            env: l.env.clone(),
        });
    }
}

impl Live {
    /// `thread://tools` `{thread_id, after, upto}`: Sequence's own thread server (`seqd mcp thread`) wrote the rows
    /// `(after, upto]` of the thread into the store; the open thread draws them without a reload (Nova MCP slice 2).
    pub fn thread_tools_changed(&self, thread_id: i64, after: i64, upto: i64) {
        let _ = self.events.send(
            "thread://tools",
            json!({"thread_id": thread_id, "after": after, "upto": upto}),
        );
    }

    /// `settings://changed`, as the store's own hook says it, for a write another process made (an agent's
    /// `settings_change` through `seqd mcp thread`).
    pub fn settings_changed_elsewhere(&self, workspace: Option<&str>) {
        let c = sequence_core::changes::Change::Settings {
            workspace: workspace.map(String::from),
        };
        let _ = self.events.send(c.event(), c);
    }

    /// Whether runs here are listed `browser` and `computer`, Main's: the browser by its one switch
    /// ([`crate::browser::enabled`], on by default), computer use by `tools.json` (off with no file).
    pub fn tool_switches(&self) -> seq_mcp::ToolSwitches {
        let mut s = seq_mcp::ToolSwitches::load(&self.data.join(seq_mcp::TOOL_SWITCHES_FILE));
        s.browser = self
            .store
            .lock()
            .map(|st| crate::browser::enabled(&st, &self.data, None))
            .unwrap_or(true);
        s
    }

    /// Set one or both switches, keeping the other as saved: the browser's in Main's settings
    /// ([`crate::browser::set_enabled`]), computer use's in `tools.json`, written whole. `AppHarness::caps` reads both at
    /// every listing, so every open run sees the change on its next `tools/list`, with no restart.
    pub fn set_tool_switches(
        &self,
        browser: Option<bool>,
        computer: Option<bool>,
    ) -> std::io::Result<seq_mcp::ToolSwitches> {
        if let Some(b) = browser {
            let st = self
                .store
                .lock()
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            crate::browser::set_enabled(&st, None, b).map_err(std::io::Error::other)?;
        }
        if let Some(c) = computer {
            let path = self.data.join(seq_mcp::TOOL_SWITCHES_FILE);
            let mut s = seq_mcp::ToolSwitches::load(&path);
            s.computer = c;
            s.save(&path)?;
        }
        Ok(self.tool_switches())
    }
}
