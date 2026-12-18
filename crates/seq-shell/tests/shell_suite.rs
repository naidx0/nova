// One integration binary for the tests that do not mutate process-wide state.

#[path = "agent_cap_wait.rs"]
mod agent_cap_wait;

#[path = "coding_threads.rs"]
mod coding_threads;

#[path = "conformance.rs"]
mod conformance;

#[path = "context_handoff.rs"]
mod context_handoff;

#[path = "default_model_runs.rs"]
mod default_model_runs;

#[path = "control_run_mate_session.rs"]
mod control_run_mate_session;

#[path = "cross_device_bench.rs"]
mod cross_device_bench;

#[path = "gh_path.rs"]
mod gh_path;

#[path = "gates_plain_folder.rs"]
mod gates_plain_folder;

#[path = "group_turn_records.rs"]
mod group_turn_records;

#[path = "journey_delegate_failover.rs"]
mod journey_delegate_failover;

#[path = "legacy_bots.rs"]
mod legacy_bots;

#[path = "limit_resume.rs"]
mod limit_resume;

#[path = "limit_resume_restart.rs"]
mod limit_resume_restart;

#[path = "memory_head.rs"]
mod memory_head;

#[path = "parallel_approvals.rs"]
mod parallel_approvals;

#[path = "peers_two_machines.rs"]
mod peers_two_machines;

#[path = "pilot_approvals.rs"]
mod pilot_approvals;

#[path = "rev1232_reused_id.rs"]
mod rev1232_reused_id;

#[path = "room_runs_own_chat.rs"]
mod room_runs_own_chat;

#[path = "ssh_config.rs"]
mod ssh_config;

#[path = "subscription.rs"]
mod subscription;

#[path = "team_file.rs"]
mod team_file;

#[path = "store_reads_bench.rs"]
mod store_reads_bench;
