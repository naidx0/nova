//! Sequence Nova core: agent process runner, event protocol, store, context budgeting.
//! Pure Rust, no Tauri dependency. Used by the daemon and the desktop shell.
pub mod accounts;
pub mod activity;
pub mod agent_commands;
pub mod agent_slots;
pub mod applink;
pub mod approval;
pub mod artifacts;
pub mod asks;
pub mod brain;
pub mod brand;
pub mod canvas;
pub mod changes;
pub mod chatapi;
pub mod chatinvites;
pub mod checkpoint;
pub mod compact;
pub mod connectors;
pub mod context;
pub mod context_handoff;
pub mod control;
pub mod corpus;
pub mod denied;
pub mod detect;
pub mod diffstat;
pub mod docs;
pub mod envapi;
pub mod event;
pub mod factory;
pub mod factorystore;
pub mod failover;
pub mod fakeguard;
pub mod fsx;
pub mod gate_suggest;
pub mod gatehook;
pub mod ghenv;
pub mod goals;
pub mod group;
pub mod groupchat;
pub mod habit_review;
pub mod history_detect;
pub mod history_import;
pub mod home;
pub mod homeapi;
pub mod ids;
pub mod inbox;
pub mod ipc;
pub mod jobs;
pub mod legacy;
pub(crate) mod lex;
pub mod library;
pub mod limits;
pub mod location;
pub mod mate_tasks;
pub mod matememory;
pub mod memapi;
pub mod memberrelay;
pub mod members;
pub mod memembed;
pub mod memfacts;
pub mod memlayers;
pub mod memreader;
pub mod memsource;
pub mod mychats;
pub mod naming;
pub mod notify;
pub mod parallax;
pub mod people;
pub mod pilot_morning;
pub mod pilot_prompt;
pub mod pilots;
pub mod places;
pub mod privacy;
pub mod process;
pub mod profiles;
pub mod project_look;
pub mod projectfiles;
pub mod proof;
pub mod proofdb;
pub mod providers;
pub mod recall;
pub mod receipt;
pub mod refusal;
pub mod resume;
pub mod review;
pub mod rooms;
pub mod router;
pub mod routine_templates;
pub mod runfolder;
pub mod runlog;
pub mod runner;
pub mod runs;
pub mod sandboxes;
pub mod scheduler;
pub mod search;
pub(crate) mod secret_paths;
pub mod sessions;
pub mod settings;
pub mod settingsapi;
pub mod settingstools;
pub mod settle;
pub mod setup_import;
pub mod share;
pub mod sidebar;
pub mod skills;
pub mod slash;
pub mod sort;
pub mod steps;
pub mod store;
pub mod sync;
pub mod team;
pub mod team_packs;
pub mod teamfile;
pub mod teammates;
pub mod teamview;
pub mod threadstatus;
pub mod threadtools;
pub mod tickets;
pub mod toolsearch;
pub mod turnqueue;
pub mod unread;
pub mod waiting;
pub mod whereami;
pub mod witness;
pub mod workspace_md;
pub mod workspace_metrics;
pub mod workspace_policy;
pub mod workspace_rules;
pub mod workspaces;
pub mod worktree;
pub mod writing;

pub use event::{
    scratch_place, AgentCommand, AgentEvent, ExitTermination, StepArea, StepKind, StepPlace,
    StepStatus, StepTool, TextPhase,
};
pub use runner::{AgentRun, AgentSpec, RunHandle};
pub use store::Store;

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
