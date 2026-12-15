// One integration binary for the tests that do not mutate process-wide state.

#[path = "bounded_memory.rs"]
mod bounded_memory;

#[path = "bounded_walk.rs"]
mod bounded_walk;

#[path = "busy_and_bad_files.rs"]
mod busy_and_bad_files;

#[path = "cost_rollup.rs"]
mod cost_rollup;

#[path = "cursor_tail.rs"]
mod cursor_tail;

#[path = "habits.rs"]
mod habits;

#[path = "reader.rs"]
mod reader;

#[path = "review_head_prefix.rs"]
mod review_head_prefix;

#[path = "review_scan_cost.rs"]
mod review_scan_cost;

#[path = "review_ux_rust.rs"]
mod review_ux_rust;

#[path = "review_w5.rs"]
mod review_w5;

#[path = "run_class.rs"]
mod run_class;

#[path = "run_tokens.rs"]
mod run_tokens;

#[path = "scan_budget.rs"]
mod scan_budget;

#[path = "usage.rs"]
mod usage;

#[path = "worst_used.rs"]
mod worst_used;
