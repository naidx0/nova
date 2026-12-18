//! The engine's hold on each in-app merge of a pull request, by its URL and head commit (docs/CORE-API.md, "The PR
//! panel"). The panel only draws what this book says, so closing and reopening the panel, a failed read or a late answer
//! cannot send a second merge or show a state GitHub did not give.
//!
//! Every panel read takes a ticket before it asks GitHub; an answer applies only when no newer read or change has
//! landed, so a slow read for an old head never overwrites a newer one. Each change also raises the book's revision,
//! and every view carries it (`rev`): whichever carrier brings a view (a panel read, the merge reply or an event), the
//! panel keeps the one with the highest revision, so a late answer never draws an older state.
use sequence_core::worktree::MergeMethod;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

/// How long a merge may go without an answer from GitHub before it reads as unknown, to be checked with a refresh.
pub const MERGE_WAIT: Duration = Duration::from_secs(90);

/// Where one head's merge stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// `gh pr merge` is running.
    Merging,
    /// GitHub took the merge and the request waits in its merge queue or for auto-merge.
    Queued,
    Merged,
    Refused(String),
    /// GitHub did not answer within [`MERGE_WAIT`]: a refresh says what became of it.
    Unknown,
}

impl Phase {
    fn word(&self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Merging => "merging",
            Phase::Queued => "queued",
            Phase::Merged => "merged",
            Phase::Refused(_) => "refused",
            Phase::Unknown => "unknown",
        }
    }
}

/// What one successful panel read said about the request: its status and the repository's merge settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub head: String,
    pub base: String,
    /// `PrStatus::mergeability` said ready.
    pub ready: bool,
    pub merged: bool,
    pub fork: bool,
    /// The repository's method for this person (`PrDetail::method`); `None` when GitHub said none.
    pub method: Option<MergeMethod>,
    /// Every method the repository allows, as GitHub reported them.
    pub methods: Vec<MergeMethod>,
    /// The repository deletes a branch once its request merges.
    pub delete_branch: bool,
    /// GitHub reports a merge queue entry or an auto-merge request for it.
    pub queued: bool,
    /// The base branch requires a merge queue: GitHub refuses `--delete-branch` there.
    pub merge_queue: bool,
}

/// What a person asked to merge: the head and base the panel showed, their branch choice, and the repository default
/// that choice was seeded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub head: String,
    pub base: String,
    /// The method the person's confirmation named.
    pub method: MergeMethod,
    pub delete_branch: bool,
    pub delete_branch_default: bool,
}

/// A merge the book started: its attempt, the allowed method the person chose, and whether gh is to delete the
/// branch (only when the repository neither deletes merged branches itself nor requires a merge queue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub attempt: u64,
    pub method: MergeMethod,
    pub delete_branch: bool,
}

/// Why a merge did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotStarted {
    /// This head is already merging, queued, merged, unknown or refused since its last good read, or its gh process
    /// is still running: nothing more goes to GitHub.
    Already,
    /// The book refused it before GitHub was asked.
    Refused,
}

#[derive(Debug, Clone)]
struct Entry {
    phase: Phase,
    /// The ticket of its last change: only a read that started later may move it on.
    at: u64,
    /// The ticket of the merge that set it, so only that merge's answer lands.
    attempt: u64,
    /// That merge's gh process has not ended: whatever the panel shows, the head starts nothing new.
    alive: bool,
}

#[derive(Debug, Default)]
struct Pr {
    /// The newest successful read and its ticket.
    seen: Option<(u64, Seen)>,
    /// The ticket of the newest failed read.
    failed: u64,
    heads: HashMap<String, Entry>,
}

/// Every request's merge, by URL then head.
#[derive(Debug)]
pub struct Book {
    next: u64,
    prs: HashMap<String, Pr>,
    pub wait: Duration,
}

impl Default for Book {
    fn default() -> Self {
        // Revisions start at the clock's microseconds, so a restarted engine's views outrank any an open panel kept
        // from the one before (far more microseconds pass than changes are made).
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64);
        Self {
            next: now,
            prs: HashMap::new(),
            wait: MERGE_WAIT,
        }
    }
}

