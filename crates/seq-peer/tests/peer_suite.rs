// One integration binary for the tests that do not mutate process-wide state.

#[path = "common/mod.rs"]
mod common;

#[path = "agent_owners.rs"]
mod agent_owners;

#[path = "approval_threads.rs"]
mod approval_threads;

#[path = "behind_the_log.rs"]
mod behind_the_log;

#[path = "blobs.rs"]
mod blobs;

#[path = "board.rs"]
mod board;

#[path = "bot_grants.rs"]
mod bot_grants;

#[path = "call_attribution.rs"]
mod call_attribution;

#[path = "device_blobs.rs"]
mod device_blobs;

#[path = "device_circle.rs"]
mod device_circle;

#[path = "device_links.rs"]
mod device_links;

#[path = "doc_updates.rs"]
mod doc_updates;

#[path = "friend_codes.rs"]
mod friend_codes;

#[path = "guest_trust.rs"]
mod guest_trust;

#[path = "handoff.rs"]
mod handoff;

#[path = "host_move.rs"]
mod host_move;

#[path = "host_session.rs"]
mod host_session;

#[path = "invitations.rs"]
mod invitations;

#[path = "iroh_bench.rs"]
mod iroh_bench;

#[path = "iroh_e2e.rs"]
mod iroh_e2e;

#[path = "key_cap.rs"]
mod key_cap;

#[path = "local_relay_ca.rs"]
mod local_relay_ca;

#[path = "mailbox_frames.rs"]
mod mailbox_frames;

#[path = "notes.rs"]
mod notes;

#[path = "owner_decisions.rs"]
mod owner_decisions;

#[path = "peer_modes.rs"]
mod peer_modes;

#[path = "personal_workspace.rs"]
mod personal_workspace;

#[path = "places.rs"]
mod places;

#[path = "profiles.rs"]
mod profiles;

#[path = "reactions.rs"]
mod reactions;

#[path = "readmit_822.rs"]
mod readmit_822;

#[path = "replay_marks.rs"]
mod replay_marks;

#[path = "restart.rs"]
mod restart;

#[path = "restore_bound.rs"]
mod restore_bound;

#[path = "restore_join.rs"]
mod restore_join;

#[path = "roles_matrix.rs"]
mod roles_matrix;

#[path = "run_receipts.rs"]
mod run_receipts;

#[path = "sealed.rs"]
mod sealed;

#[path = "stream_catch_up.rs"]
mod stream_catch_up;

#[path = "stream_lossy.rs"]
mod stream_lossy;

#[path = "team_notes.rs"]
mod team_notes;

#[path = "team_roles.rs"]
mod team_roles;

#[path = "teammate_prompt.rs"]
mod teammate_prompt;
