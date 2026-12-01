//! The thread under an approval (owner decision Oct 23 2026, wave 18).
//!
//! When a run in a peer chat asks for a tool call its decider must answer, the person who prompted it can say why it is
//! needed and the decider and the others can answer, on a small thread bound to that approval, before the decider
//! decides. The thread is talk only: a note never reaches an agent and never answers the approval. Only the decider's
//! own click on their own machine does ([`crate::wire::ApprovalRecord`] stays display only).
//!
//! Every machine keeps the approvals waiting in the chat as the chat's runs stream them (an `approval` event opens one,
//! its `approval_resolved` or the run's end closes it), so a note is accepted only on an approval that waits, by a
//! person, within the caps below. Notes travel as logged chat frames ([`crate::wire::MessageKind::Approval`]): signed by
//! their author, ordered and fanned out by the host, sealed per recipient like every frame.
use crate::wire::{Refusal, MAX_APPROVAL_NOTE_BYTES};
use sequence_core::AgentEvent;
use serde::{Deserialize, Serialize};

/// Approvals kept open at once per chat. Past this the oldest of whoever holds the most goes (the host's own runs are
/// one holder, each member's re-streamed runs, `<key short>/<run>`, another), so one member cannot evict the others.
pub const MAX_OPEN_APPROVALS: usize = 64;
/// Notes on one approval's thread.
pub const MAX_APPROVAL_NOTES: usize = 32;
/// Notes one person may write on one approval's thread (security review of ux-w17, L2): a share, so nobody fills the
/// thread for everyone else.
pub const MAX_NOTES_PER_PERSON: usize = 8;

/// One note on an approval's thread, in host order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalNote {
    pub host_seq: u64,
    /// The person who wrote it.
    pub from: String,
    pub text: String,
}

/// An approval waiting in the chat, and its thread so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenApproval {
    /// The run as the host streams it (a member's own run is `<their key short>/<run>`).
    pub run: String,
    /// The approval's id in that run.
    pub id: String,
    /// The agent member asking.
    pub agent: String,
    pub notes: Vec<ApprovalNote>,
}

/// Whether `text` may be a note: one to [`MAX_APPROVAL_NOTE_BYTES`] bytes with something in it, no control characters
/// but newlines and tabs.
pub fn check_note(text: &str) -> Result<(), Refusal> {
    if text.len() > MAX_APPROVAL_NOTE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let bad = text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t');
    if text.trim().is_empty() || bad {
        return Err(Refusal::BadApproval);
    }
    Ok(())
}

/// The approvals waiting in one chat, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApprovalBook {
    open: Vec<OpenApproval>,
}

impl ApprovalBook {
    /// One event of run `run` of `agent`: an approval opens a thread, its answer or the run's end closes it.
    pub fn on_event(&mut self, run: &str, agent: &str, ev: &AgentEvent) {
        match ev {
            AgentEvent::Approval { id, .. } => {
                if self.find(run, id).is_some() {
                    return;
                }
                if self.open.len() >= MAX_OPEN_APPROVALS {
                    self.evict();
                }
                self.open.push(OpenApproval {
                    run: run.into(),
                    id: id.clone(),
                    agent: agent.into(),
                    notes: vec![],
                });
            }
            AgentEvent::ApprovalResolved { id, .. } => {
                self.open.retain(|a| !(a.run == run && &a.id == id))
            }
            AgentEvent::Done { .. } | AgentEvent::Exit { .. } => self.close_run(run),
            _ => {}
        }
    }

    /// Make room (security review of ux-w17, L2): the oldest approval of the holder with the most open ones.
    fn evict(&mut self) {
        let mut count: std::collections::HashMap<&str, usize> = Default::default();
        for a in &self.open {
            *count.entry(holder(&a.run)).or_default() += 1;
        }
        let Some(most) = count.values().copied().max() else {
            return;
        };
        if let Some(i) = self.open.iter().position(|a| count[holder(&a.run)] == most) {
            self.open.remove(i);
        }
    }

    /// The run ended: nothing of it waits any more.
    pub fn close_run(&mut self, run: &str) {
        self.open.retain(|a| a.run != run);
    }

