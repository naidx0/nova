// One integration binary for the crate-root-independent tests; process-wide env and cwd cases keep their own binaries.

#[path = "common/mod.rs"]
mod common;

#[path = "agent_slots.rs"]
mod agent_slots;

#[path = "always_allow.rs"]
mod always_allow;
#[path = "always_allow_scopes.rs"]
mod always_allow_scopes;

#[path = "approval_bench.rs"]
mod approval_bench;

#[path = "approval_connector_scopes.rs"]
mod approval_connector_scopes;

#[path = "approval_labels.rs"]
mod approval_labels;

#[path = "approval_pending.rs"]
mod approval_pending;

#[path = "approval_timeout.rs"]
mod approval_timeout;

#[path = "artifacts.rs"]
mod artifacts;

#[path = "attribution_cases.rs"]
mod attribution_cases;

#[path = "backend_round2.rs"]
mod backend_round2;

#[path = "brain_recall_eval.rs"]
mod brain_recall_eval;

#[path = "channel_behaviour.rs"]
mod channel_behaviour;

#[path = "checkpoint.rs"]
mod checkpoint;

#[path = "child_pulse.rs"]
mod child_pulse;

#[path = "concurrent_runs.rs"]
mod concurrent_runs;

#[path = "connectors_probe.rs"]
mod connectors_probe;
#[path = "connectors_session.rs"]
mod connectors_session;

#[path = "context_compact.rs"]
mod context_compact;

#[path = "context_handoff.rs"]
mod context_handoff;

#[path = "context_history.rs"]
mod context_history;

#[path = "control_gates.rs"]
mod control_gates;

#[path = "corpus_scale.rs"]
mod corpus_scale;

#[path = "corpus_search.rs"]
mod corpus_search;

#[path = "credential_reads.rs"]
mod credential_reads;

#[path = "d4_memory_tags.rs"]
mod d4_memory_tags;

#[path = "d5_relay_http.rs"]
mod d5_relay_http;

#[path = "detect_paths.rs"]
mod detect_paths;

#[path = "detect_program.rs"]
mod detect_program;

#[path = "dm_tools.rs"]
mod dm_tools;

#[path = "edit_root.rs"]
mod edit_root;

#[path = "factory.rs"]
mod factory_file;

#[path = "factory_store.rs"]
mod factory_store_file;

#[path = "failover.rs"]
mod failover;

#[path = "fake_agent.rs"]
mod fake_agent;

#[path = "file_preview.rs"]
mod file_preview;

#[path = "fold_lock.rs"]
mod fold_lock;

#[path = "governed_memory.rs"]
mod governed_memory;

#[path = "group_store.rs"]
mod group_store;

#[path = "history_import.rs"]
mod history_import;

#[path = "history_import_hardening.rs"]
mod history_import_hardening;

#[path = "history_import_root_fifo.rs"]
mod history_import_root_fifo;

#[path = "invite_links.rs"]
mod invite_links;

#[path = "legacy_names.rs"]
mod legacy_names;

#[path = "local_agent_rows.rs"]
mod local_agent_rows;

#[path = "mate_tasks.rs"]
mod mate_tasks;

#[path = "mate_workspace_memory.rs"]
mod mate_workspace_memory;

#[path = "mcp_tool_phrases.rs"]
mod mcp_tool_phrases;

#[path = "memory_aliases.rs"]
mod memory_aliases;

#[path = "memory_facts.rs"]
mod memory_facts;

#[path = "memory_fts.rs"]
mod memory_fts;

#[path = "memory_holes.rs"]
mod memory_holes;

#[path = "memory_hygiene.rs"]
mod memory_hygiene;

#[path = "memory_layer_bench.rs"]
mod memory_layer_bench;

#[path = "memory_pins.rs"]
mod memory_pins;

#[path = "memory_project.rs"]
mod memory_project;

#[path = "memory_project_scope.rs"]
mod memory_project_scope;

#[path = "memory_recall.rs"]
mod memory_recall;

#[path = "memory_recall_eval.rs"]
mod memory_recall_eval;

#[path = "memory_turn_hint.rs"]
mod memory_turn_hint;

#[path = "memory_structured.rs"]
mod memory_structured;

#[path = "memory_access.rs"]
mod memory_access;
#[path = "memory_workspace_scope.rs"]
mod memory_workspace_scope;

#[path = "network_reads.rs"]
mod network_reads;

#[path = "old_store_upgrade.rs"]
mod old_store_upgrade;

#[path = "peer_reads.rs"]
mod peer_reads;

#[path = "people.rs"]
mod people;

#[path = "places.rs"]
mod places;

#[path = "process.rs"]
mod process;

#[path = "process_tree.rs"]
mod process_tree;

#[path = "profile_create.rs"]
mod profile_create;

#[path = "profiles.rs"]
mod profiles;

#[path = "project_sessions.rs"]
mod project_sessions;

#[path = "projectfiles.rs"]
mod projectfiles;

#[path = "prompt_budget.rs"]
mod prompt_budget;

#[path = "refusal.rs"]
mod refusal;

#[path = "relay_https.rs"]
mod relay_https;

#[path = "relay_worker.rs"]
mod relay_worker;

#[path = "reply_fold_time.rs"]
mod reply_fold_time;

#[path = "resume.rs"]
mod resume;

#[path = "rev1065.rs"]
mod rev1065;

#[path = "rev1065b_hook.rs"]
mod rev1065b_hook;

#[path = "rev1093.rs"]
mod rev1093;

#[path = "rev1093_base.rs"]
mod rev1093_base;

#[path = "rev1100.rs"]
mod rev1100;

#[path = "rev1142.rs"]
mod rev1142;

#[path = "rev1159.rs"]
mod rev1159;

#[path = "rev1177_attack.rs"]
mod rev1177_attack;

#[path = "review_repro.rs"]
mod review_repro;

#[path = "review_ui_contract.rs"]
mod review_ui_contract;

#[path = "review_ux_rust.rs"]
mod review_ux_rust;

#[path = "review_ux_rust_history.rs"]
mod review_ux_rust_history;

#[path = "runlog.rs"]
mod runlog;

#[path = "settle_orphans.rs"]
mod settle_orphans;

#[path = "sqlite_build.rs"]
mod sqlite_build;

#[path = "stop_children.rs"]
mod stop_children;

#[path = "store_migrate.rs"]
mod store_migrate;

#[path = "thread_pin.rs"]
mod thread_pin;

#[path = "thread_preview.rs"]
mod thread_preview;

#[path = "thread_status.rs"]
mod thread_status;

#[path = "thread_status_guard.rs"]
mod thread_status_guard;

#[path = "tickets.rs"]
mod tickets_file;

#[path = "topics.rs"]
mod topics;

#[path = "turn_outcomes.rs"]
mod turn_outcomes;

#[path = "typed_note_secrets.rs"]
mod typed_note_secrets;

#[path = "usage_cache_write.rs"]
mod usage_cache_write;

#[path = "whereami.rs"]
mod whereami;

#[path = "workspaces.rs"]
mod workspaces;

#[path = "worktree.rs"]
mod worktree_file;

#[path = "web_search.rs"]
mod web_search;
