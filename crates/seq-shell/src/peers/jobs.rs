//! Durable worktree requests. The sender retries until a terminal receipt. A worker keeps
//! sending that receipt until acknowledged, and never re-enters a claimed job on restart.
use super::machine::{Machine, R};
use seq_peer::env::{transport_rung, CapabilityCard, JobPacket, TransportRung};
use seq_peer::id::{sha256_hex, KeyId};
use seq_peer::transport::{Received, Route, Rung, Transport};
use sequence_core::{
    jobs::{Check, History, Job, Review, State},
    process::{hide_console, run_bounded},
    worktree,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

pub(super) const CHANNEL: &str = "jobs-v2";
const RETRY: i64 = 15_000;

type WorkerEvent = (State, Option<Check>);

const JOBS_SHOWN: usize = 100;

/// One job as the Machines page lists it.
#[derive(Debug, Serialize)]
pub struct JobRow {
    pub id: String,
    /// The other computer's key.
    pub peer: String,
    /// Whether this computer asked for it.
    pub sent: bool,
    pub state: State,
    pub check: Option<Check>,
    pub revision: String,
}

#[derive(Default)]
pub(super) struct Jobs {
    pub(super) channel: Option<Box<dyn Transport>>,
    due: BTreeMap<String, i64>,
    worker: Option<(String, Receiver<WorkerEvent>)>,
}
impl Jobs {
    pub(super) fn deadline(&self) -> Option<i64> {
        self.due.values().min().copied()
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u64,
    from: KeyId,
    to: KeyId,
    job: Job,
    history: History,
    cancel: bool,
    acked: bool,
    #[serde(default)]
    check: Option<Check>,
}

#[derive(Serialize, Deserialize)]
struct Message {
    id: String,
    job: Job,
    body: Body,
}
#[derive(Serialize, Deserialize)]
enum Body {
    Request { cancel: bool },
    Receipt(History),
    Checked(History, Check),
    Ack(History),
}

fn job_id(from: KeyId, to: KeyId, key: &str) -> String {
    sha256_hex(&[b"nova-worktree-v2", &from.0, &to.0, key.as_bytes()])
}

fn repo_id(path: &Path) -> String {
    sha256_hex(&[b"nova-work-folder", path.as_os_str().as_encoded_bytes()])
}

fn run_check(dir: &Path, argv: &[String], timeout: Duration) -> Check {
    let mut cmd = Command::new(&argv[0]);
    hide_console(&mut cmd);
    cmd.current_dir(dir).args(&argv[1..]).env_clear();
    // Keep tool lookup and platform basics, excluding inherited credentials and Git overrides.
    for name in [
        "PATH",
        "HOME",
        "USERPROFILE",
        "SystemRoot",
        "TEMP",
        "TMP",
        "TMPDIR",
        "SEQUENCE_DEBUG_PROFILE",
        "SEQUENCE_DATA",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    match run_bounded(cmd, timeout, 64 * 1024) {
        Err(_) => Check::StartFailed,
        Ok(o) if o.timed_out => Check::TimedOut,
        Ok(o) if o.truncated => Check::OutputLimit,
        Ok(o) => o.code.map(Check::Exit).unwrap_or(Check::Interrupted),
    }
}

impl Machine {
    #[cfg(feature = "testing")]
    pub fn received_job(&self, from: KeyId, key: &str) -> R<Option<(String, bool)>> {
        let id = job_id(from, self.key(), key);
        Ok(self.db.job::<Record>(&id)?.map(|r| (id, r.acked)))
    }

    pub(super) fn path_to(&self, key: KeyId) -> Option<Rung> {
        self.net
            .peers()
            .into_iter()
            .find(|p| p.key == key && p.connections > 0)
            .map(|p| {
                p.rung
                    .unwrap_or(if p.direct { Rung::Direct } else { Rung::Relay })
            })
    }

    pub(super) fn capabilities(&self, from: KeyId, thin: bool) -> CapabilityCard {
        let path = self.path_to(from);
        let installed_clis = self
            .dev
            .agents
            .iter()
            .map(|(_, _, provider)| provider.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        CapabilityCard {
            device_id: self.key(),
            os: std::env::consts::OS.into(),
            installed_clis,
            shared_repos: self
                .work_folder()
                .map(|p| repo_id(&p))
                .into_iter()
                .collect(),
            online_state: if path.is_some() { "online" } else { "offline" }.into(),
            transport_rung: transport_rung(path, thin),
        }
    }

    fn record(&self, id: &str) -> R<Record> {
        self.db.job(id)?.ok_or_else(|| "Unknown job".into())
    }

    fn save_record(&mut self, id: &str, r: &mut Record) -> R<()> {
        let active = if self.key() == r.from {
            !r.history.state().terminal()
        } else {
            !r.acked
        };
        r.version += 1;
        self.db.save_job(id, r.version, active, r)?;
        if active {
            self.jobs.due.insert(id.into(), 0);
        } else {
            self.jobs.due.remove(id);
        }
        Ok(())
    }

    pub(super) fn restore_jobs(&mut self) -> R<()> {
        for id in self.db.active_jobs()? {
            let mut r = self.record(&id)?;
            if r.to == self.key() && matches!(r.history.state(), State::Running | State::Verifying)
            {
                r.history.recover();
                self.save_record(&id, &mut r)?;
            } else if r.from == self.key() || r.to == self.key() {
                self.jobs.due.insert(id, 0);
            }
        }
        Ok(())
    }

    pub fn dispatch_job(&mut self, to: KeyId, job: Job) -> R<String> {
        if !self.answering_keys().contains(&to) || !job.valid() {
            return Err("Invalid job or unlinked target".into());
        }
        let id = job_id(self.key(), to, &job.idempotency_key);
        if let Some(r) = self.db.job::<Record>(&id)? {
            if r.job != job {
                return Err("Idempotency key already used".into());
            }
            return Ok(id);
        }
        self.save_record(
            &id,
            &mut Record {
                version: 0,
                from: self.key(),
                to,
                job,
                history: History::default(),
                cancel: false,
                acked: false,
                check: None,
            },
        )?;
        Ok(id)
    }

    pub fn cancel_job(&mut self, id: &str) -> R<()> {
        let mut r = self.record(id)?;
        if self.key() != r.from || !matches!(r.history.state(), State::Queued | State::Dispatched) {
            return Err("Job cannot be cancelled".into());
        }
        r.cancel = true;
        self.save_record(id, &mut r)
    }

    /// The newest jobs this computer sent or took, newest first.
    pub fn jobs_list(&self) -> R<Vec<JobRow>> {
        let me = self.key();
        Ok(self
            .db
            .jobs::<Record>(JOBS_SHOWN)?
            .into_iter()
            .map(|(id, r)| JobRow {
                sent: r.from == me,
                peer: if r.from == me { r.to } else { r.from }.to_hex(),
                state: r.history.state(),
                check: r.check,
                revision: r.job.revision,
                id,
            })
            .collect())
    }

    pub fn job_events(&self, id: &str, after: usize) -> R<Vec<State>> {
        self.record(id)?
            .history
            .after(after)
            .map(<[State]>::to_vec)
            .ok_or_else(|| "Invalid job cursor".into())
    }

    pub fn job_review(&self, id: &str) -> R<Review> {
        let r = self.record(id)?;
        Ok(Review::of(
            &r.history,
            &format!("seq/{}", &id[..40]),
            &r.job,
            r.check,
        ))
    }

    pub(super) fn job_party(&self, id: &str, from: KeyId) -> R<()> {
        let r = self.record(id)?;
        if r.from == from && r.to == self.key() {
            Ok(())
        } else {
            Err("Unknown job".into())
        }
    }

    fn send_job(&mut self, to: KeyId, id: &str, job: &Job, body: Body) -> R<()> {
        let msg = Message {
            id: id.into(),
            job: job.clone(),
            body,
        };
        let bytes = crate::json_to_vec(&msg).map_err(|e| e.to_string())?;
        let signed = JobPacket::sign(&self.id, to, &bytes).ok_or("Job too large")?;
        let thin = matches!(self.social.form_of(&to), Some("phone" | "tablet"));
        let link = self.path_to(to);
        let path = transport_rung(link, thin);
        // Iroh selects the active path. For a thin endpoint with only a desktop
        // path, prefer its sealed mailbox when available.
        let prefer_mail = thin
            && link.is_some_and(Rung::direct)
            && self.mail.addrs.contains_key(&to)
            && self.mail.net.is_some();
        if let Some(chan) = self.jobs.channel.as_mut().filter(|_| !prefer_mail) {
            let sent = chan.send(&Route::Peer(to), signed.clone()).is_ok();
            if sent && path != TransportRung::Mailbox {
                return Ok(());
            }
        }
        if let (Some(url), Some(net)) = (self.mail.addrs.get(&to), &mut self.mail.net) {
            if let Some(drop) =
                seq_peer::mailbox::seal_drop(&self.id, &to, &signed, super::commands::now_ms())
            {
                net.drop_to(url, to, drop);
            }
        }
        Ok(())
    }

    pub(super) fn receive_job(&mut self, from: KeyId, bytes: &[u8]) -> R<()> {
        if !self.answering_keys().contains(&from) {
            return Ok(());
        }
        let Some(data) = JobPacket::open(bytes, from, self.key()) else {
            return Ok(());
        };
        let Ok(Message { id, job, body }) = crate::json_from_slice(data) else {
            return Ok(());
        };
        if !job.valid() {
            return Ok(());
        }
        let old = self.db.job::<Record>(&id)?;
        if old.as_ref().is_some_and(|r| r.job != job) {
            return Ok(());
        }
        let check = match &body {
            Body::Checked(_, result) => Some(*result),
            _ => None,
        };
        match body {
            Body::Request { cancel } if id == job_id(from, self.key(), &job.idempotency_key) => {
                let mut r = old.unwrap_or_else(|| Record {
                    version: 0,
                    from,
                    to: self.key(),
                    job,
                    history: History::default(),
                    cancel: false,
                    acked: false,
                    check: None,
                });
                r.history.advance(State::Dispatched);
                let cancelled = cancel && r.history.advance(State::Cancelled);
                if r.version == 0 || cancelled {
                    self.save_record(&id, &mut r)?;
                }
                if !r.acked {
                    self.jobs.due.insert(id, 0);
                }
            }
            Body::Receipt(history) | Body::Checked(history, _)
                if id == job_id(self.key(), from, &job.idempotency_key) =>
            {
                let Some(mut r) = old else { return Ok(()) };
                if let Some(result) = check {
                    if job.check_argv.is_empty()
                        || result.state() != history.state()
                        || !history.events().contains(&State::Verifying)
                    {
                        return Ok(());
                    }
                } else if !job.check_argv.is_empty() && history.state() == State::Completed {
                    return Ok(());
                }
                if r.history.merge(&history) {
                    r.check = check;
                    self.save_record(&id, &mut r)?;
                }
                if r.history.state().terminal() {
                    self.send_job(from, &id, &job, Body::Ack(r.history))?;
                }
            }
            Body::Ack(history) if id == job_id(from, self.key(), &job.idempotency_key) => {
                if let Some(mut r) = old {
                    if !r.acked && r.history.state().terminal() && r.history == history {
                        r.acked = true;
                        self.save_record(&id, &mut r)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn claim_job(&mut self, id: &str, r: &mut Record, now: i64) -> R<()> {
        let folder = self
            .work_folder()
            .filter(|p| repo_id(p) == r.job.repo && self.work_folder_refusal(Some(p)).is_none());
        let Some(repo) =
            folder.filter(|_| now < r.job.expires_ms && !self.dir.as_os_str().is_empty())
        else {
            r.history.advance(State::Blocked);
            return self.save_record(id, r);
        };
        if !r.history.advance(State::Running) {
            return Ok(());
        }
        self.save_record(id, r)?;
        let (tx, rx) = mpsc::channel();
        let data = self.dir.clone();
        let revision = r.job.revision.clone();
        let argv = r.job.check_argv.clone();
        let thread = id[..40].to_owned();
        let started = std::thread::Builder::new()
            .name("peer-worktree".into())
            .spawn(move || {
                let verified = worktree::prepare_remote(&data, &repo, &thread, &revision)
                    .ok()
                    .filter(|wt| {
                        tx.send((State::Verifying, None)).is_ok()
                            && worktree::verify_revision(wt, &revision)
                    });
                let result = match verified {
                    None => (State::Failed, None),
                    Some(_) if argv.is_empty() => (State::Completed, None),
                    Some(wt) => {
                        let check = run_check(&wt.path, &argv, Duration::from_secs(120));
                        (check.state(), Some(check))
                    }
                };
                let _ = tx.send(result);
            });
        if started.is_ok() {
            self.jobs.worker = Some((id.into(), rx));
        } else {
            r.history.advance(State::Failed);
            self.save_record(id, r)?;
        }
        Ok(())
    }

    pub(super) fn pump_jobs(&mut self, now: i64) -> R<()> {
        let circle = self.answering_keys();
        while let Some(packet) = self.jobs.channel.as_mut().and_then(|c| c.try_recv()) {
            if let Received::Frame { from, bytes } = packet {
                self.receive_job(from, &bytes)?;
            }
        }
        let due: Vec<_> = self
            .jobs
            .due
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            let mut r = self.record(&id)?;
            let sending = r.from == self.key();
            let other = if sending { r.to } else { r.from };
            let linked = circle.contains(&other);
            if !sending {
                if r.history.state() == State::Dispatched && linked {
                    if self.jobs.worker.is_some() {
                        self.jobs.due.insert(id, now + 250);
                        continue;
                    }
                    self.claim_job(&id, &mut r, now)?;
                }
                let claimed =
                    r.history.state() == State::Running && self.jobs.due.get(&id) == Some(&0);
                if let Some((running, rx)) = &self.jobs.worker {
                    if *running == id {
                        let next = match rx.try_recv() {
                            Ok(s) => Some(s),
                            Err(TryRecvError::Disconnected) => Some((State::Blocked, None)),
                            Err(TryRecvError::Empty) => None,
                        };
                        if let Some((next, check)) = next {
                            if r.history.advance(next) {
                                r.check = check;
                                self.save_record(&id, &mut r)?;
                            }
                            if next.terminal() {
                                self.jobs.worker = None;
                            }
                        } else if !claimed {
                            self.jobs.due.insert(id, now + 100);
                            continue;
                        }
                    }
                }
            } else if r.history.advance(State::Dispatched) {
                self.save_record(&id, &mut r)?;
            }
            let busy = !sending && !r.history.state().terminal();
            self.jobs
                .due
                .insert(id.clone(), now + if busy && linked { 100 } else { RETRY });
            if linked {
                let body = if sending {
                    Body::Request { cancel: r.cancel }
                } else {
                    match r.check {
                        Some(check) => Body::Checked(r.history, check),
                        None => Body::Receipt(r.history),
                    }
                };
                self.send_job(other, &id, &r.job, body)?;
            }
        }
        Ok(())
    }
}

impl crate::Api {
    /// Refresh while connected. An offline device keeps its last advertised capabilities.
    pub fn device_capabilities(&self, target: &str) -> R<CapabilityCard> {
        let key = KeyId::from_hex(target).ok_or("Invalid device")?;
        let peers = self.peers()?;
        let slot = format!("capabilities:{}", key.to_hex());
        let path = peers.with_quiet(|m| {
            if !m.answering_keys().contains(&key) {
                return Err("Unlinked device".into());
            }
            Ok(m.path_to(key))
        })?;
        if path.is_some() {
            let value = peers
                .env()
                .ok_or(super::env::NOT_READY)?
                .call(
                    key,
                    "capabilities",
                    serde_json::json!({}),
                    seq_peer::env::TIMEOUT,
                )
                .map_err(|e| e.message)?;
            let card: CapabilityCard = serde_json::from_value(value).map_err(|e| e.to_string())?;
            if card.device_id != key {
                return Err("Wrong device".into());
            }
            peers.with_quiet(|m| m.save(&slot, &card))?;
            return Ok(card);
        }
        let mut card = peers
            .with_quiet(|m| m.db.get::<CapabilityCard>(&slot))?
            .unwrap_or_else(|| CapabilityCard {
                device_id: key,
                os: String::new(),
                installed_clis: vec![],
                shared_repos: vec![],
                online_state: String::new(),
                transport_rung: TransportRung::Mailbox,
            });
        card.online_state = "offline".into();
        card.transport_rung = TransportRung::Mailbox;
        Ok(card)
    }

    pub fn dispatch_job(&self, target: &str, job: Job) -> R<String> {
        let to = KeyId::from_hex(target).ok_or("Invalid device")?;
        self.peers()?.with(|m| m.dispatch_job(to, job))
    }
    pub fn cancel_job(&self, id: &str) -> R<()> {
        self.peers()?.with(|m| m.cancel_job(id))
    }
    pub fn job_events(&self, id: &str, after: usize) -> R<Vec<State>> {
        self.peers()?.with_quiet(|m| m.job_events(id, after))
    }
    pub fn jobs_list(&self) -> R<Vec<JobRow>> {
        self.peers()?.with_quiet(|m| m.jobs_list())
    }
    pub fn job_review(&self, id: &str) -> R<Review> {
        self.peers()?.with_quiet(|m| m.job_review(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peers::{net::MemNetwork, store::PeerDb, testing::MemVault};
    use seq_peer::{circle::Circle, id::Identity};

    #[test]
    fn connect_check_limits_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let args = ["git", "diff", "--no-index", "empty", "large"].map(String::from);
        std::fs::write(dir.path().join("empty"), "").unwrap();
        std::fs::write(dir.path().join("large"), "x".repeat(100_000)).unwrap();
        assert_eq!(
            run_check(dir.path(), &args, Duration::ZERO),
            Check::TimedOut
        );
        assert_eq!(
            run_check(dir.path(), &args, Duration::from_secs(10)),
            Check::OutputLimit
        );
        assert_eq!(
            run_check(
                dir.path(),
                &["nova-missing-check-2468".into()],
                Duration::from_secs(10)
            ),
            Check::StartFailed
        );
    }

    #[test]
    fn the_job_list_shows_both_directions_newest_first() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = MemVault::default();
        let sender = Identity::from_seed(&[48; 32]);
        let net = MemNetwork::new();
        let mut worker = Machine::open(
            tmp.path(),
            &vault,
            "Worker",
            Box::new(move |id, _| Ok(Box::new(net.join(id.key())))),
            1,
        )
        .unwrap();
        let mut circle = Circle::found(&sender, "Sender", 1);
        circle.add(&sender, worker.key(), "Worker", 2).unwrap();
        worker.social.set_circle(circle.entries());
        assert!(worker.jobs_list().unwrap().is_empty());
        let job = |key: &str| Job {
            repo: "a".repeat(64),
            revision: "b".repeat(40),
            idempotency_key: key.into(),
            expires_ms: i64::MAX,
            check_argv: vec![],
        };
        let sent = worker.dispatch_job(sender.key(), job("out")).unwrap();
        let id = job_id(sender.key(), worker.key(), "in");
        let request = JobPacket::sign(
            &sender,
            worker.key(),
            &crate::json_to_vec(&Message {
                id: id.clone(),
                job: job("in"),
                body: Body::Request { cancel: true },
            })
            .unwrap(),
        )
        .unwrap();
        worker.receive_job(sender.key(), &request).unwrap();
        let rows = worker.jobs_list().unwrap();
        let peer = sender.key().to_hex();
        assert_eq!(
            rows.iter()
                .map(|r| (r.id.as_str(), r.sent, r.peer.as_str()))
                .collect::<Vec<_>>(),
            [
                (id.as_str(), false, peer.as_str()),
                (sent.as_str(), true, peer.as_str())
            ],
            "newest first, each with its direction and the other computer"
        );
        assert_eq!(rows[1].state, State::Queued);
        assert_eq!(rows[1].revision, "b".repeat(40));
        assert_eq!(rows[1].check, None);
    }

    #[test]
    fn connect_job_crash_after_claim_and_stale_writer_cannot_execute_again() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = MemVault::default();
        let sender = Identity::from_seed(&[47; 32]);
        let open = || {
            let net = MemNetwork::new();
            let mut machine = Machine::open(
                tmp.path(),
                &vault,
                "Worker",
                Box::new(move |id, _| Ok(Box::new(net.join(id.key())))),
                1,
            )
            .unwrap();
            let mut circle = Circle::found(&sender, "Sender", 1);
            circle.add(&sender, machine.key(), "Worker", 2).unwrap();
            machine.social.set_circle(circle.entries());
            machine
        };
        let mut worker = open();
        let job = Job {
            repo: "a".repeat(64),
            revision: "b".repeat(40),
            idempotency_key: "crash".into(),
            expires_ms: 1000,
            check_argv: vec!["git".into(), "status".into()],
        };
        // In the reverse direction, even the correct signer must prove a successful check.
        let sent = worker.dispatch_job(sender.key(), job.clone()).unwrap();
        let mut history = History::default();
        for state in [
            State::Dispatched,
            State::Running,
            State::Verifying,
            State::Completed,
        ] {
            assert!(history.advance(state));
        }
        let target = worker.key();
        let receipt = |body| {
            JobPacket::sign(
                &sender,
                target,
                &crate::json_to_vec(&Message {
                    id: sent.clone(),
                    job: job.clone(),
                    body,
                })
                .unwrap(),
            )
            .unwrap()
        };
        for invalid in [
            Body::Receipt(history.clone()),
            Body::Checked(history.clone(), Check::TimedOut),
        ] {
            worker.receive_job(sender.key(), &receipt(invalid)).unwrap();
            assert_eq!(worker.job_events(&sent, 0).unwrap(), [State::Queued]);
        }
        worker
            .receive_job(
                sender.key(),
                &receipt(Body::Checked(history, Check::Exit(0))),
            )
            .unwrap();
        assert!(worker
            .job_review(&sent)
            .unwrap()
            .what_passed
            .contains("git (exit 0)"));
        let id = job_id(sender.key(), worker.key(), &job.idempotency_key);
        let request = |cancel| {
            JobPacket::sign(
                &sender,
                worker.key(),
                &crate::json_to_vec(&Message {
                    id: id.clone(),
                    job: job.clone(),
                    body: Body::Request { cancel },
                })
                .unwrap(),
            )
            .unwrap()
        };
        let (start, stop) = (request(false), request(true));
        worker.receive_job(sender.key(), &start).unwrap();
        let mut first = worker.record(&id).unwrap();
        let db = PeerDb::open(&tmp.path().join("peers.db")).unwrap();
        let stale: Record = db.job(&id).unwrap().unwrap();
        assert!(first.history.advance(State::Running));
        worker.save_record(&id, &mut first).unwrap();
        assert!(db.save_job(&id, stale.version + 1, true, &stale).is_err());
        drop(worker);
        for _ in 0..2 {
            let mut worker = open();
            assert!(worker
                .job_review(&sent)
                .unwrap()
                .what_passed
                .contains("git (exit 0)"));
            worker.receive_job(sender.key(), &stop).unwrap();
            worker.receive_job(sender.key(), &start).unwrap();
            assert_eq!(
                worker.job_events(&id, 2).unwrap(),
                [State::Running, State::Blocked]
            );
            assert!(worker.jobs.worker.is_none());
        }
    }
}
