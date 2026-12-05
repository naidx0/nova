// One integration binary for the tests that do not mutate process-wide state.

#[path = "acp_check.rs"]
mod acp_check;

#[path = "acp_child_dies.rs"]
mod acp_child_dies;

#[path = "acp_registry.rs"]
mod acp_registry;

#[path = "acp_whereami.rs"]
mod acp_whereami;

#[path = "brief.rs"]
mod brief;

#[path = "claude_child_dies.rs"]
mod claude_child_dies;

#[path = "codex_child_dies.rs"]
mod codex_child_dies;

#[path = "codex_fidelity.rs"]
mod codex_fidelity;

#[path = "failover.rs"]
mod failover;

#[path = "friend_home.rs"]
mod friend_home;

#[path = "limits_probe.rs"]
mod limits_probe;

#[path = "local_agent.rs"]
mod local_agent;

#[path = "models.rs"]
mod models;

#[path = "plan_tasks.rs"]
mod plan_tasks;

#[path = "probe_acp.rs"]
mod probe_acp;

#[path = "probe_check.rs"]
mod probe_check;

#[path = "probe_claude.rs"]
mod probe_claude;

#[path = "probe_codex.rs"]
mod probe_codex;

#[path = "probe_runner.rs"]
mod probe_runner;

#[path = "provider_errors.rs"]
mod provider_errors;

#[path = "rev1097.rs"]
mod rev1097;

#[path = "rev1114.rs"]
mod rev1114;

#[path = "rev1114_cpu.rs"]
mod rev1114_cpu;

#[path = "rev1126.rs"]
mod rev1126;

#[path = "review_failover.rs"]
mod review_failover;

#[path = "review_ux_rust.rs"]
mod review_ux_rust;

#[path = "seq_providers_rev1093.rs"]
mod seq_providers_rev1093;

#[path = "sessions.rs"]
mod sessions;

#[path = "skip_literal.rs"]
mod skip_literal;

#[path = "slot_freed_on_exit.rs"]
mod slot_freed_on_exit;

#[path = "task_ids.rs"]
mod task_ids;

#[path = "turn_guard.rs"]
mod turn_guard;

#[path = "turn_outcome.rs"]
mod turn_outcome;
