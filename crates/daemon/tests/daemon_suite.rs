// One integration binary for the tests that do not mutate process-wide state.

#[path = "accounts_pool.rs"]
mod accounts_pool;

#[path = "approvals.rs"]
mod approvals;

#[path = "brain_cli.rs"]
mod brain_cli;

#[path = "brief.rs"]
mod brief;

#[path = "brief_slots.rs"]
mod brief_slots;

#[path = "chat_cli.rs"]
mod chat_cli;

#[path = "chats_e2e.rs"]
mod chats_e2e;

#[path = "connector_refresh.rs"]
mod connector_refresh;

#[path = "connector_run.rs"]
mod connector_run;

#[path = "connector_scope.rs"]
mod connector_scope;

#[path = "core_cli.rs"]
mod core_cli;

#[path = "corpus_cli.rs"]
mod corpus_cli;

#[path = "factory_cli.rs"]
mod factory_cli;

#[path = "fake_run_guard.rs"]
mod fake_run_guard;

#[path = "gate_hook.rs"]
mod gate_hook;

#[path = "handoff_files.rs"]
mod handoff_files;

#[path = "harness_tools.rs"]
mod harness_tools;

#[path = "home_cli.rs"]
mod home_cli;

#[path = "import_cli.rs"]
mod import_cli;

#[path = "key_stdin_959.rs"]
mod key_stdin_959;

#[path = "live_limits.rs"]
mod live_limits;

#[path = "login_detected.rs"]
mod login_detected;

#[path = "memory_cli.rs"]
mod memory_cli;

#[path = "memory_e2e.rs"]
mod memory_e2e;

#[path = "rev1263_refresh.rs"]
mod rev1263_refresh;

#[path = "settings_cli.rs"]
mod settings_cli;

#[path = "team_tools.rs"]
mod team_tools;

#[path = "thread_mcp.rs"]
mod thread_mcp;

#[path = "tickets_cli.rs"]
mod tickets_cli;

#[path = "usage_cache_first.rs"]
mod usage_cache_first;

#[path = "usage_habits.rs"]
mod usage_habits;

#[path = "usage_matrix.rs"]
mod usage_matrix;

#[path = "watch.rs"]
mod watch;