fn sha(head: &str) -> bool {
    head.len() == 40 && head.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Book {
    /// A ticket for a read about to ask GitHub, or for a change.
    pub fn ticket(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// A panel read that asked GitHub under `ticket` answered: `Some(seen)` when both the status and the details
    /// came back, `None` when either failed. An answer older than the newest one applied is dropped.
    pub fn read(&mut self, url: &str, ticket: u64, seen: Option<Seen>) {
        self.next += 1;
        let pr = self.prs.entry(url.to_owned()).or_default();
        let newest = pr.seen.as_ref().map_or(0, |(t, _)| *t).max(pr.failed);
        if ticket < newest {
            return;
        }
        let Some(seen) = seen else {
            pr.failed = ticket;
            return;
        };
        // A new head starts over: an old head's refusal or queue never comes back. Its running merge still answers.
        pr.heads.retain(|h, e| *h == seen.head || e.alive);
        if let Some(e) = pr.heads.get_mut(&seen.head) {
            let later = e.at < ticket;
            let next = match &e.phase {
                _ if seen.merged => Phase::Merged,
                Phase::Merging | Phase::Merged => e.phase.clone(),
                _ if seen.queued => Phase::Queued,
                // A merge past its wait whose gh still runs stays unknown: an open read does not free it.
                _ if e.alive => e.phase.clone(),
                // Ejected from the queue, a refusal or an unknown answer: GitHub's read settles it.
                _ if later => Phase::Idle,
                _ => e.phase.clone(),
            };
            e.phase = next;
            if later {
                e.at = ticket;
            }
        } else if seen.merged || seen.queued {
            let phase = if seen.merged {
                Phase::Merged
            } else {
                Phase::Queued
            };
            pr.heads.insert(
                seen.head.clone(),
                Entry {
                    phase,
                    at: ticket,
                    attempt: 0,
                    alive: false,
                },
            );
        }
        pr.seen = Some((ticket, seen));
    }

    /// Start a merge of `url` at `ask.head`: the attempt's ticket and the method the repository merges by, or why it
    /// did not start. The merge goes only when the newest read succeeded and said this exact head and base are ready,
    /// and the branch choice was made against the repository's current default.
    pub fn start(&mut self, url: &str, ask: &Ask) -> Result<Started, NotStarted> {
        let ticket = self.ticket();
        let pr = self.prs.entry(url.to_owned()).or_default();
        if let Some(e) = pr.heads.get(&ask.head) {
            // A refusal stands until a good read of this head clears it (`read`), so a retry needs one first.
            if e.alive || e.phase != Phase::Idle {
                return Err(NotStarted::Already);
            }
        }
        let why = match &pr.seen {
            _ if !sha(&ask.head) => Some("This pull request has no head commit to merge."),
            None => Some("Refresh the pull request before merging."),
            Some((t, _)) if pr.failed > *t => {
                Some("The last read of this pull request failed. Refresh it first.")
            }
            Some((_, s)) if s.head != ask.head || s.base != ask.base => {
                Some("The pull request changed. Refresh and review it again.")
            }
            Some((_, s)) if s.fork => Some("A pull request from a fork merges on GitHub."),
            Some((_, s)) if s.merged || s.queued => Some("GitHub is already merging it."),
            Some((_, s)) if !s.ready => Some("The pull request is not ready to merge."),
            // Fail closed: no method is guessed, and none the repository does not allow is sent.
            Some((_, s)) if s.method.is_none() || s.methods.is_empty() => {
                Some("GitHub did not say how this repository merges. Merge it on GitHub.")
            }
            Some((_, s)) if !s.methods.contains(&ask.method) => {
                Some("The repository does not allow this merge method.")
            }
            Some((_, s)) if s.delete_branch != ask.delete_branch_default => {
                Some("The repository's branch setting changed. Review the merge again.")
            }
            Some(_) => None,
        };
        let phase = match why {
            Some(why) => Phase::Refused(why.into()),
            None => Phase::Merging,
        };
        pr.heads.insert(
            ask.head.clone(),
            Entry {
                phase,
                at: ticket,
                attempt: ticket,
                alive: why.is_none(),
            },
        );
        match (why, &pr.seen) {
            (None, Some((_, s))) => Ok(Started {
                attempt: ticket,
                method: ask.method,
                delete_branch: ask.delete_branch && !s.delete_branch && !s.merge_queue,
            }),
            _ => Err(NotStarted::Refused),
        }
    }

    /// GitHub did not answer merge `attempt` in time.
    pub fn timed_out(&mut self, url: &str, head: &str, attempt: u64) {
        self.next += 1;
        if let Some(e) = self.entry(url, head, attempt) {
            if e.phase == Phase::Merging {
                e.phase = Phase::Unknown;
            }
        }
    }

    /// GitHub answered merge `attempt`: it took the merge, and the read after it found the request merged
    /// (`Some(true)`), still open in a queue (`Some(false)`) or could not tell (`None`); or it refused with a reason.
    /// Only that attempt's own head moves; an answer after a read settled it is dropped.
    pub fn finish(
        &mut self,
        url: &str,
        head: &str,
        attempt: u64,
        answer: Result<Option<bool>, String>,
    ) {
        let ticket = self.ticket();
        if let Some(e) = self.entry(url, head, attempt) {
            e.alive = false;
            if matches!(e.phase, Phase::Merging | Phase::Unknown) {
                e.phase = match answer {
                    Ok(Some(true)) => Phase::Merged,
                    Ok(Some(false)) => Phase::Queued,
                    Ok(None) => Phase::Unknown,
                    Err(why) => Phase::Refused(why),
                };
                e.at = ticket;
            }
        }
    }

    fn entry(&mut self, url: &str, head: &str, attempt: u64) -> Option<&mut Entry> {
        self.prs
            .get_mut(url)?
            .heads
            .get_mut(head)
            .filter(|e| e.attempt == attempt)
    }

    /// What the panel draws for `url` at `head` (the newest read's head when `None`): `{state, reason?, url, head,
    /// can_merge, method, methods, delete_branch, merge_queue, rev}`. `can_merge` only when the book would start a
    /// merge now; `method` is the repository default and `methods` every method it allows, any of which may be asked.
    pub fn view(&self, url: &str, head: Option<&str>) -> Value {
        let pr = self.prs.get(url);
        let seen = pr.and_then(|p| p.seen.as_ref());
        let head = head.or(seen.map(|(_, s)| s.head.as_str())).unwrap_or("");
        let entry = pr.and_then(|p| p.heads.get(head));
        let phase = entry.map_or(Phase::Idle, |e| e.phase.clone());
        let fresh = seen
            .filter(|(t, s)| pr.is_some_and(|p| p.failed < *t) && s.head == head)
            .map(|(_, s)| s);
        let can = phase == Phase::Idle
            && !entry.is_some_and(|e| e.alive)
            && sha(head)
            && fresh.is_some_and(|s| {
                s.ready
                    && !s.fork
                    && !s.merged
                    && !s.queued
                    && s.method.is_some_and(|m| s.methods.contains(&m))
            });
        let mut v = json!({
            "state": phase.word(),
            "url": url,
            "head": head,
            "can_merge": can,
            "method": seen.and_then(|(_, s)| s.method),
            "methods": seen.map_or(&[][..], |(_, s)| &s.methods[..]),
            "delete_branch": seen.is_some_and(|(_, s)| s.delete_branch),
            "merge_queue": seen.is_some_and(|(_, s)| s.merge_queue),
            "rev": self.next,
        });
        if let Phase::Refused(why) = phase {
            v["reason"] = json!(why);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/shop/pull/9";
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn seen(head: &str) -> Seen {
        Seen {
            head: head.into(),
            base: "main".into(),
            ready: true,
            merged: false,
            fork: false,
            method: Some(MergeMethod::Squash),
            methods: vec![MergeMethod::Squash],
            delete_branch: false,
            queued: false,
            merge_queue: false,
        }
    }

    /// GitHub did not say how the repository merges, or does not allow the method asked: nothing is merged, and the
    /// panel is offered no merge and no method.
    #[test]
    fn a_merge_by_a_method_the_repository_does_not_allow_never_starts() {
        let mut b = Book::default();
        let unknown = Seen {
            method: None,
            methods: vec![],
            ..seen(A)
        };
        read(&mut b, Some(unknown));
        let v = b.view(URL, Some(A));
        assert_eq!(
            (v["can_merge"].clone(), v["method"].clone()),
            (json!(false), Value::Null)
        );
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Refused));
        assert!(b.view(URL, Some(A))["reason"]
            .as_str()
            .unwrap()
            .contains("did not say"));
        let mut b = Book::default();
        let merges_only = Seen {
            method: Some(MergeMethod::Merge),
            methods: vec![MergeMethod::Merge],
            ..seen(A)
        };
        read(&mut b, Some(merges_only));
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Refused));
        assert!(b.view(URL, Some(A))["reason"]
            .as_str()
            .unwrap()
            .contains("does not allow"));
    }

    /// A late panel read re-enabled Merge after the engine started one, and a late merge reply hid a refusal: every
    /// view carries a revision that only increases with each change, so the panel keeps the newest it has seen.
    #[test]
    fn every_change_gives_its_view_a_higher_revision() {
        let mut b = Book::default();
        let rev = |b: &Book| b.view(URL, Some(A))["rev"].as_u64().unwrap();
        read(&mut b, Some(seen(A)));
        let idle = rev(&b);
        assert_eq!(rev(&b), idle, "a view alone changes nothing");
        let go = b.start(URL, &ask(A)).unwrap();
        let merging = rev(&b);
        b.timed_out(URL, A, go.attempt);
        let unknown = rev(&b);
        b.finish(URL, A, go.attempt, Err("Required status check".into()));
        let refused = rev(&b);
        let t = b.ticket();
        b.read(URL, t, Some(seen(A)));
        let cleared = rev(&b);
        assert!(
            idle < merging && merging < unknown && unknown < refused && refused < cleared,
            "{idle} {merging} {unknown} {refused} {cleared}"
        );
    }

    /// A restarted engine can have a lower clock. Only revisions within the same boot are comparable.
    #[test]
    fn a_new_book_has_a_fresh_boot_id_and_restarts_its_counter() {
        let mut old = Book::default();
        let initial = old.view(URL, Some(A));
        read(&mut old, Some(seen(A)));
        old.start(URL, &ask(A)).unwrap();
        let merging = old.view(URL, Some(A));
        let new = Book::default().view(URL, Some(A));
        assert!(!initial["boot_id"].as_str().unwrap().is_empty());
        assert_eq!(initial["boot_id"], merging["boot_id"]);
        assert_ne!(new["boot_id"], merging["boot_id"]);
        assert_eq!(new["rev"], 0);
        assert!(merging["rev"].as_u64().unwrap() > 0);
    }

    /// The confirmation offered only the repository default: any method the repository allows merges, and the view
    /// lists them in GitHub's order; a method it does not allow is refused.
    #[test]
    fn any_method_the_repository_allows_merges_and_no_other() {
        let both = || Seen {
            methods: vec![MergeMethod::Squash, MergeMethod::Rebase],
            ..seen(A)
        };
        let mut b = Book::default();
        read(&mut b, Some(both()));
        let v = b.view(URL, Some(A));
        assert_eq!(
            (v["method"].clone(), v["methods"].clone()),
            (json!("squash"), json!(["squash", "rebase"]))
        );
        let rebase = Ask {
            method: MergeMethod::Rebase,
            ..ask(A)
        };
        assert_eq!(b.start(URL, &rebase).unwrap().method, MergeMethod::Rebase);
        let mut b = Book::default();
        read(&mut b, Some(both()));
        let merge = Ask {
            method: MergeMethod::Merge,
            ..ask(A)
        };
        assert_eq!(b.start(URL, &merge), Err(NotStarted::Refused));
        assert!(b.view(URL, Some(A))["reason"]
            .as_str()
            .unwrap()
            .contains("does not allow"));
    }

    fn ask(head: &str) -> Ask {
        Ask {
            head: head.into(),
            base: "main".into(),
            method: MergeMethod::Squash,
            delete_branch: true,
            delete_branch_default: false,
        }
    }

    fn read(b: &mut Book, s: Option<Seen>) {
        let t = b.ticket();
        b.read(URL, t, s);
    }

    fn state(b: &Book, head: &str) -> String {
        b.view(URL, Some(head))["state"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// A merge GitHub did not answer within the wait reads unknown, but its gh process may still land it: the head
    /// stays held through a good read that says open and ready, and starts nothing, until that process ends.
    #[test]
    fn a_merge_past_its_wait_holds_its_head_until_its_process_ends() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let first = b.start(URL, &ask(A)).unwrap();
        b.timed_out(URL, A, first.attempt);
        read(&mut b, Some(seen(A)));
        assert_eq!(state(&b, A), "unknown");
        assert_eq!(b.view(URL, Some(A))["can_merge"], false);
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Already));
        // The process ends with GitHub's refusal: that is its answer, and a later good read frees the head.
        b.finish(
            URL,
            A,
            first.attempt,
            Err("Head branch was modified.".into()),
        );
        assert_eq!(state(&b, A), "refused");
        read(&mut b, Some(seen(A)));
        assert_eq!(b.view(URL, Some(A))["can_merge"], true);
        assert!(b.start(URL, &ask(A)).is_ok());
    }

    /// A refused head retried at once, with no read in between: it needs a new good read of that head first.
    #[test]
    fn a_refused_head_needs_a_new_good_read_before_it_merges_again() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let first = b.start(URL, &ask(A)).unwrap();
        b.finish(URL, A, first.attempt, Err("Required status check".into()));
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Already));
        assert_eq!(b.view(URL, Some(A))["reason"], "Required status check");
        read(&mut b, None);
        assert_eq!(
            b.start(URL, &ask(A)),
            Err(NotStarted::Already),
            "a failed read is not one"
        );
        read(&mut b, Some(seen(A)));
        assert!(b.start(URL, &ask(A)).is_ok());
    }

    /// GitHub refuses `--delete-branch` under a required merge queue, and a repository that deletes merged branches
    /// does it itself: the merge asks for deletion only when neither holds.
    #[test]
    fn deletion_is_asked_only_when_the_repository_leaves_it_to_the_person() {
        let cases = [
            (false, false, true, true),
            (true, false, true, false),
            (false, true, true, false),
            (true, true, true, false),
            (false, false, false, false),
        ];
        for (queue, auto, want, sent) in cases {
            let mut b = Book::default();
            read(
                &mut b,
                Some(Seen {
                    merge_queue: queue,
                    delete_branch: auto,
                    ..seen(A)
                }),
            );
            let go = b
                .start(
                    URL,
                    &Ask {
                        delete_branch: want,
                        delete_branch_default: auto,
                        ..ask(A)
                    },
                )
                .unwrap();
            assert_eq!(
                go.delete_branch, sent,
                "queue {queue}, auto {auto}, want {want}"
            );
            assert_eq!(b.view(URL, Some(A))["merge_queue"], queue);
        }
    }

    /// Closing and reopening the panel sent a second merge for the same head: the book starts one merge per head,
    /// and every later ask while it runs, queues or landed starts nothing.
    #[test]
    fn a_second_ask_for_a_running_or_queued_head_starts_nothing() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let go = b.start(URL, &ask(A)).unwrap();
        let attempt = go.attempt;
        assert_eq!(go.method, MergeMethod::Squash);
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Already));
        assert_eq!(state(&b, A), "merging");
        b.finish(URL, A, attempt, Ok(Some(false)));
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Already));
        assert_eq!(state(&b, A), "queued");
    }

    /// A stale branch choice was sent after the repository's default changed: the ask names the default it was seeded
    /// from, and a read that changed it refuses the merge.
    #[test]
    fn a_branch_choice_made_against_an_old_default_is_refused() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        read(
            &mut b,
            Some(Seen {
                delete_branch: true,
                ..seen(A)
            }),
        );
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Refused));
        let v = b.view(URL, Some(A));
        assert_eq!(v["state"], "refused");
        assert!(
            v["reason"].as_str().unwrap().contains("branch setting"),
            "{v}"
        );
        assert_eq!(v["delete_branch"], true);
    }

    /// Merge was offered again after queueing when a read failed or readiness flipped: a queued head stays queued
    /// through failed reads and a read that is no longer ready, and is never offered.
    #[test]
    fn a_queued_head_stays_queued_through_failed_reads_and_readiness_flips() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let attempt = b.start(URL, &ask(A)).unwrap().attempt;
        b.finish(URL, A, attempt, Ok(Some(false)));
        read(&mut b, None);
        assert_eq!(state(&b, A), "queued");
        assert_eq!(b.view(URL, None)["can_merge"], false);
        read(
            &mut b,
            Some(Seen {
                ready: false,
                queued: true,
                ..seen(A)
            }),
        );
        read(&mut b, None);
        assert_eq!(state(&b, A), "queued");
        assert_eq!(b.view(URL, Some(A))["can_merge"], false);
        // GitHub took it out of the queue: a later good read says so, and only then is Merge offered again.
        read(&mut b, Some(seen(A)));
        assert_eq!(state(&b, A), "idle");
        assert_eq!(b.view(URL, Some(A))["can_merge"], true);
    }

    /// A late answer for head A overwrote head B's state: a read that started before a newer one lands nothing, and
    /// a merge's answer moves only its own head.
    #[test]
    fn a_late_answer_never_overwrites_a_newer_head() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let attempt = b.start(URL, &ask(A)).unwrap().attempt;
        let slow = b.ticket();
        read(&mut b, Some(seen(B)));
        b.read(URL, slow, Some(seen(A)));
        assert_eq!(
            b.view(URL, None)["head"],
            B,
            "the slow read for A came back after B's"
        );
        b.finish(URL, A, attempt, Err("Head branch was modified.".into()));
        assert_eq!(state(&b, B), "idle");
        assert_eq!(b.view(URL, None)["can_merge"], true);
        // A late failure cannot take the newer good read away either.
        let slow = b.ticket();
        read(&mut b, Some(seen(B)));
        b.read(URL, slow, None);
        assert_eq!(b.view(URL, None)["can_merge"], true);
    }

    /// A sustained details outage showed "Merging" forever: no answer in time reads as unknown, which offers nothing
    /// until a good read settles it, and failed reads leave it unknown.
    #[test]
    fn a_merge_without_an_answer_becomes_unknown_until_a_read_settles_it() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let attempt = b.start(URL, &ask(A)).unwrap().attempt;
        b.timed_out(URL, A, attempt);
        read(&mut b, None);
        read(&mut b, None);
        assert_eq!(state(&b, A), "unknown");
        assert_eq!(b.view(URL, None)["can_merge"], false);
        assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Already));
        read(
            &mut b,
            Some(Seen {
                merged: true,
                ..seen(A)
            }),
        );
        assert_eq!(state(&b, A), "merged");
        // GitHub's own late answer cannot undo what the read found.
        b.finish(URL, A, attempt, Err("timed out".into()));
        assert_eq!(state(&b, A), "merged");
    }

    /// Old refusals resurfaced: a refusal clears on the next good read of its head, and a head that comes back after
    /// another starts clean.
    #[test]
    fn a_refusal_clears_on_the_next_good_read_and_never_returns() {
        let mut b = Book::default();
        read(&mut b, Some(seen(A)));
        let attempt = b.start(URL, &ask(A)).unwrap().attempt;
        b.finish(
            URL,
            A,
            attempt,
            Err("Required status check \"build\" is expected.".into()),
        );
        assert_eq!(state(&b, A), "refused");
        read(&mut b, None);
        assert_eq!(state(&b, A), "refused", "a failed read clears nothing");
        read(&mut b, Some(seen(A)));
        assert_eq!(state(&b, A), "idle");
        b.start(
            URL,
            &Ask {
                base: "dev".into(),
                ..ask(A)
            },
        )
        .unwrap_err();
        read(&mut b, Some(seen(B)));
        read(&mut b, Some(seen(A)));
        assert_eq!(state(&b, A), "idle");
    }

    /// A moved head, a fork, a missing head commit, a request that is not ready, or a failed newest read start no
    /// merge.
    #[test]
    fn only_a_fresh_ready_read_of_this_exact_head_starts_a_merge() {
        let mut b = Book::default();
        assert_eq!(
            b.start(URL, &ask(A)),
            Err(NotStarted::Refused),
            "never read"
        );
        read(&mut b, Some(seen(A)));
        assert_eq!(
            b.start(URL, &ask(B)),
            Err(NotStarted::Refused),
            "moved head"
        );
        assert_eq!(
            b.start(URL, &ask("")),
            Err(NotStarted::Refused),
            "no head commit"
        );
        for s in [
            Seen {
                fork: true,
                ..seen(A)
            },
            Seen {
                ready: false,
                ..seen(A)
            },
        ] {
            read(&mut b, Some(s));
            assert_eq!(b.view(URL, None)["can_merge"], false);
            assert_eq!(b.start(URL, &ask(A)), Err(NotStarted::Refused));
        }
        read(&mut b, Some(seen(A)));
        read(&mut b, None);
        assert_eq!(b.view(URL, None)["can_merge"], false);
        assert_eq!(
            b.start(URL, &ask(A)),
            Err(NotStarted::Refused),
            "the newest read failed"
        );
        read(&mut b, Some(seen(A)));
        assert!(b.start(URL, &ask(A)).is_ok());
    }
}
