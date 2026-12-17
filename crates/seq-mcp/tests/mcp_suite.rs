// One integration binary for the tests that do not mutate process-wide state.

#[path = "behavior_eval.rs"]
mod behavior_eval;

#[path = "brain_tool.rs"]
mod brain_tool;

#[path = "browser.rs"]
mod browser;

#[path = "chats_tool.rs"]
mod chats_tool;

#[path = "corpus_tool.rs"]
mod corpus_tool;

#[path = "dm_tool.rs"]
mod dm_tool;

#[path = "harness.rs"]
mod harness;

#[path = "machines_tool.rs"]
mod machines_tool;

#[path = "plugin_manifest.rs"]
mod plugin_manifest;

#[path = "plugins.rs"]
mod plugins;

#[path = "preview_tool.rs"]
mod preview_tool;

#[path = "project_actions_tool.rs"]
mod project_actions_tool;

#[path = "read_cap.rs"]
mod read_cap;

#[path = "read_only.rs"]
mod read_only;

#[path = "settings_tool.rs"]
mod settings_tool;

#[path = "team_tool.rs"]
mod team_tool;

#[path = "tool_set.rs"]
mod tool_set;

#[path = "worktree_tool.rs"]
mod worktree_tool;
