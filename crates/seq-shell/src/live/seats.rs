//! Whose seat a run holds and what it may read: setup ceilings, guardrails, chat and memory access.
use super::*;

/// Lowers a run to its setup's approval mode (a teammate's `approval`); never raises it. An unattended or held run is
/// lowered too and stays unattended. Off with `SETUP_APPROVAL`.
pub fn clamp_to_setup(hub: &ApprovalHub, run_id: &str, setup: Option<Mode>) {
    let Some(ceiling) = setup else { return };
    if !SETUP_APPROVAL {
        return;
    }
    hub.set_run_ceiling(run_id, ceiling);
}

/// Holds a run to its teammate's setup: the approval ceiling and the tool list. Called after every step that sets the run's
/// policy from its lead or the chat (`inherit_run`, `set_run_mode`), which would otherwise replace the setup's limits.
/// While Home's "Pilots decide" is on ([`pilots_decide`]) every Pilot's run but a Read only one approves on its own,
/// logged: no card, and its ask-before words and the guardrails do not apply. A Read only Pilot, and one whose
/// permission this build does not know (read as Read only), keep their permission.
pub fn apply_setup(
    hub: &ApprovalHub,
    store: &sequence_core::store::Store,
    run_id: &str,
    t: &sequence_core::teammates::Teammate,
) {
    clamp_to_setup(hub, run_id, t.approval);
    hub.set_run_setup_tools(run_id, &t.name, t.tools.clone());
    sequence_core::pilots::apply(hub, run_id, t);
    let read_only = t.pilot.permission == Some(sequence_core::pilots::Permission::ReadOnly);
    if pilots_decide(store) && !read_only {
        hub.set_run_on_its_own(run_id);
    }
}

/// Home's "Pilots decide" switch: on while every Pilot's default permission is Full access (`pilot_defaults`, the one
/// value the switch writes). Fail closed: defaults that cannot be read keep every Pilot asking.
pub fn pilots_decide(store: &sequence_core::store::Store) -> bool {
    store
        .pilot_defaults()
        .is_ok_and(|d| d.permission == Some(sequence_core::pilots::Permission::FullAutonomy))
}

/// Every run asks before what the person's guardrails name (Control, "Always ask before"), outside full autonomy, which
/// has no guardrails. Fail closed: guardrails that cannot be read hold every word.
pub fn apply_guardrails(hub: &ApprovalHub, store: &sequence_core::store::Store, run_id: &str) {
    let words = store
        .guardrails()
        .map(|g| g.ask_before)
        .unwrap_or_else(|_| {
            sequence_core::pilots::GUARDRAIL_WORDS
                .map(String::from)
                .to_vec()
        });
    hub.set_run_pilot(run_id, false, &words);
}

/// The workspace admin policy a run of `thread_id` keeps to (lane p7): the stored record of the thread's
/// workspace (`threads.workspace`), `None` when its admins set none, the narrowest policy when it cannot be read
/// ([`sequence_core::workspace_rules::thread_policy`]). A start asks `workspace_rules::agent_barred` first.
pub fn workspace_policy_of(
    store: &sequence_core::store::Store,
    thread_id: i64,
) -> Option<sequence_core::workspace_policy::WorkspacePolicy> {
    sequence_core::workspace_rules::thread_policy(store, thread_id)
}

/// [`apply_setup`] for the teammate whose side thread `thread_id` is, if any.
pub fn apply_thread_setup(
    hub: &ApprovalHub,
    store: &sequence_core::store::Store,
    run_id: &str,
    thread_id: i64,
) {
    match crate::teammates::of_thread(store, thread_id) {
        Some(m) => apply_setup(hub, store, run_id, &m),
        // Fail closed: a teammate thread whose teammate is gone or unreadable never runs in the chat's mode.
        None if store.thread_has_teammate_marker(thread_id) => apply_unloadable_setup(hub, run_id),
        None => {}
    }
}

/// Holds a run whose teammate cannot be loaded to Ask with no tool, and to reads: so it launches with only the servers
/// Nova dispatches (`Live::open_with`), not the person's own, whose writes no setup of its allows.
pub fn apply_unloadable_setup(hub: &ApprovalHub, run_id: &str) {
    hub.set_run_ceiling(run_id, Mode::Ask);
    hub.set_run_pilot(run_id, true, &[]);
    hub.set_run_setup_tools(
        run_id,
        "teammate unavailable",
        Some(vec![sequence_core::approval::NO_TOOL.to_string()]),
    );
}

/// The mode a run on another computer is sent with: the lead's, lowered to the setup's.
pub fn setup_mode(mode: Mode, setup: Option<Mode>) -> Mode {
    if SETUP_APPROVAL {
        sequence_core::profiles::effective_mode(mode, setup)
    } else {
        mode
    }
}

