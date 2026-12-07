//! Several simulated machines on one in-memory network: one host (Alex, the owner) and any number of members.
#![allow(dead_code)]
use seq_peer::id::Identity;
use seq_peer::member::MemberSession;
use seq_peer::prompt::VecSink;
use seq_peer::roster::{invite_hash, MemberOp};
use seq_peer::transport::{MemHub, MemTransport};
use seq_peer::{ChatSpec, Consent, HostSession, Policy};
use sequence_core::group::{AgentOrigin, ChatMember};

pub const CHAT: &str = "c1";
pub const T0: i64 = 1_792_600_000_000;

pub struct Peer {
    pub s: MemberSession,
    pub t: MemTransport,
    pub sink: VecSink,
    pub seed: u8,
}

pub struct World {
    pub hub: MemHub,
    pub now: i64,
    pub host: HostSession,
    pub ht: MemTransport,
    pub hsink: VecSink,
    pub peers: Vec<Peer>,
    /// Hosts this chat moved away from ([`World::move_host`]): still pumped, so they answer what reaches them.
    pub retired: Vec<(HostSession, MemTransport)>,
}

pub fn key(seed: u8) -> seq_peer::KeyId {
    Identity::from_seed(&[seed; 32]).key()
}

impl World {
    pub fn new(policy: Policy) -> World {
        World::with_capacity(policy, 4096)
    }

    pub fn with_capacity(policy: Policy, cap: usize) -> World {
        let hub = MemHub::new(cap);
        let id = Identity::from_seed(&[1; 32]);
        let ht = hub.connect(id.key());
        // Alex went through onboarding: he acknowledged the risk notice on this machine before hosting.
        let consent = Consent::acknowledge(&id, T0);
        let host = HostSession::open(
            id,
            &consent,
            ChatSpec::new(CHAT, "Editor", "alex", "Alex"),
            policy,
            T0,
        )
        .unwrap();
        World {
            hub,
            now: T0,
            host,
            ht,
            hsink: VecSink::default(),
            peers: vec![],
            retired: vec![],
        }
    }

    /// A world around a host session made elsewhere (a team chat), with this inbox size.
    pub fn with_host(host: HostSession, cap: usize) -> World {
        let hub = MemHub::new(cap);
        let ht = hub.connect(host.key());
        World {
            hub,
            now: T0,
            host,
            ht,
            hsink: VecSink::default(),
            peers: vec![],
            retired: vec![],
        }
    }

    /// A machine that is already in the roster (added by roster entry, no invite) connects.
    pub fn connect(&mut self, seed: u8, person: &str, name: &str, policy: Policy) -> usize {
        self.join(seed, person, name, None, policy)
    }

    /// An open auto-accept invite with this secret, valid for an hour.
    pub fn invite(&mut self, code: &str) {
        self.host
            .local_op(
                MemberOp::Invite {
                    code_hash: invite_hash(code),
                    expires_at: self.now + 3_600_000,
                    // An invite waits for a yes unless it is auto-accept; the tests using
                    // this helper are about what happens after the join, so its invites are auto-accept.
                    auto_accept: true,
                },
                self.now,
            )
            .unwrap();
    }

    /// A machine for `person` connects with an invite secret (or none) and the world settles.
    pub fn join(
        &mut self,
        seed: u8,
        person: &str,
        name: &str,
        code: Option<&str>,
        policy: Policy,
    ) -> usize {
        let id = Identity::from_seed(&[seed; 32]);
        let t = self.hub.connect(id.key());
        let consent = Consent::acknowledge(&id, self.now);
        let chat = self.host.roster().chat_id.clone();
        let mut s = MemberSession::new(
            id,
            person,
            name,
            &chat,
            self.host.key(),
            code.map(String::from),
            policy,
        );
        // Each person acknowledged the risk notice in onboarding (needed to connect their own agents).
        s.set_consent(consent).unwrap();
        self.peers.push(Peer {
            s,
            t,
            sink: VecSink::default(),
            seed,
        });
        self.settle();
        self.peers.len() - 1
    }

    /// Invite and join in one step.
    pub fn add(&mut self, seed: u8, person: &str, name: &str) -> usize {
        let code = format!("secret-{person}");
        self.invite(&code);
        self.join(seed, person, name, Some(&code), Policy::default())
    }

    /// The owner's own agent.
    pub fn host_agent(&mut self, id: &str) {
        self.host
            .local_op(
                MemberOp::AddAgent {
                    member: ChatMember::agent(
                        id,
                        id,
                        "claude",
                        AgentOrigin::AddedBy { by: "alex".into() },
                    ),
                    attribution: None,
                },
                self.now,
            )
            .unwrap();
        self.settle();
    }