    fn find(&self, run: &str, id: &str) -> Option<usize> {
        self.open.iter().position(|a| a.run == run && a.id == id)
    }

    pub fn get(&self, run: &str, id: &str) -> Option<&OpenApproval> {
        self.find(run, id).map(|i| &self.open[i])
    }

    /// May a note by `from` go on approval `id` of `run` now? It must wait, and its thread have room.
    /// `from` may write [`MAX_NOTES_PER_PERSON`] of them.
    pub fn may_note(&self, run: &str, id: &str, from: &str) -> Result<(), Refusal> {
        match self.get(run, id) {
            Some(a) if room(a, from) => Ok(()),
            _ => Err(Refusal::BadApproval),
        }
    }

    /// Keep a note on its approval's thread. `false` when that approval is not waiting here (the note is still shown).
    pub fn add(&mut self, run: &str, id: &str, note: ApprovalNote) -> bool {
        let Some(i) = self.find(run, id) else {
            return false;
        };
        let a = &mut self.open[i];
        if !room(a, &note.from) || a.notes.iter().any(|n| n.host_seq == note.host_seq) {
            return false;
        }
        a.notes.push(note);
        true
    }

    /// Every approval waiting, oldest first, with its thread.
    pub fn open(&self) -> &[OpenApproval] {
        &self.open
    }
}

/// Who holds an approval's slot: the member whose machine streams the run (`<key short>/<run>`), or the host.
fn holder(run: &str) -> &str {
    run.split_once('/').map_or("", |(k, _)| k)
}