/// The `setup_approval` flag: a teammate's own approval mode counts. Rollback: false.
pub(super) const SETUP_APPROVAL: bool = true;

/// What a delegate or resume from a run the hub has no policy for is told: it would be judged by no one's rules.
pub(super) const NO_POLICY_REFUSED: &str =
    "this run has no permission policy, so it cannot start or resume another run";

/// The `workspace` actions that read the person's chats (`dm::workspace_call`): only the person's own seat may call them.
pub fn workspace_reads_chats(action: &str) -> bool {
    matches!(action, "chats" | "search" | "read" | "file")
}

/// The refusal `workspace` gives a chat-reading action outside the person's own seat.
pub(super) fn workspace_gate(
    hub: &ApprovalHub,
    run_id: &str,
    action: &str,
) -> Result<(), HarnessError> {
    if workspace_reads_chats(action) && !own_seat(hub, run_id, false) {
        return Err(HarnessError::Failed(seq_mcp::CHATS_REFUSED.into()));
    }
    Ok(())
}

/// Whether `run_id` is the person's own seat in their own chat (ticket 80): the person here sent its prompt (not a peer, nor
/// a side thread a peer's run started) and someone is there (not a routine or an approved proposal's held run), and it is
/// not a teammate's direct message (which reads through `workspace`). Only such a run reads the person's chats.
pub fn own_seat(hub: &ApprovalHub, run_id: &str, dm: bool) -> bool {
    hub.has_policy(run_id) && !dm && !hub.is_peer(run_id) && !hub.is_unattended(run_id)
}

/// How far `run_id` may read the person's chats: the person's own seat reads them all; a
/// bot's approved chat (a declining run, which the person set up) reads only inside its scope, every read logged; a run with
/// no one present (a routine, a walk-away brief, any other held run), a peer's run and a teammate's direct message read none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatAccess {
    All,
    Scoped,
    Blocked,
}

/// The [`ChatAccess`] of `run_id` (`dm`: it answers a teammate's direct message, which reads through `workspace`).
pub fn chat_access(hub: &ApprovalHub, run_id: &str, dm: bool) -> ChatAccess {
    if dm || hub.is_peer(run_id) {
        ChatAccess::Blocked
    } else if own_seat(hub, run_id, dm) {
        ChatAccess::All
    } else if hub.is_declining(run_id) {
        ChatAccess::Scoped
    } else {
        ChatAccess::Blocked
    }
}

/// Whether `run_id` may read the person's chats at all (read-only): see [`chat_access`].
pub fn reads_chats(hub: &ApprovalHub, run_id: &str, dm: bool) -> bool {
    chat_access(hub, run_id, dm) != ChatAccess::Blocked
}

/// Whether `run_id` may read the person's memory (security review of ticket 134, item 2; the ticket 80 decision,
/// "unattended runs are blocked"): the run classes that read chats, a teammate's direct message included (it is the
/// person's own). The person's own seat and a bot's run read, every read logged; a routine, a walk-away brief or any
/// other held run, a peer's run and a run with no permission policy read none.
pub fn reads_memory(hub: &ApprovalHub, run_id: &str) -> bool {
    chat_access(hub, run_id, false) != ChatAccess::Blocked
}

/// Friend memory: a friend never reads the person's memory, but the person's own Pilot answering a
/// friend may look in the person's brain when it decides to. The read is a tool call the Pilot makes, logged and shown
/// in the run, and the friend gets only what the Pilot answers. Nothing is put in the friend's turn unasked
/// ([`reads_memory`] stays closed to a peer), a bot or a friend's run with no Pilot of the person's reads none, a paired
/// computer's run neither, and memory writes stay refused to every peer run.
pub fn pilot_answers_friend(hub: &ApprovalHub, store: &Store, run_id: &str, thread: i64) -> bool {
    hub.is_peer(run_id)
        && !hub.is_device(run_id)
        && crate::teammates::mate_of_run(store, run_id, thread)
            .is_some_and(|m| store.find_teammate(&m.teammate).is_some())
}

/// The refusal a memory read gets outside [`reads_memory`] and [`pilot_answers_friend`].
pub(super) fn memory_gate(
    hub: &ApprovalHub,
    store: &Mutex<Store>,
    runs: &Mutex<HashMap<String, i64>>,
    run_id: &str,
) -> Result<(), HarnessError> {
    let thread = || runs.guard().get(run_id).copied();
    if reads_memory(hub, run_id)
        || thread().is_some_and(|t| pilot_answers_friend(hub, &store.guard(), run_id, t))
    {
        Ok(())
    } else {
        Err(HarnessError::Failed(seq_mcp::MEMORY_REFUSED.into()))
    }
}
