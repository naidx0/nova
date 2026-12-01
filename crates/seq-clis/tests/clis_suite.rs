// One integration binary for the tests that do not mutate process-wide state.

#[path = "antigravity.rs"]
mod antigravity;

#[path = "antigravity_install.rs"]
mod antigravity_install;

#[path = "clis.rs"]
mod clis;

#[path = "codex_managed.rs"]
mod codex_managed;

#[path = "d3_winget_pathext.rs"]
mod d3_winget_pathext;

#[path = "depth.rs"]
mod depth;

#[path = "gui_path.rs"]
mod gui_path;

#[path = "job.rs"]
mod job;

#[path = "pure.rs"]
mod pure;

#[path = "resolve.rs"]
mod resolve;

#[path = "review_w5.rs"]
mod review_w5;

#[path = "review_windows.rs"]
mod review_windows;

#[path = "windows.rs"]
mod windows;