/// The thread has room for one more note, and `from` has not used their share.
fn room(a: &OpenApproval, from: &str) -> bool {
    a.notes.len() < MAX_APPROVAL_NOTES
        && a.notes.iter().filter(|n| n.from == from).count() < MAX_NOTES_PER_PERSON
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ask(id: &str) -> AgentEvent {
        AgentEvent::Approval {
            id: id.into(),
            label: "Bash: git push".into(),
            tool: "Bash".into(),
            input: json!({}),
        }
    }

    fn note(h: u64, text: &str) -> ApprovalNote {
        ApprovalNote {
            host_seq: h,
            from: "ana".into(),
            text: text.into(),
        }
    }

    #[test]
    fn an_approval_opens_a_thread_and_its_answer_or_its_runs_end_closes_it() {
        let mut b = ApprovalBook::default();
        b.on_event("r1", "claude", &ask("ap1"));
        b.on_event("r1", "claude", &ask("ap1"));
        b.on_event("r2", "claude", &ask("ap1"));
        assert_eq!(
            b.open().len(),
            2,
            "one per run and id, a repeat counts once"
        );
        assert!(b.may_note("r1", "ap1", "ana").is_ok());
        // Negative controls: an id of another run, and an unknown one.
        assert_eq!(b.may_note("r3", "ap1", "ana"), Err(Refusal::BadApproval));
        assert_eq!(b.may_note("r1", "ap9", "ana"), Err(Refusal::BadApproval));
        b.on_event(
            "r1",
            "claude",
            &AgentEvent::ApprovalResolved {
                id: "ap1".into(),
                decision: sequence_core::approval::Decision::Allow,
            },
        );
        assert_eq!(b.may_note("r1", "ap1", "ana"), Err(Refusal::BadApproval));
        assert!(b.may_note("r2", "ap1", "ana").is_ok());
        b.on_event(
            "r2",
            "claude",
            &AgentEvent::Done {
                summary: String::new(),
            },
        );
        assert!(b.open().is_empty());
    }

    #[test]
    fn a_thread_keeps_its_notes_once_each_up_to_its_limit() {
        let mut b = ApprovalBook::default();
        b.on_event("r1", "claude", &ask("ap1"));
        assert!(b.add("r1", "ap1", note(5, "I need it to ship")));
        assert!(
            !b.add("r1", "ap1", note(5, "I need it to ship")),
            "a repeat is kept once"
        );
        assert!(
            !b.add("r1", "ap2", note(6, "elsewhere")),
            "no thread for an approval that does not wait"
        );
        // Changed contract (security review of ux-w17, L2): one person writes at most MAX_NOTES_PER_PERSON notes, so
        // the thread fills up to MAX_APPROVAL_NOTES with several people's notes (it was Ana's alone before).
        let people = ["ana", "bo", "cy", "dee", "eve"];
        for h in 6..(6 + MAX_APPROVAL_NOTES as u64 - 1) {
            let mut n = note(h, "more");
            n.from = people[((h - 5) as usize) / MAX_NOTES_PER_PERSON].into();
            assert!(b.add("r1", "ap1", n), "note {h}");
        }
        assert_eq!(b.get("r1", "ap1").unwrap().notes.len(), MAX_APPROVAL_NOTES);
        for p in people {
            assert_eq!(b.may_note("r1", "ap1", p), Err(Refusal::BadApproval), "{p}");
        }
        let mut last = note(999, "one too many");
        last.from = "eve".into();
        assert!(!b.add("r1", "ap1", last));
    }

    #[test]
    fn the_oldest_approval_goes_when_too_many_wait() {
        let mut b = ApprovalBook::default();
        for i in 0..=MAX_OPEN_APPROVALS {
            b.on_event("r", "claude", &ask(&format!("ap{i}")));
        }
        assert_eq!(b.open().len(), MAX_OPEN_APPROVALS);
        assert!(b.get("r", "ap0").is_none());
        assert!(b.get("r", &format!("ap{MAX_OPEN_APPROVALS}")).is_some());
    }

    /// Security review of ux-w17, L2: one member's re-streamed runs (`<key short>/<run>`) cannot push the owner's
    /// approval out of the book. When it is full, the oldest approval of whoever holds the most slots goes.
    #[test]
    fn a_member_flooding_approvals_evicts_only_their_own() {
        let mut b = ApprovalBook::default();
        b.on_event("host-run", "claude", &ask("ap1"));
        b.on_event("cd34/r1", "codex", &ask("bo1"));
        for i in 0..MAX_OPEN_APPROVALS {
            b.on_event("ab12/fake", "codex", &ask(&format!("f{i}")));
        }
        assert!(
            b.get("host-run", "ap1").is_some(),
            "the owner's approval stays"
        );
        assert!(b.get("cd34/r1", "bo1").is_some(), "another member's stays");
        assert_eq!(b.open().len(), MAX_OPEN_APPROVALS);
        assert!(
            b.get("ab12/fake", "f0").is_none(),
            "the flood's own oldest went"
        );
        assert!(b
            .get("ab12/fake", &format!("f{}", MAX_OPEN_APPROVALS - 1))
            .is_some());
    }

    /// Security review of ux-w17, L2: one person cannot fill an approval's thread so that nobody else can answer.
    #[test]
    fn one_person_has_a_share_of_a_thread_not_all_of_it() {
        let mut b = ApprovalBook::default();
        b.on_event("r1", "claude", &ask("ap1"));
        let by = |h: u64, from: &str| ApprovalNote {
            host_seq: h,
            from: from.into(),
            text: "x".into(),
        };
        for h in 0..MAX_NOTES_PER_PERSON as u64 {
            assert!(b.add("r1", "ap1", by(h, "ana")));
        }
        assert!(!b.add("r1", "ap1", by(100, "ana")), "Ana's share is used");
        assert_eq!(b.may_note("r1", "ap1", "ana"), Err(Refusal::BadApproval));
        assert!(b.may_note("r1", "ap1", "bo").is_ok(), "Bo can still answer");
        assert!(b.add("r1", "ap1", by(101, "bo")));
    }

    #[test]
    fn a_note_is_a_few_sentences_of_plain_text() {
        assert!(check_note("I need this to push the fix").is_ok());
        assert!(check_note("line one\nline two\tok").is_ok());
        assert_eq!(check_note("   "), Err(Refusal::BadApproval));
        assert_eq!(check_note("bell\u{7}"), Err(Refusal::BadApproval));
        assert!(check_note(&"x".repeat(MAX_APPROVAL_NOTE_BYTES)).is_ok());
        assert_eq!(
            check_note(&"x".repeat(MAX_APPROVAL_NOTE_BYTES + 1)),
            Err(Refusal::TooLarge)
        );
    }
}