    /// Pump every machine until nothing moves.
    pub fn settle(&mut self) {
        for _ in 0..500 {
            let mut moved = self.host.pump(&mut self.ht, &mut self.hsink, self.now);
            for p in self.peers.iter_mut() {
                moved += p.s.pump(&mut p.t, &mut p.sink, self.now);
            }
            moved += self.pump_retired();
            let queued = self.queued_retired()
                + self.hub.queued(&self.host.key())
                + self
                    .peers
                    .iter()
                    .map(|p| self.hub.queued(&key(p.seed)))
                    .sum::<usize>();
            if moved == 0 && queued == 0 {
                // One more flush round: a pump may have queued frames after its last receive.
                let mut again = self.host.pump(&mut self.ht, &mut self.hsink, self.now);
                for p in self.peers.iter_mut() {
                    again += p.s.pump(&mut p.t, &mut p.sink, self.now);
                }
                again += self.pump_retired();
                let queued = self.queued_retired()
                    + self.hub.queued(&self.host.key())
                    + self
                        .peers
                        .iter()
                        .map(|p| self.hub.queued(&key(p.seed)))
                        .sum::<usize>();
                if again == 0 && queued == 0 {
                    return;
                }
            }
        }
        panic!("the world did not settle in 500 rounds");
    }

    fn pump_retired(&mut self) -> usize {
        let mut sink = VecSink::default();
        (self.retired.iter_mut())
            .map(|(h, t)| h.pump(t, &mut sink, self.now))
            .sum()
    }

    fn queued_retired(&self) -> usize {
        (self.retired.iter())
            .map(|(h, _)| self.hub.queued(&h.key()))
            .sum()
    }

    /// The owner's machine key moves to the computer of seed `seed`: the host logs the move and retires, the new
    /// computer takes up what it saved (as the app ships it), and the old host stays on the network, retired. Nothing
    /// settles yet.
    pub fn move_host(&mut self, seed: u8) {
        let id = Identity::from_seed(&[seed; 32]);
        self.host
            .local_op(
                MemberOp::MoveHost {
                    key: id.key(),
                    addr: None,
                },
                self.now,
            )
            .unwrap();
        let saved = serde_json::to_value(self.host.saved()).unwrap();
        let log = serde_json::to_value(self.host.log_after(0)).unwrap();
        let consent = Consent::acknowledge(&id, self.now);
        let new = HostSession::take_over(
            id,
            &consent,
            serde_json::from_value(saved).unwrap(),
            serde_json::from_value(log).unwrap(),
            self.now,
        )
        .unwrap();
        let t = self.hub.connect(new.key());
        let old = std::mem::replace(&mut self.host, new);
        let old_t = std::mem::replace(&mut self.ht, t);
        self.retired.push((old, old_t));
    }

    /// Advance the clock in steps, settling after each.
    pub fn run_for(&mut self, ms: i64, step: i64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += step;
            self.settle();
        }
    }

    /// The host (seed 1, as [`World::new`] makes it) restarts from what it saved; `edit` may change the save first (to
    /// stand for one an older version wrote). Every machine says Hello again.
    pub fn restart_host(&mut self, edit: impl FnOnce(&mut serde_json::Value)) {
        self.restart_host_from(0, edit);
    }

    /// [`World::restart_host`] with the log kept from entry `first` on, as when later entries pushed the earlier ones
    /// out of the 4096 the host keeps.
    pub fn restart_host_from(&mut self, first: u64, edit: impl FnOnce(&mut serde_json::Value)) {
        let mut saved = serde_json::to_value(self.host.saved()).unwrap();
        edit(&mut saved);
        let saved = serde_json::from_value(saved).unwrap();
        let log = serde_json::to_value(self.host.log_after(first.saturating_sub(1))).unwrap();
        let log = serde_json::from_value(log).unwrap();
        let id = Identity::from_seed(&[1; 32]);
        let consent = Consent::acknowledge(&id, T0);
        let host = HostSession::restore(id, &consent, saved, log, self.now).unwrap();
        let k = self.host.key();
        self.hub.disconnect(k);
        self.host = host;
        self.ht = self.hub.connect(k);
        self.run_for(6_000, 1_000);
    }

    pub fn reconnect(&mut self, i: usize) {
        let k = key(self.peers[i].seed);
        self.hub.disconnect(k);
        self.settle();
        self.peers[i].t = self.hub.connect(k);
        self.settle();
    }
}
