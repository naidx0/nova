use super::*;
use crate::peers::commands::PeersApp;
use crate::peers::machine::NetFactory;
use crate::peers::machine::REDEEM_RETRY_MS;
use crate::peers::net::{MemNetwork, Net};
use crate::peers::store::PeerDb;
use crate::peers::testing::MemVault;
use seq_peer::circle::Circle;
use sequence_core::approval::Mode;

const T0: i64 = 1_792_600_000_000;
const CHAT: &str = "c1";

fn machine(net: &MemNetwork, name: &str) -> Machine {
    let net = net.clone();
    let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
    let mut m =
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap();
    m.acknowledge(T0).unwrap();
    m
}

/// Alex's laptop and home computer (one device circle) and Bo, Alex's friend, on the in-memory network. The laptop
/// hosts a chat Bo is in. `cy`, when a test adds her, is someone else on the network.
struct Rig {
    net: MemNetwork,
    laptop: Peers,
    home: Peers,
    bo: Machine,
    cy: Option<Machine>,
    now: i64,
    /// Alex's other computers ([`Rig::third`]).
    others: Vec<Peers>,
}

impl Rig {
    fn new() -> Rig {
        let net = MemNetwork::new();
        let mut r = Rig {
            laptop: Arc::new(PeersApp::on(machine(&net, "Alex"))),
            home: Arc::new(PeersApp::on(machine(&net, "Alex"))),
            bo: machine(&net, "Bo"),
            cy: None,
            now: T0,
            net,
            others: vec![],
        };
        // Bo reaches only computers he was given an address for, as on a real network: the laptop's comes with its
        // friend code, home's only with the move.
        r.net.by_address(r.bo.key());
        r.circle();
        r.friends();
        r.laptop
            .with(|m| {
                m.host_chat(CHAT, "Docs", None, &[], Mode::Ask, None, T0)?;
                m.invite_to_chat(CHAT, &r.bo.key().to_hex(), T0)
            })
            .unwrap();
        r.until("Bo gets the invitation", |r| !r.bo.invitations.is_empty());
        r.bo.accept_invite(CHAT, true, None, r.now).unwrap();
        r.until("Bo is welcomed", |r| {
            r.bo.members(CHAT)
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
        r
    }

    fn circle(&mut self) {
        let id = self
            .laptop
            .with_quiet(|m| Ok(m.identity().clone()))
            .unwrap();
        let home = self.home.with_quiet(|m| Ok(m.key())).unwrap();
        let mut c = Circle::found(&id, "Laptop", 1);
        c.add(&id, home, "Home", 2).unwrap();
        for (i, p) in self.others.iter().enumerate() {
            let k = p.with_quiet(|m| Ok(m.key())).unwrap();
            c.add(&id, k, "Desk", 3 + i as i64).unwrap();
        }
        for p in [&self.laptop, &self.home].into_iter().chain(&self.others) {
            p.with_quiet(|m| {
                assert!(m.social.set_circle(c.entries()));
                m.sync_links();
                m.save_devices()
            })
            .unwrap();
        }
    }

    /// The laptop and Bo become friends with a friend code and the laptop's yes.
    fn friends(&mut self) {
        let made = (self.laptop)
            .with(|m| m.create_invite("friend", None, false, None, T0))
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let (now, laptop) = (self.now, self.laptop.clone());
        let r = self
            .bo
            .redeem_blocking(&code, true, now, || {
                laptop.with_quiet(|m| m.pump(now)).unwrap()
            })
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        self.run(3);
        let req = self.laptop.with_quiet(|m| Ok(m.pending_joins())).unwrap()[0]["request"]
            .as_str()
            .unwrap()
            .to_string();
        let now = self.now;
        self.laptop
            .with(|m| m.approve_join(&req, true, now))
            .unwrap();
        self.now += REDEEM_RETRY_MS;
        self.until("Bo hears the yes", |r| {
            r.bo.list_friends()["friends"].as_array().unwrap().len() == 1
        });
    }

    fn run(&mut self, rounds: usize) {
        for _ in 0..rounds {
            self.now += 20;
            let now = self.now;
            for p in [&self.laptop, &self.home].into_iter().chain(&self.others) {
                p.with_quiet(|m| {
                    m.pump(now)?;
                    m.take_events();
                    Ok(())
                })
                .unwrap();
            }
            self.bo.pump(now).unwrap();
            if let Some(cy) = &mut self.cy {
                cy.pump(now).unwrap();
            }
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        for _ in 0..1500 {
            if done(self) {
                return;
            }
            self.run(1);
        }
        panic!("never happened: {what}");
    }

    /// A third computer of Alex's joins the circle.
    fn third(&mut self) -> Peers {
        let desk: Peers = Arc::new(PeersApp::on(machine(&self.net, "Alex")));
        self.others.push(desk.clone());
        self.circle();
        desk
    }

    /// The person makes `host` the host on every computer, as the device sync carries it.
    fn host_on(&self, host: &Peers) {
        let k = host.with_quiet(|m| Ok(m.key())).unwrap();
        for p in [&self.laptop, &self.home].into_iter().chain(&self.others) {
            p.with_quiet(|m| {
                m.set_device_host(Some(k));
                Ok(())
            })
            .unwrap();
        }
    }

    /// The laptop moves what is due, asking home straight (the `env` channel's part is its own test).
    fn move_to_home(&self) {
        let (home, laptop) = (self.home.clone(), key(&self.laptop));
        move_hosts(&self.laptop, &mut |_, method, args| {
            answer(&home, laptop, method, &args).expect("a move's method")
        });
    }

    fn state(p: &Peers) -> Option<HostState> {
        p.with_quiet(|m| Ok(m.hosted(CHAT).map(|s| s.state().clone())))
            .unwrap()
    }

    /// Bo (or Cy) as the team's people see them.
    fn teammate(&self, cy: bool) -> &Machine {
        if cy {
            self.cy.as_ref().unwrap()
        } else {
            &self.bo
        }
    }

    fn teammate_mut(&mut self, cy: bool) -> &mut Machine {
        if cy {
            self.cy.as_mut().unwrap()
        } else {
            &mut self.bo
        }
    }

    /// Bo (or Cy) joins the laptop's team "acme" with a team code and the laptop's yes, and takes its chain.
    fn enroll(&mut self, cy: bool) {
        self.join(cy);
        // The chain the laptop sent with its yes came before it was waited for: the next one is taken.
        self.now += crate::peers::teams::TEAM_RESEND_MS;
        self.until("the team is taken", |r| {
            r.teammate(cy).team_current().is_some()
        });
    }

    /// Bo (or Cy) redeems a code to the laptop's team "acme" and hears the laptop's yes: the chain comes next.
    fn join(&mut self, cy: bool) {
        let now = self.now;
        let into = json!({ "into": "team", "team_id": "acme", "role": "member" });
        let made = (self.laptop)
            .with(|m| m.create_invite("invitation", Some(into), false, None, now))
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let laptop = self.laptop.clone();
        let r = self
            .teammate_mut(cy)
            .redeem_blocking(&code, true, now, || {
                laptop.with_quiet(|m| m.pump(now)).unwrap()
            })
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        self.run(3);
        let key = self.teammate(cy).key().to_hex();
        let joins = self.laptop.with_quiet(|m| Ok(m.pending_joins())).unwrap();
        let join = joins.iter().find(|j| j["key"] == key.as_str()).unwrap();
        let req = join["request"].as_str().unwrap().to_string();
        let now = self.now;
        self.laptop
            .with(|m| m.approve_join(&req, true, now))
            .unwrap();
        self.now += REDEEM_RETRY_MS;
        self.until("the yes is heard", |r| {
            r.teammate(cy).expected_teams.contains_key("acme")
        });
    }

    /// The laptop starts the team "acme" and Bo joins it; then the laptop hosts the team chat [`TEAM_CHAT`] and Bo is
    /// in it.
    fn team(&mut self) {
        let now = self.now;
        (self.laptop)
            .with(|m| m.team_create("acme", "Acme", now))
            .unwrap();
        self.enroll(false);
        let now = self.now;
        let bo = self.bo.key().to_hex();
        self.laptop
            .with(|m| {
                m.host_chat(TEAM_CHAT, "Plans", None, &[], Mode::Ask, Some("acme"), now)?;
                m.invite_to_chat(TEAM_CHAT, &bo, now)
            })
            .unwrap();
        self.until("Bo gets the invitation", |r| {
            r.bo.invitations.iter().any(|i| i.chat_id == TEAM_CHAT)
        });
        self.bo
            .accept_invite(TEAM_CHAT, true, None, self.now)
            .unwrap();
        self.until("Bo is welcomed", |r| {
            r.bo.members(TEAM_CHAT)
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
    }

    /// Bo starts the team "crew" and lets the laptop in with a team code; then the laptop hosts the team chat
    /// [`TEAM_CHAT`] in it and Bo is in it.
    fn bo_team(&mut self) {
        let now = self.now;
        self.bo.team_create("crew", "Crew", now).unwrap();
        let into = json!({ "into": "team", "team_id": "crew", "role": "member" });
        let made = (self.bo)
            .create_invite("invitation", Some(into), false, None, now)
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let bo = &mut self.bo;
        let r = (self.laptop)
            .with(|m| m.redeem_blocking(&code, true, now, || bo.pump(now).unwrap()))
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        self.run(3);
        let laptop = key(&self.laptop).to_hex();
        let joins = self.bo.pending_joins();
        let join = joins.iter().find(|j| j["key"] == laptop.as_str()).unwrap();
        let req = join["request"].as_str().unwrap().to_string();
        self.bo.approve_join(&req, true, self.now).unwrap();
        self.now += REDEEM_RETRY_MS;
        self.until("the laptop hears the yes", |r| {
            (r.laptop)
                .with_quiet(|m| Ok(m.expected_teams.contains_key("crew")))
                .unwrap()
        });
        self.now += crate::peers::teams::TEAM_RESEND_MS;
        self.until("the laptop takes the team", |r| {
            crew_place(&r.laptop) == Some(key(&r.laptop))
        });
        let (now, bo) = (self.now, self.bo.key().to_hex());
        self.laptop
            .with(|m| {
                m.host_chat(TEAM_CHAT, "Plans", None, &[], Mode::Ask, Some("crew"), now)?;
                m.invite_to_chat(TEAM_CHAT, &bo, now)
            })
            .unwrap();
        self.until("Bo gets the invitation", |r| {
            r.bo.invitations.iter().any(|i| i.chat_id == TEAM_CHAT)
        });
        self.bo
            .accept_invite(TEAM_CHAT, true, None, self.now)
            .unwrap();
        self.until("Bo is welcomed", |r| {
            r.bo.members(TEAM_CHAT)
                .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
        });
    }
}

const TEAM_CHAT: &str = "t1";

/// The computer the team "crew" (Bo's) held on `p` names for Alex.
fn crew_place(p: &Peers) -> Option<KeyId> {
    p.with_quiet(|m| Ok((m.teams.get("crew")).and_then(|l| l.team().person("alex").map(|p| p.key))))
        .unwrap()
}

/// The computer Bo's own team "crew" names for Alex.
fn bo_place(r: &Rig) -> Option<KeyId> {
    (r.bo.teams.get("crew")).and_then(|l| l.team().person("alex").map(|p| p.key))
}

/// What the laptop's chat [`TEAM_CHAT`] says it waits on to move.
fn move_waiting(p: &Peers) -> Value {
    p.with_quiet(|m| m.chat_status(TEAM_CHAT)).unwrap()["move_waiting"].clone()
}

/// The laptop's request to the host of the team "crew": how many times it went, and when it goes next.
fn place_ask(p: &Peers) -> Option<(u32, i64)> {
    p.with_quiet(|m| Ok(m.place_asks.get("crew").map(|a| (a.tries, a.next_at))))
        .unwrap()
}

fn key(p: &Peers) -> KeyId {
    p.with_quiet(|m| Ok(m.key())).unwrap()
}

/// Chat `chat`'s state where `p` hosts it.
fn state_of(p: &Peers, chat: &str) -> Option<HostState> {
    p.with_quiet(|m| Ok(m.hosted(chat).map(|s| s.state().clone())))
        .unwrap()
}

/// The computer the team "acme" held on `p` names for Alex, its owner: the team host.
fn place(p: &Peers) -> Option<KeyId> {
    p.with_quiet(|m| Ok((m.teams.get("acme")).and_then(|l| l.team().person("alex").map(|p| p.key))))
        .unwrap()
}

/// Parts buffered for a move are bounded by chat, not by key: a file of a chat already moving is part of that chat,
/// a fifth chat is refused, and finishing a chat frees its place.
#[test]
fn taking_parts_of_too_many_chats_is_refused() {
    let mut taking = Taking::default();
    let part = |part| json!({ "part": part, "parts": 2, "data": "x" });
    for c in 0..4 {
        assert_eq!(taking.put(&format!("c{c}"), &part(0)).unwrap(), None);
    }
    assert_eq!(
        taking.put("c0/a-file-hash", &part(0)).unwrap(),
        None,
        "a file of a chat already moving is not another chat"
    );
    assert!(
        taking.put("c4", &part(0)).is_err(),
        "a fifth chat moving here is refused"
    );
    assert_eq!(
        taking
            .put("c3", &json!({ "part": 1, "parts": 2, "data": "y" }))
            .unwrap(),
        Some("xy".to_string())
    );
    assert_eq!(
        taking.put("c4", &part(0)).unwrap(),
        None,
        "a finished chat frees its place"
    );
}

#[test]
fn a_chat_moves_to_the_host_and_the_friend_in_it_follows() {
    let mut r = Rig::new();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    r.bo.send(CHAT, "before the move", &[], None, r.now)
        .unwrap();
    r.until("the laptop logs Bo's message", |r| head(&r.laptop) > before);
    assert!(
        r.laptop
            .with_quiet(|m| Ok(m.host_moves()))
            .unwrap()
            .is_empty(),
        "no host yet: nothing moves"
    );
    r.host_on(&r.home.clone());
    assert_eq!(
        r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap(),
        vec![(CHAT.to_string(), home)]
    );
    assert!(
        r.home
            .with_quiet(|m| Ok(m.host_moves()))
            .unwrap()
            .is_empty(),
        "the host keeps its own"
    );
    r.move_to_home();
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert!(
        r.laptop
            .with_quiet(|m| Ok(m.host_moves()))
            .unwrap()
            .is_empty(),
        "a move done is not shipped again"
    );
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    assert_eq!(r.bo.joined_session(CHAT).unwrap().ended(), None);
    let moved = head(&r.home);
    assert_eq!(moved, head(&r.laptop), "home goes on from the move");
    r.bo.send(CHAT, "after the move", &[], None, r.now).unwrap();
    r.until("home logs Bo's message", |r| head(&r.home) > moved);
    assert_eq!(head(&r.laptop), moved, "the laptop logs nothing more");
    // Home keeps the chat across a restart: its save is its own.
    let saved = r
        .home
        .with_quiet(|m| {
            Ok((
                m.hosted(CHAT).unwrap().saved(),
                m.hosted(CHAT).unwrap().log_after(0),
            ))
        })
        .unwrap();
    let (id, consent) = r
        .home
        .with_quiet(|m| Ok((m.identity().clone(), m.consent.clone().unwrap())))
        .unwrap();
    HostSession::restore(id, &consent, saved.0, saved.1, r.now).expect("home restores the chat");
}

/// Nobody acknowledged the shared chats notice on home: until the person picks it as the host it refuses a chat, and
/// once picked it takes the chat on the yes they gave on the laptop (which hosts it), with its own signed record, so
/// the move never waits on a notice nothing shows.
#[test]
fn a_host_picked_without_the_notice_takes_the_chat_on_the_yes_given_where_it_ran() {
    let r = Rig::new();
    r.home
        .with_quiet(|m| {
            m.consent = None;
            Ok(())
        })
        .unwrap();
    let asked = answer(&r.home, key(&r.laptop), PREPARE, &json!({ "chat": CHAT })).unwrap();
    assert!(asked.is_err(), "not the host: {asked:?}");
    assert!(!r.home.with_quiet(|m| Ok(m.consented())).unwrap());
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    let (key, consent) = (r.home)
        .with_quiet(|m| Ok((m.key(), m.consent.clone())))
        .unwrap();
    assert_eq!(consent.map(|c| c.machine), Some(key), "home's own record");
}

/// After the move the laptop still reads the owner as its own person (what they wrote there is this person's), and
/// every list of the chat's people names the key the owner had before, so a friend who knows them by it still does.
#[test]
fn the_owner_stays_this_person_on_the_computer_the_chat_left() {
    let mut r = Rig::new();
    let key = |p: &Peers| p.with_quiet(|m| Ok(m.key())).unwrap();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    let owner = |people: Vec<Value>| people.into_iter().find(|p| p["role"] == "owner").unwrap();
    let on_laptop = owner(r.laptop.with_quiet(|m| m.members(CHAT)).unwrap());
    assert_eq!(
        (&on_laptop["key"], &on_laptop["earlier"], &on_laptop["me"]),
        (&json!(home), &json!([laptop]), &json!(true))
    );
    let on_bo = owner(r.bo.members(CHAT).unwrap());
    assert_eq!(
        (&on_bo["key"], &on_bo["earlier"], &on_bo["me"]),
        (&json!(home), &json!([laptop]), &json!(false))
    );
}

#[test]
fn a_move_stopped_after_the_laptop_retired_goes_on_and_never_runs_two_hosts() {
    let mut r = Rig::new();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    r.host_on(&r.home.clone());
    // Home is off at the first try: nothing changes on the laptop.
    move_hosts(&r.laptop, &mut |_, _, _| {
        Err(Refusal::new("offline", "That computer did not answer."))
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    // The second try stops after the laptop retired (the parts never reach home).
    let (home_peers, laptop) = (r.home.clone(), key(&r.laptop));
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == TAKE {
            return Err(Refusal::new("offline", "That computer did not answer."));
        }
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), None, "never two active hosts");
    assert_eq!(
        r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap(),
        vec![(CHAT.to_string(), home)],
        "the move goes on"
    );
    // Even with the host picked back to the laptop, a retired chat goes where its move said.
    let laptop = r.laptop.clone();
    r.host_on(&laptop);
    assert_eq!(
        r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap(),
        vec![(CHAT.to_string(), home)]
    );
    r.move_to_home();
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Shipped again (a lost answer): home says yes and changes nothing.
    let parts = r.laptop.with_quiet(|m| m.host_move_parts(CHAT)).unwrap();
    let again = answer(
        &r.home,
        key(&laptop),
        TAKE,
        &json!({ "chat": CHAT, "part": 0, "parts": parts.len(), "data": parts[0] }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(again["done"], true);
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
}

/// A chat whose save is too large to ship is refused before the laptop retires it: it keeps running there, and home
/// was never asked to take it.
#[test]
fn a_chat_too_large_to_move_keeps_running_where_it_is() {
    let mut r = Rig::new();
    let big = "x".repeat(PART);
    for i in 0..MAX_PARTS + 2 {
        r.bo.send(CHAT, &format!("{i} {big}"), &[], None, r.now)
            .unwrap();
        r.run(2);
    }
    let parts = |r: &Rig| r.laptop.with_quiet(|m| m.host_move_parts(CHAT));
    r.until("the laptop logs it all", |r| parts(r).is_err());
    r.host_on(&r.home.clone());
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, _| {
        asked.push(method.to_string());
        Ok(json!({ "ok": true }))
    });
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Active),
        "the chat still runs on the laptop"
    );
    assert!(asked.is_empty(), "home was not asked: {asked:?}");
}

/// A save that fits before the move but not with the move's own entry and roster never retires: the laptop keeps
/// running the chat, and nothing ships home.
#[test]
fn a_save_that_would_outgrow_the_parts_with_its_move_never_retires() {
    fn measure(r: &Rig) -> (usize, usize) {
        r.laptop
            .with_quiet(|m| {
                m.host_move_parts(CHAT)
                    .map(|parts| (parts.len(), parts.iter().map(String::len).sum::<usize>()))
            })
            .unwrap()
    }
    fn say(r: &mut Rig, text: &str) {
        r.bo.send(CHAT, text, &[], None, r.now).unwrap();
        r.until("the laptop logs it", |r| {
            r.laptop
                .with_quiet(|m| m.host_move_parts(CHAT))
                .unwrap()
                .concat()
                .contains(text)
        });
    }

    let mut r = Rig::new();
    r.run(2);
    let chunk = "x".repeat(PART);
    let first = format!("f0 {chunk}");
    let before = measure(&r).1;
    say(&mut r, &first);
    let len = measure(&r).1;
    let overhead = len - before - first.len();
    for i in 1..MAX_PARTS + 2 {
        if measure(&r).0 == MAX_PARTS - 1 {
            break;
        }
        say(&mut r, &format!("f{i} {chunk}"));
    }
    let (parts, len) = measure(&r);
    assert_eq!(parts, MAX_PARTS - 1, "one part short of the limit");
    let target = MAX_PARTS * PART - 64;
    let last_len = target
        .checked_sub(len + overhead)
        .expect("the filler leaves room for one more message");
    let last = format!("z{}", "y".repeat(last_len - 1));
    say(&mut r, &last);
    let (parts, len) = measure(&r);
    assert_eq!(parts, MAX_PARTS, "the save still fits: {len} bytes");
    assert!(
        MAX_PARTS * PART - len < 1024,
        "the move's own growth crosses the limit"
    );
    r.host_on(&r.home.clone());
    let (home, laptop) = (r.home.clone(), key(&r.laptop));
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home, laptop, method, &args).expect("a move's method")
    });
    assert_eq!(asked, [PREPARE], "nothing of the chat was shipped");
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), None);
}

/// The laptop shares a text file in the chat: its hash.
fn share(r: &Rig, name: &str, bytes: &[u8]) -> String {
    let shared = (r.laptop)
        .with(|m| {
            m.with_host(CHAT, |s, _| {
                s.share(name, "text/plain", bytes, None, T0).is_ok()
            })
        })
        .unwrap();
    assert!(shared);
    seq_peer::blob::file_hash(bytes)
}

/// The files `p` serves in the chat but keeps no bytes of.
fn missing(p: &Peers) -> Vec<String> {
    p.with_quiet(|m| Ok(m.hosted(CHAT).map(HostSession::files_missing)))
        .unwrap()
        .unwrap_or_default()
}

/// A file the laptop shared goes home with the chat, part by part: a move stopped while it ships goes on from there,
/// and Bo fetches the file from home after the move.
#[test]
fn a_file_the_laptop_shared_goes_home_with_the_chat() {
    let mut r = Rig::new();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    let bytes: Vec<u8> = (0..10 * 1024).map(|i| b'a' + (i % 26) as u8).collect();
    let hash = share(&r, "plan.txt", &bytes);
    r.until("Bo hears of the file", |r| {
        (r.bo.joined_session(CHAT)).is_some_and(|s| s.saved().metas.iter().any(|m| m.hash == hash))
    });
    r.host_on(&r.home.clone());
    // Home stops answering after the first part of the file.
    let (home_peers, laptop, mut parts) = (r.home.clone(), key(&r.laptop), 0);
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == FILE {
            parts += 1;
            if parts > 1 {
                return Err(Refusal::new("offline", "That computer did not answer."));
            }
        }
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(parts, 2, "the file goes in parts");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert_eq!(missing(&r.home), std::slice::from_ref(&hash));
    assert_eq!(
        r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap(),
        vec![(CHAT.to_string(), home)],
        "the move is not done without the file"
    );
    r.move_to_home();
    assert!(missing(&r.home).is_empty());
    assert!(r
        .laptop
        .with_quiet(|m| Ok(m.host_moves()))
        .unwrap()
        .is_empty());
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    let now = r.now;
    r.bo.with_member(CHAT, |s| s.fetch(&hash, now))
        .unwrap()
        .unwrap();
    r.until("Bo has the file from home", |r| {
        r.bo.joined_session(CHAT).and_then(|s| s.file(&hash)) == Some(&bytes[..])
    });
}

/// A chat whose files are more than a move ships is refused before the laptop retires it, as one too large to move.
#[test]
fn a_chat_whose_files_are_too_large_to_move_keeps_running_where_it_is() {
    let r = Rig::new();
    let half = (MAX_FILES / 2 + 1) as usize;
    share(&r, "one.txt", &vec![b'1'; half]);
    share(&r, "two.txt", &vec![b'2'; half]);
    r.host_on(&r.home.clone());
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, _| {
        asked.push(method.to_string());
        Ok(json!({ "ok": true }))
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert!(asked.is_empty(), "home was not asked: {asked:?}");
}

#[test]
fn a_link_chat_between_the_persons_computers_does_not_move() {
    let r = Rig::new();
    r.host_on(&r.home.clone());
    r.laptop
        .with(|m| {
            m.host_chat(
                "dev-0123456789abcdef01234567",
                "Home",
                None,
                &[],
                Mode::Ask,
                None,
                T0,
            )
        })
        .unwrap();
    let due = r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap();
    assert_eq!(due.len(), 1, "only the people chat: {due:?}");
    assert_eq!(due[0].0, CHAT);
}

/// The app on `p` quits (its links drop) and starts again on the same store and key.
fn restart(p: &Peers, net: &MemNetwork, now: i64) {
    use seq_peer::id::KeyVault as _;
    p.with_quiet(|m| {
        m.shutdown();
        let vault = MemVault::default();
        vault.store(seq_peer::id::MACHINE_KEY_LABEL, &m.identity().secret_seed())?;
        let db = std::mem::replace(&mut m.db, PeerDb::memory()?);
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        *m = Machine::with_db(db, &vault, "Alex", f, now)?;
        Ok(())
    })
    .unwrap();
}

/// The laptop runs the team "acme" (Bo and Cy in it; Cy is not the laptop's friend) and hosts a team chat Bo is in.
/// Home becomes the host: the chat moves there with the team's chain, Bo follows and keeps talking, and the laptop, even
/// after a restart, hands the team's move over to home and the team's people, so all take the team from home from then
/// on.
#[test]
fn a_team_chat_moves_with_the_team_and_the_teammates_follow() {
    let mut r = Rig::new();
    r.team();
    r.cy = Some(machine(&r.net, "Cy"));
    r.enroll(true);
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    r.host_on(&r.home.clone());
    let due = r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap();
    assert!(due.contains(&(TEAM_CHAT.to_string(), home)), "{due:?}");
    r.move_to_home();
    restart(&r.laptop, &r.net, r.now);
    let state = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(TEAM_CHAT).map(|s| (s.state().clone(), s.head()))))
            .unwrap()
    };
    let (moved, head) = state(&r.laptop).unwrap();
    assert_eq!(moved, HostState::Retired { host: home });
    assert_eq!(state(&r.home), Some((HostState::Active, head)));
    r.until("Bo follows the team chat home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
    assert_eq!(r.bo.joined_session(TEAM_CHAT).unwrap().ended(), None);
    r.bo.send(TEAM_CHAT, "after the move", &[], None, r.now)
        .unwrap();
    r.until("home logs Bo's message", |r| {
        state(&r.home).is_some_and(|(_, h)| h > head)
    });
    r.until("home runs the team", |r| {
        (r.home.with_quiet(|m| Ok(m.team_view())).unwrap()).is_some_and(|v| v["me"] == "owner")
    });
    // The team changes from home now, and its people take its chain from there.
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    assert!(r.laptop.with(|m| m.team_op(&rename, now)).is_err());
    r.home.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo and Cy have the team as home changed it", |r| {
        [false, true]
            .iter()
            .all(|&cy| (r.teammate(cy).team_view()).is_some_and(|v| v["name"] == "Acme Inc"))
    });
}

/// A move the chat refuses leaves the team as it was: the team never names a host its chat does not go to. Here the
/// key is Bo's old one (he moved his own place in the team): still in the chat, nobody in the team.
#[test]
fn a_team_chat_move_the_chat_refuses_leaves_the_team_alone() {
    let mut r = Rig::new();
    r.team();
    let (old, now) = (r.bo.key(), r.now);
    let moved = seq_peer::team::TeamOp::MoveHost {
        key: seq_peer::id::Identity::from_seed(&[42; 32]).key(),
    };
    let req = TeamLog::request(r.bo.identity(), "acme", moved, now);
    let place = |p: &Peers| {
        p.with_quiet(|m| Ok(m.teams["acme"].team().person("alex").map(|p| p.key)))
            .unwrap()
    };
    let laptop = r.laptop.with_quiet(|m| Ok(m.key())).unwrap();
    r.laptop
        .with(|m| m.append_team_request("acme", &req, now))
        .unwrap();
    let refused = r.laptop.with(|m| m.host_move_retire(TEAM_CHAT, old, now));
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        place(&r.laptop),
        Some(laptop),
        "the team still names the laptop"
    );
    let state = r
        .laptop
        .with_quiet(|m| Ok(m.hosted(TEAM_CHAT).map(|s| s.state().clone())));
    assert_eq!(state.unwrap(), Some(HostState::Active));
}

/// Home took the team chat up but its answer never came, and the person removed home from their computers: the laptop
/// takes the move back. The team never named home, so it stays where its chat runs: the laptop changes it, Bo takes
/// the change from there, and Bo's chat goes on there.
#[test]
fn a_team_chat_move_taken_back_leaves_the_team_where_the_chat_runs() {
    let mut r = Rig::new();
    r.team();
    let laptop = r.laptop.with_quiet(|m| Ok(m.key())).unwrap();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    let state = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(TEAM_CHAT).map(|s| s.state().clone())))
            .unwrap()
    };
    let place = |p: &Peers| {
        p.with_quiet(|m| Ok(m.teams["acme"].team().person("alex").map(|p| p.key)))
            .unwrap()
    };
    assert_eq!(state(&r.laptop), Some(HostState::Retired { host: home }));
    assert_eq!(state(&r.home), Some(HostState::Active), "home took it up");
    assert_eq!(place(&r.laptop), Some(laptop), "a held move moves no team");
    let now = r.now;
    (r.laptop)
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a computer that is no longer the person's")
    });
    assert_eq!(state(&r.laptop), Some(HostState::Active));
    assert_eq!(place(&r.laptop), Some(laptop));
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    r.laptop.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo has the team as the laptop changed it", |r| {
        r.bo.team_view().is_some_and(|v| v["name"] == "Acme Inc")
    });
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(TEAM_CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    r.bo.send(TEAM_CHAT, "after", &[], None, r.now).unwrap();
    r.until("the laptop logs it", |r| head(&r.laptop) > before);
    let bo = r.bo.joined_session(TEAM_CHAT).unwrap();
    assert_eq!((bo.host(), bo.ended()), (laptop, None));
}

/// An agent turn running in the chat keeps it here until the turn ends, so its answer lands in the chat it runs in:
/// home is not asked meanwhile, even a pass that came past that check does not retire it, and the chat moves at the
/// first pass after.
#[test]
fn a_chat_with_a_turn_running_moves_once_the_turn_ends() {
    let r = Rig::new();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    let agents = [(
        "claude".to_string(),
        "Claude".to_string(),
        "claude".to_string(),
    )];
    let run = (r.laptop)
        .with(|m| {
            m.host_chat(CHAT, "Docs", None, &agents, Mode::Ask, None, T0)?;
            Ok(m.own_run_started(CHAT, "claude", "t1", "tidy the docs", T0))
        })
        .unwrap()
        .expect("a turn of the chat's agent");
    r.host_on(&r.home.clone());
    let due = |r: &Rig| r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap();
    assert!(due(&r).is_empty(), "nothing moves while the turn runs");
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, _| {
        asked.push(method.to_string());
        Err(Refusal::new("offline", "That computer did not answer."))
    });
    assert!(asked.is_empty(), "home was not asked: {asked:?}");
    assert!(r
        .laptop
        .with(|m| m.host_move_retire(CHAT, home, T0))
        .is_err());
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    r.laptop
        .with(|m| {
            m.run_done(CHAT, &run, T0);
            Ok(())
        })
        .unwrap();
    assert_eq!(due(&r), vec![(CHAT.to_string(), home)]);
    r.move_to_home();
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

/// A prompt that waits for a folder is a turn waiting to start: while it waits the chat stays here, home is asked
/// nothing, and even a pass that came past that check does not retire it.
#[test]
fn a_chat_with_a_prompt_waiting_for_a_folder_does_not_move() {
    let mut r = Rig::new();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    let agents = [(
        "claude".to_string(),
        "Claude".to_string(),
        "claude".to_string(),
    )];
    (r.laptop)
        .with(|m| {
            m.set_runner(true);
            m.host_chat(CHAT, "Docs", None, &agents, Mode::Ask, None, T0)
        })
        .unwrap();
    r.until("Bo sees the agent", |r| {
        r.bo.members(CHAT).is_ok_and(|m| {
            m.iter()
                .any(|p| p["kind"] == "agent" && p["id"] == "claude")
        })
    });
    let now = r.now;
    r.bo.send(
        CHAT,
        "@claude look at the docs",
        &["claude".into()],
        None,
        now,
    )
    .unwrap();
    r.until("the prompt waits for a folder", |r| {
        r.laptop
            .with_quiet(|m| Ok(m.waiting_for_folder(CHAT).len()))
            .unwrap()
            == 1
    });
    assert!(
        r.laptop.with_quiet(|m| Ok(m.turn_runs(CHAT))).unwrap(),
        "a prompt waiting to start is a turn"
    );
    r.host_on(&r.home.clone());
    assert!(
        r.laptop
            .with_quiet(|m| Ok(m.host_moves()))
            .unwrap()
            .is_empty(),
        "nothing moves while the turn waits to start"
    );
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, _| {
        asked.push(method.to_string());
        Err(Refusal::new("offline", "That computer did not answer."))
    });
    assert!(asked.is_empty(), "home was not asked: {asked:?}");
    assert!(r
        .laptop
        .with(|m| m.host_move_retire(CHAT, home, T0))
        .is_err());
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
}

/// A retirement the store cannot keep did not happen: the chat runs here as before, in memory and in the store, home
/// is sent nothing of it, and Bo goes on talking to the laptop.
#[test]
fn a_retirement_the_store_cannot_keep_leaves_the_chat_running_here() {
    let mut r = Rig::new();
    r.host_on(&r.home.clone());
    let full = "CREATE TRIGGER full_i BEFORE INSERT ON chats BEGIN SELECT RAISE(FAIL, 'disk full'); END;
                CREATE TRIGGER full_u BEFORE UPDATE ON chats BEGIN SELECT RAISE(FAIL, 'disk full'); END;";
    r.laptop.with_quiet(|m| m.db.test_sql(full)).unwrap();
    let (home, laptop) = (r.home.clone(), key(&r.laptop));
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home, laptop, method, &args).unwrap()
    });
    assert_eq!(asked, [PREPARE], "nothing of the chat was shipped");
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), None);
    let stored = r.laptop.with_quiet(|m| m.db.chats()).unwrap();
    let row = stored.iter().find(|c| c.chat_id == CHAT).unwrap();
    let saved: HostSaved = crate::json_from_str(&row.saved).unwrap();
    assert_eq!(saved.state, seq_peer::host::SavedState::Active);
    assert_eq!(saved.moving, None);
    (r.laptop)
        .with_quiet(|m| m.db.test_sql("DROP TRIGGER full_i; DROP TRIGGER full_u;"))
        .unwrap();
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    r.bo.send(CHAT, "still here", &[], None, r.now).unwrap();
    r.until("the laptop logs Bo's message", |r| head(&r.laptop) > before);
    let laptop = r.laptop.with_quiet(|m| Ok(m.key())).unwrap();
    assert_eq!(r.bo.joined_session(CHAT).unwrap().host(), laptop);
}

/// Home took the chat up but its answer never came, and the person removed home from their computers. Bo was not told
/// of the move while it waited, so the laptop takes the chat back: it runs there again, what Bo wrote meanwhile lands
/// there, removed home is asked nothing, and its copy reaches Bo never.
#[test]
fn a_chat_whose_new_host_is_removed_before_it_was_told_comes_back() {
    let mut r = Rig::new();
    let laptop = r.laptop.with_quiet(|m| Ok(m.key())).unwrap();
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(
        Rig::state(&r.home),
        Some(HostState::Active),
        "home took it up"
    );
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    r.bo.send(CHAT, "while it moves", &[], None, r.now).unwrap();
    r.run(200);
    assert_eq!(
        r.bo.joined_session(CHAT).unwrap().host(),
        laptop,
        "Bo is not told of a move home has not answered"
    );
    let now = r.now;
    (r.laptop)
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a computer that is no longer the person's")
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert!(r
        .laptop
        .with_quiet(|m| Ok(m.host_moves()))
        .unwrap()
        .is_empty());
    r.until("the laptop logs what Bo wrote meanwhile", |r| {
        head(&r.laptop) > before
    });
    let copy = head(&r.home);
    r.bo.send(CHAT, "after", &[], None, r.now).unwrap();
    r.until("the laptop logs it", |r| head(&r.laptop) > before + 1);
    let bo = r.bo.joined_session(CHAT).unwrap();
    assert_eq!(bo.host(), laptop);
    assert_eq!(bo.ended(), None);
    assert_eq!(bo.upto(), head(&r.laptop));
    assert_eq!(head(&r.home), copy, "home's copy takes nothing");
}

/// A chat taken back goes on to the host the person picked next, when that is another of their computers.
#[test]
fn a_chat_taken_back_moves_on_to_the_host_picked_next() {
    let mut r = Rig::new();
    let desk = r.third();
    let laptop = key(&r.laptop);
    let (home, desk_key) = (
        r.home.with_quiet(|m| Ok(m.key())).unwrap(),
        desk.with_quiet(|m| Ok(m.key())).unwrap(),
    );
    r.host_on(&r.home.clone());
    move_hosts(&r.laptop, &mut |_, method, args| match method {
        TAKE => Err(Refusal::new("offline", "That computer did not answer.")),
        _ => answer(&r.home, laptop, method, &args).unwrap(),
    });
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    let now = r.now;
    (r.laptop)
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    r.host_on(&desk);
    let to_desk = |r: &Rig| {
        let desk = desk.clone();
        move_hosts(&r.laptop, &mut |to, method, args| {
            assert_eq!(to, desk_key);
            answer(&desk, laptop, method, &args).expect("a move's method")
        });
    };
    to_desk(&r);
    to_desk(&r);
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: desk_key })
    );
    assert_eq!(Rig::state(&desk), Some(HostState::Active));
    r.until("Bo follows the chat to the desk", |r| {
        r.bo.joined_session(CHAT)
            .is_some_and(|s| s.host() == desk_key)
    });
}

/// A computer that took up a move the laptop then took back holds a copy no member follows. Home's stale copy never
/// replaces the laptop's live chat (the laptop refuses its move, and Bo stays on the laptop); once the laptop moves
/// the chat to home again, home drops its stale copy (replacing the old refusal that stranded the chat) and takes the
/// fresh move.
#[test]
fn a_copy_of_a_move_taken_back_never_replaces_the_chat_either_way() {
    let mut r = Rig::new();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // As when home was removed and linked again: the laptop took the move back.
    r.laptop.with(|m| m.host_move_back(CHAT)).unwrap();
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    // Home's copy asked to move to the laptop: refused, and the laptop's chat is as it was.
    r.host_on(&r.laptop.clone());
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    let laptop_peers = r.laptop.clone();
    let mut home_asked = vec![];
    move_hosts(&r.home, &mut |_, method, args| {
        home_asked.push(method.to_string());
        answer(&laptop_peers, home, method, &args).unwrap()
    });
    assert_eq!(
        home_asked,
        [PREPARE],
        "home's stale copy never asks laptop to drop"
    );
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    r.bo.send(CHAT, "still on the laptop", &[], None, r.now)
        .unwrap();
    r.until("the laptop logs it", |r| head(&r.laptop) > before);
    assert_eq!(r.bo.joined_session(CHAT).unwrap().host(), laptop);
    // Moving the real chat from laptop to home drops home's stale copy and succeeds.
    r.host_on(&r.home.clone());
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert!(
        asked.starts_with(&[
            PREPARE.to_string(),
            DROP.to_string(),
            PREPARE.to_string(),
            TAKE.to_string()
        ]),
        "{asked:?}"
    );
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

/// Until the laptop hands the team's move over, home holds the team as the chat came with it, naming the laptop for
/// Alex. Home moves the chat it just took nowhere, on that team or after it.
#[test]
fn a_team_chat_just_taken_is_never_moved_back_on_the_team_it_came_with() {
    let mut r = Rig::new();
    r.team();
    r.host_on(&r.home.clone());
    r.move_to_home();
    let home = key(&r.home);
    assert_eq!(
        place(&r.home),
        Some(key(&r.laptop)),
        "the team it came with"
    );
    let stay = |r: &Rig| {
        move_hosts(&r.home, &mut |_, method, _| {
            panic!("home asked {method}: it moves a chat it just took")
        })
    };
    stay(&r);
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    stay(&r);
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
}

/// A move going on asks the new host again whether it takes a team chat's chain: a computer that runs an older build by
/// now is shipped none of the chat, and the move goes on once it says it can.
#[test]
fn a_team_chat_move_going_on_asks_again_for_a_computer_that_takes_its_team() {
    let mut r = Rig::new();
    r.team();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(&r.laptop, &mut |_, method, args| match method {
        TAKE => Err(Refusal::new("offline", "That computer did not answer.")),
        _ => answer(&home_peers, laptop, method, &args).unwrap(),
    });
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        if args["chat"] == TEAM_CHAT {
            asked.push(method.to_string());
        }
        match method {
            // As an older build answers: it says nothing of a team.
            PREPARE => Ok(json!({ "ok": true })),
            _ => answer(&home_peers, laptop, method, &args).unwrap(),
        }
    });
    assert_eq!(asked, [PREPARE], "nothing of the team chat was shipped");
    assert_eq!(state_of(&r.home, TEAM_CHAT), None);
    move_hosts(&r.laptop, &mut |_, method, args| {
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(place(&r.laptop), Some(home));
}

/// A team chat's move waits on home while another of the team's chats takes the team to the desk. Told now, it would
/// run on home with the team on the desk: it is taken back instead, runs on the laptop again, and follows the team to
/// the desk, Bo with it.
#[test]
fn a_team_chat_move_the_team_left_behind_is_taken_back_and_follows_the_team() {
    let mut r = Rig::new();
    r.team();
    // Chats move in the order of their ids: this one before the team chat.
    const OPS: &str = "t0";
    let now = r.now;
    (r.laptop)
        .with(|m| m.host_chat(OPS, "Ops", None, &[], Mode::Ask, Some("acme"), now))
        .unwrap();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    // Home takes the team chat up but its answer never comes, and turns the other team chat down.
    move_hosts(&r.laptop, &mut |_, method, args| {
        if args["chat"] == OPS {
            return Err(Refusal::new("refused", "Not now."));
        }
        match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        }
    });
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    r.host_on(&desk);
    let ask = |r: &Rig, home_answers: bool| {
        let (home, desk) = (r.home.clone(), desk.clone());
        move_hosts(&r.laptop, &mut |to, method, args| match to {
            k if k == desk_key => answer(&desk, laptop, method, &args).unwrap(),
            _ if home_answers => answer(&home, laptop, method, &args).unwrap(),
            _ => Err(Refusal::new("offline", "That computer did not answer.")),
        });
    };
    // The desk becomes the host while home is away: the other team chat takes the team there.
    ask(&r, false);
    assert_eq!(place(&r.laptop), Some(desk_key));
    ask(&r, true);
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(r.bo.joined_session(TEAM_CHAT).unwrap().host(), laptop);
    ask(&r, true);
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: desk_key })
    );
    r.until("Bo follows the team chat to the desk", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == desk_key)
    });
    assert_eq!(place(&desk), Some(desk_key));
}

/// The release and the team op are stored in one write. A write that fails keeps neither, and the next keeps both, even
/// with home removed meanwhile: the team the laptop keeps names the computer the chat runs on.
#[test]
fn a_team_chat_move_is_told_with_its_team_op_in_one_write() {
    let mut r = Rig::new();
    r.team();
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    let full = "CREATE TRIGGER teams_i BEFORE INSERT ON kv WHEN NEW.key = 'teams' BEGIN SELECT RAISE(FAIL, 'disk full'); END;
                CREATE TRIGGER teams_u BEFORE UPDATE ON kv WHEN NEW.key = 'teams' BEGIN SELECT RAISE(FAIL, 'disk full'); END;";
    r.laptop.with_quiet(|m| m.db.test_sql(full)).unwrap();
    r.move_to_home();
    (r.laptop)
        .with_quiet(|m| m.db.test_sql("DROP TRIGGER teams_i; DROP TRIGGER teams_u;"))
        .unwrap();
    let now = r.now;
    (r.laptop)
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a computer that is no longer the person's")
    });
    r.run(3);
    restart(&r.laptop, &r.net, r.now);
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(
        place(&r.laptop),
        Some(home),
        "the team names where the chat runs"
    );
}

/// Cy's code to the team was let in on the laptop, but no chain reached her before the team moved home with its chat.
/// She takes the chain from the laptop's hand-over (the laptop ran it before the move), and later ones from home.
#[test]
fn a_teammate_let_in_before_the_team_moved_takes_it_after() {
    let mut r = Rig::new();
    r.team();
    r.cy = Some(machine(&r.net, "Cy"));
    r.join(true);
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Cy takes the team from the laptop", |r| {
        (r.teammate(true).teams.get("acme"))
            .is_some_and(|l| l.team().owner().map(|o| o.key) == Some(home))
    });
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    r.home.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Cy has the team as home changed it", |r| {
        (r.teammate(true).team_view()).is_some_and(|v| v["name"] == "Acme Inc")
    });
}

/// While it hands the team's move over, the laptop follows the team as home changes it: someone home removes from the
/// team is no teammate of the laptop's either. The hand-over ends a while after the move, and the laptop lets the team
/// go.
#[test]
fn the_computer_a_team_moved_from_follows_it_then_lets_it_go() {
    let mut r = Rig::new();
    r.team();
    r.cy = Some(machine(&r.net, "Cy"));
    r.enroll(true);
    let (home, cy) = (key(&r.home), r.teammate(true).key());
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    let remove = json!({ "op": "remove", "member_id": cy.to_hex() });
    let now = r.now;
    r.home.with(|m| m.team_op(&remove, now)).unwrap();
    let trusted = |r: &Rig| {
        (r.laptop)
            .with_quiet(|m| Ok(m.social.teammates().iter().any(|t| t.key == cy)))
            .unwrap()
    };
    r.until("the laptop no longer counts Cy a teammate", |r| !trusted(r));
    r.now = crate::peers::commands::now_ms() + crate::peers::teams::HAND_OVER_MS;
    r.run(2);
    let held = (r.laptop)
        .with_quiet(|m| Ok(m.teams.contains_key("acme")))
        .unwrap();
    assert!(!held, "the hand-over is over");
}

/// Each teammate answers the chain with how much of it they hold: once Bo and Cy both hold the moved chain, the laptop
/// is done handing the move over and lets the team go, long before the hand-over's bound, and home counts both caught up.
#[test]
fn the_hand_over_ends_once_every_teammate_has_caught_up() {
    let mut r = Rig::new();
    r.team();
    r.cy = Some(machine(&r.net, "Cy"));
    r.enroll(true);
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    let owner = |m: &Machine| (m.teams.get("acme")).and_then(|l| l.team().owner().map(|o| o.key));
    r.until("Bo and Cy take the moved team", |r| {
        [false, true]
            .iter()
            .all(|&cy| owner(r.teammate(cy)) == Some(home))
    });
    // Home's next sends reach them, and they answer home; home tells the laptop.
    for _ in 0..3 {
        r.now += crate::peers::teams::TEAM_RESEND_MS;
        r.run(20);
    }
    let held = |p: &Peers| p.with_quiet(|m| Ok(m.teams.contains_key("acme"))).unwrap();
    assert!(!held(&r.laptop), "the laptop let the team go");
    let ends = (r.home.with_quiet(|m| Ok(m.team_view())).unwrap()).unwrap()["hand_over_ends_at"]
        .as_i64()
        .expect("home says when the hand-over's bound is");
    assert!(r.now < ends, "the hand-over ended before its bound");
    let view = r.home.with_quiet(|m| Ok(m.team_view())).unwrap().unwrap();
    let people = view["people"].as_array().unwrap();
    assert_eq!(people.len(), 3, "{view}");
    assert!(people.iter().all(|p| p["caught_up"] == true), "{view}");
}

/// Bo stays out of the laptop's reach: the laptop keeps handing the move over, past many resends, until the bound, and
/// home counts Bo behind (and Cy, who took the moved chain, caught up).
#[test]
fn the_hand_over_stays_up_to_its_bound_while_a_teammate_is_behind() {
    let mut r = Rig::new();
    r.team();
    r.cy = Some(machine(&r.net, "Cy"));
    r.enroll(true);
    let (laptop, home, bo, cy) = (
        key(&r.laptop),
        key(&r.home),
        r.bo.key(),
        r.teammate(true).key(),
    );
    r.net.cut(laptop, bo);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    let caught_up = |r: &Rig, k: KeyId| {
        let view = r.home.with_quiet(|m| Ok(m.team_view())).unwrap().unwrap();
        let people = view["people"].as_array().unwrap().clone();
        people
            .iter()
            .find(|p| p["key"] == k.to_hex())
            .map(|p| p["caught_up"].clone())
    };
    for _ in 0..3 {
        r.now += crate::peers::teams::TEAM_RESEND_MS;
        r.run(20);
    }
    assert_eq!(
        caught_up(&r, cy),
        Some(json!(true)),
        "home counts Cy caught up"
    );
    let held = |p: &Peers| p.with_quiet(|m| Ok(m.teams.contains_key("acme"))).unwrap();
    assert!(
        held(&r.laptop),
        "the laptop still hands the move over to Bo"
    );
    assert_eq!(caught_up(&r, bo), Some(json!(false)));
    r.now = crate::peers::commands::now_ms() + crate::peers::teams::HAND_OVER_MS;
    r.run(2);
    assert!(!held(&r.laptop), "the hand-over ends at its bound");
    assert_eq!(
        caught_up(&r, bo),
        Some(json!(false)),
        "home still counts Bo behind"
    );
}

/// Bo is out of the laptop's reach while the team moves home, and back within the hand-over: the laptop, the host he
/// holds, hands him the moved chain, and he takes the team from home from then on.
#[test]
fn a_teammate_reached_during_the_hand_over_follows_the_team_to_the_new_host() {
    let mut r = Rig::new();
    r.team();
    let (laptop, home, bo) = (key(&r.laptop), key(&r.home), r.bo.key());
    r.net.cut(laptop, bo);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    let owner = |r: &Rig| (r.bo.teams.get("acme")).and_then(|l| l.team().owner().map(|o| o.key));
    assert_eq!(owner(&r), Some(laptop), "Bo has not heard of the move yet");
    r.net.mend(laptop, bo);
    r.now += crate::peers::teams::TEAM_RESEND_MS;
    r.until("Bo takes the moved team from the laptop", |r| {
        owner(r) == Some(home)
    });
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    r.home.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo has the team as home changed it", |r| {
        (r.bo.team_view()).is_some_and(|v| v["name"] == "Acme Inc")
    });
}

/// Bo is out of the laptop's reach for the whole hand-over, and the laptop lets the team go. Home is no key Bo trusts
/// (a former host of the team could fork its chain as well as home extends it), so Bo keeps the chain he holds even
/// once he follows the moved chat to home. A new team code from home brings him its chain: he is in it already, so the
/// yes adds nothing to it, and home's later changes, after a restart too, reach him.
#[test]
fn a_teammate_out_of_reach_for_the_whole_hand_over_takes_the_team_again_with_a_new_code() {
    let mut r = Rig::new();
    r.team();
    let (laptop, home, bo) = (key(&r.laptop), key(&r.home), r.bo.key());
    r.net.cut(laptop, bo);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home runs the team", |r| place(&r.home) == Some(home));
    r.now = crate::peers::commands::now_ms() + crate::peers::teams::HAND_OVER_MS;
    r.run(2);
    assert!(
        !(r.laptop)
            .with_quiet(|m| Ok(m.teams.contains_key("acme")))
            .unwrap(),
        "the laptop let the team go"
    );
    r.net.mend(laptop, bo);
    r.until("Bo follows the team chat to home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
    for _ in 0..3 {
        r.now += crate::peers::teams::TEAM_RESEND_MS;
        r.run(20);
    }
    assert_eq!(
        (r.bo.teams.get("acme")).and_then(|l| l.team().owner().map(|o| o.key)),
        Some(laptop),
        "Bo takes no chain from a key he does not trust"
    );
    let entries = |p: &Peers| {
        p.with_quiet(|m| Ok(m.teams.get("acme").map(|l| l.entries().len())))
            .unwrap()
    };
    let held = entries(&r.home);
    let now = r.now;
    let into = json!({ "into": "team", "team_id": "acme", "role": "member" });
    let made = (r.home)
        .with(|m| m.create_invite("invitation", Some(into), false, None, now))
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    let maker = r.home.clone();
    let redeemed = (r.bo)
        .redeem_blocking(&code, true, now, || {
            maker.with_quiet(|m| m.pump(now)).unwrap()
        })
        .unwrap();
    assert_eq!(redeemed["reply"], "pending", "{redeemed}");
    r.run(3);
    let joins = r.home.with_quiet(|m| Ok(m.pending_joins())).unwrap();
    let req = joins[0]["request"].as_str().unwrap().to_string();
    let now = r.now;
    r.home
        .with(|m| m.approve_join(&req, true, now))
        .expect("the yes to someone in the team already");
    assert_eq!(entries(&r.home), held, "nothing is added for someone in it");
    r.now += REDEEM_RETRY_MS;
    r.until("Bo hears the yes", |r| {
        r.bo.expected_teams.contains_key("acme")
    });
    // The chain home sent with its yes came before it was waited for: the next one is taken.
    r.now += crate::peers::teams::TEAM_RESEND_MS;
    r.until("Bo takes the team from home", |r| {
        (r.bo.teams.get("acme")).and_then(|l| l.team().owner().map(|o| o.key)) == Some(home)
    });
    restart(&r.home, &r.net, r.now);
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    r.home.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo has the team as home changed it", |r| {
        (r.bo.team_view()).is_some_and(|v| v["name"] == "Acme Inc")
    });
}

/// A yes whose enrollment the team refuses (it names another code) changes nothing: the code's invite is not left in
/// the chain the laptop holds, stores and sends, and the next change still extends what Bo holds.
#[test]
fn a_team_enrollment_the_team_refuses_leaves_the_chain_as_it_was() {
    use seq_peer::code::CodeKind;
    use seq_peer::codes::{Admission, Target};
    let mut r = Rig::new();
    r.team();
    let entries = |p: &Peers| {
        p.with_quiet(|m| Ok(m.teams.get("acme").map(|l| l.entries().to_vec())))
            .unwrap()
    };
    let held = entries(&r.laptop);
    let zed = seq_peer::Identity::from_seed(&[7; 32]);
    let op = TeamOp::Enroll {
        id: "zed".into(),
        name: "Zed".into(),
        code: "another code".into(),
    };
    let enroll = TeamLog::request(&zed, "acme", op, r.now);
    let a = Admission {
        code: "c9".into(),
        kind: CodeKind::Invitation,
        target: Some(Target::Team {
            team_id: "acme".into(),
            name: "Acme".into(),
            role: seq_peer::TeamRole::Member,
        }),
        key: zed.key(),
        person_id: "zed".into(),
        name: "Zed".into(),
        addr: None,
        card: enroll.clone(),
        enroll: Some(enroll),
        team_secret: Some("this code".into()),
    };
    let now = r.now;
    assert!(r.laptop.with(|m| m.enroll(a, now)).is_err());
    assert_eq!(
        entries(&r.laptop),
        held,
        "the refused yes left nothing behind"
    );
    restart(&r.laptop, &r.net, r.now);
    assert_eq!(entries(&r.laptop), held, "and stored nothing");
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    r.laptop.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo has the team as the laptop changed it", |r| {
        (r.bo.team_view()).is_some_and(|v| v["name"] == "Acme Inc")
    });
}

/// A team chat retired on the laptop with its move still held keeps the team chain past the hand-over window until
/// that chat's move finishes.
#[test]
fn a_held_team_chat_move_keeps_the_team_past_the_hand_over_window() {
    let mut r = Rig::new();
    r.team();
    const OPS: &str = "t0";
    let now = r.now;
    (r.laptop)
        .with(|m| m.host_chat(OPS, "Ops", None, &[], Mode::Ask, Some("acme"), now))
        .unwrap();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    // Move OPS completely (moves the team to home), but stall TEAM_CHAT with its move held.
    move_hosts(&r.laptop, &mut |_, method, args| {
        if args["chat"] == TEAM_CHAT && method == TAKE {
            return Err(Refusal::new("offline", "That computer did not answer."));
        }
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(place(&r.laptop), Some(home));
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    // Past the hand-over window, the laptop still keeps the team while TEAM_CHAT's move is held.
    r.now = crate::peers::commands::now_ms() + crate::peers::teams::HAND_OVER_MS;
    r.run(2);
    assert!(
        (r.laptop)
            .with_quiet(|m| Ok(m.teams.contains_key("acme")))
            .unwrap(),
        "held move keeps the team chain"
    );
    // Once TEAM_CHAT finishes moving, the laptop lets the team go.
    r.move_to_home();
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    r.run(2);
    assert!(
        !(r.laptop)
            .with_quiet(|m| Ok(m.teams.contains_key("acme")))
            .unwrap(),
        "team chain is dropped once no team chat is active or held"
    );
}

/// When storing the release and team op fails, the unpersisted team chain is not sent until a write succeeds.
#[test]
fn an_unpersisted_team_move_is_not_sent_before_it_is_stored() {
    let mut r = Rig::new();
    r.team();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    let full = "CREATE TRIGGER teams_i BEFORE INSERT ON kv WHEN NEW.key = 'teams' BEGIN SELECT RAISE(FAIL, 'disk full'); END;
                CREATE TRIGGER teams_u BEFORE UPDATE ON kv WHEN NEW.key = 'teams' BEGIN SELECT RAISE(FAIL, 'disk full'); END;";
    r.laptop.with_quiet(|m| m.db.test_sql(full)).unwrap();
    r.move_to_home();
    r.run(3);
    assert_eq!(
        place(&r.home),
        Some(laptop),
        "unpersisted team move must not be sent before disk write succeeds"
    );
    (r.laptop)
        .with_quiet(|m| m.db.test_sql("DROP TRIGGER teams_i; DROP TRIGGER teams_u;"))
        .unwrap();
    r.run(3);
    r.until("home receives the team once stored", |r| {
        place(&r.home) == Some(home)
    });
}

/// The app of machine `m` quits and starts again on the same store and key.
fn start_again(m: &mut Machine, net: &MemNetwork, name: &str, now: i64) -> R<()> {
    use seq_peer::id::KeyVault as _;
    m.shutdown();
    let vault = MemVault::default();
    vault.store(seq_peer::id::MACHINE_KEY_LABEL, &m.identity().secret_seed())?;
    let db = std::mem::replace(&mut m.db, PeerDb::memory()?);
    let net = net.clone();
    let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
    *m = Machine::with_db(db, &vault, name, f, now)?;
    Ok(())
}

/// Bo's app starts again after the move, with the laptop gone for good: his network has forgotten every address, and
/// he still reaches home, which he never met, from where the move said it is.
#[test]
fn the_friend_still_reaches_the_new_host_after_starting_again() {
    let mut r = Rig::new();
    let key = |p: &Peers| p.with_quiet(|m| Ok(m.key())).unwrap();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    r.run(10);
    r.net.cut(laptop, r.bo.key());
    start_again(&mut r.bo, &r.net, "Bo", r.now).unwrap();
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let moved = head(&r.home);
    r.bo.send(CHAT, "after a restart", &[], None, r.now)
        .unwrap();
    r.until("home logs Bo's message", |r| head(&r.home) > moved);
}

/// Home took the chat up but its answer was lost, home was removed, the laptop took the move back and kept running the
/// chat, and then the person linked home again and picked it as host: home drops its stale copy and the chat moves
/// there, Bo with it.
#[test]
fn a_chat_moves_to_a_computer_removed_and_linked_again_after_its_move_was_taken_back() {
    let mut r = Rig::new();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Home is removed from the person's computers and the laptop takes the move back.
    let now = r.now;
    (r.laptop)
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a computer that is no longer the person's")
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
            .unwrap()
    };
    let before = head(&r.laptop);
    r.bo.send(CHAT, "while home was gone", &[], None, r.now)
        .unwrap();
    r.until("the laptop logs Bo's message", |r| head(&r.laptop) > before);
    // Restart the laptop to prove taking the move back is remembered across restarts.
    restart(&r.laptop, &r.net, r.now);
    // The person links home back into their circle and picks it as the host.
    let entries = r
        .laptop
        .with_quiet(|m| {
            let mut c = m.social.circle().unwrap().clone();
            c.add(m.identity(), home, "Home", now + 100).unwrap();
            let e = c.entries().to_vec();
            assert!(m.social.set_circle(&e));
            m.sync_links();
            m.save_devices()?;
            Ok(e)
        })
        .unwrap();
    r.home
        .with_quiet(|m| {
            assert!(m.social.set_circle(&entries));
            m.sync_links();
            m.save_devices()
        })
        .unwrap();
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home }),
        "the chat moved to home once its stale copy was dropped"
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    let moved = head(&r.home);
    r.bo.send(CHAT, "on home now", &[], None, r.now).unwrap();
    r.until("home logs Bo's message", |r| head(&r.home) > moved);
}

/// A copy that a member followed (even before sending anything, and across a restart) or that sequenced an entry past
/// the move is never dropped by `host_move_drop`.
#[test]
fn a_copy_members_follow_or_that_ran_on_is_never_dropped() {
    // Part 1: Bo followed home; home refuses drop both live and after a restart.
    let mut r = Rig::new();
    let (home, laptop, bo_key) = (key(&r.home), key(&r.laptop), r.bo.key());
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo follows the chat home and connects", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
            && r.home
                .with_quiet(|m| Ok(m.hosted(CHAT).is_some_and(|s| s.is_online(&bo_key))))
                .unwrap()
    });
    let refused = answer(&r.home, laptop, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    restart(&r.home, &r.net, r.now);
    let refused = answer(&r.home, laptop, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));

    // Part 2: home took the move up with a lost answer, then sequenced an entry of its own.
    let r = Rig::new();
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    r.home
        .with(|m| {
            m.with_host(CHAT, |s, sink| s.local_text("ran here", &[], sink, T0))?
                .map_err(|e| format!("{e:?}"))?;
            Ok(())
        })
        .unwrap();
    let refused = answer(&r.home, laptop, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

/// A computer that is not one of the person's own computers (or a circle computer that did not move the chat here)
/// never drops a copy.
#[test]
fn a_computer_not_the_persons_never_drops_a_copy() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, desk_key, bo_key) = (key(&r.laptop), key(&desk), r.bo.key());
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // A friend outside the circle is forbidden.
    let refused = answer(&r.home, bo_key, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "forbidden");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Another circle computer that did not move the chat here is refused.
    let refused = answer(&r.home, desk_key, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Once home removes the laptop from its circle, the laptop is forbidden too.
    let now = r.now;
    (r.home)
        .with(|m| m.unlink(&laptop.to_hex(), now).map(|_| ()))
        .unwrap();
    let refused = answer(&r.home, laptop, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "forbidden");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

/// Even when the real host previously took the chat over from `home` while members were offline (so both copies end in
/// a `MoveHost` with no member acked), `home`'s stale copy never drops the real host's chat, while the real host (which
/// recorded taking its move back) drops `home`'s stale copy and completes the move.
#[test]
fn a_stale_copy_never_drops_the_real_chat_even_after_a_move_back() {
    let r = Rig::new();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.net.cut(laptop, r.bo.key());
    r.net.cut(home, r.bo.key());
    // Move 1: laptop -> home, then Move 2: home -> laptop (Bo offline throughout).
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.host_on(&r.laptop.clone());
    let laptop_peers = r.laptop.clone();
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&laptop_peers, home, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(
        Rig::state(&r.home),
        Some(HostState::Retired { host: laptop })
    );
    // Move 3: laptop -> home, answer lost, laptop takes it back.
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    r.laptop.with(|m| m.host_move_back(CHAT)).unwrap();
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Home's stale copy asked to move to laptop: must not drop laptop's real chat.
    r.host_on(&r.laptop.clone());
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&laptop_peers, home, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    // Laptop's real chat moves to home: drops home's stale copy (matching the undone move's seq) and succeeds.
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

/// After the same chat has moved both ways, a stale copy that sequenced a message of its own must not make the real
/// host drop its live chat. The caller has no undone-move record in this direction, and the real host has one for the
/// caller, so both sides refuse the drop.
#[test]
fn a_stale_copy_that_ran_on_never_drops_the_real_chat_after_a_move_back() {
    let r = Rig::new();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.net.cut(laptop, r.bo.key());
    r.net.cut(home, r.bo.key());
    // Move laptop -> home -> laptop while Bo is offline.
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.host_on(&r.laptop.clone());
    let laptop_peers = r.laptop.clone();
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&laptop_peers, home, method, &args).unwrap()
    });
    // Move laptop -> home with the last answer lost, then take it back on the laptop.
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    r.laptop.with(|m| m.host_move_back(CHAT)).unwrap();
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    r.home
        .with(|m| {
            m.with_host(CHAT, |s, sink| {
                s.local_text("stale copy ran", &[], sink, T0)
            })?
            .map_err(|e| format!("{e:?}"))?;
            Ok(())
        })
        .unwrap();
    let before = r
        .laptop
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
        .unwrap();

    // The stale copy has no undone-move record, but its kept log proves it previously took this chat from the laptop.
    r.host_on(&r.laptop.clone());
    let mut asked = vec![];
    move_hosts(&r.home, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&laptop_peers, home, method, &args).unwrap()
    });
    assert_eq!(asked, [PREPARE], "the stale copy never asks for a drop");
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    let after = r
        .laptop
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
        .unwrap();
    assert_eq!(after, before, "the live chat was not replaced");

    // Even a direct request cannot make the real host drop the chat it took back from this caller.
    let refused = answer(&r.laptop, home, DROP, &json!({ "chat": CHAT }))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    let head = r
        .laptop
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
        .unwrap();
    assert_eq!(head, before);
}

/// A drop recorded for one move cannot drop a copy at another log entry. The matching entry still can be dropped.
#[test]
fn a_drop_with_the_wrong_log_entry_is_refused() {
    let r = Rig::new();
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    let head = r
        .home
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().head()))
        .unwrap();
    let refused = answer(
        &r.home,
        laptop,
        DROP,
        &json!({ "chat": CHAT, "seq": head + 1 }),
    )
    .unwrap()
    .unwrap_err();
    assert_eq!(refused.code, "already_hosted");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));

    let dropped = answer(&r.home, laptop, DROP, &json!({ "chat": CHAT, "seq": head }))
        .unwrap()
        .unwrap();
    assert_eq!(dropped["dropped"], true);
    assert_eq!(Rig::state(&r.home), None);
}

/// A move taken back by a previous build has no undone-move record: a provably stale copy is dropped without `seq`.
#[test]
fn a_stale_copy_without_an_undone_record_is_dropped_without_a_seq() {
    let r = Rig::new();
    let (home, laptop) = (key(&r.home), key(&r.laptop));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    move_hosts(
        &r.laptop,
        &mut |_, method, args| match answer(&home_peers, laptop, method, &args).unwrap() {
            Ok(v) if v["done"] == true => {
                Err(Refusal::new("offline", "That computer did not answer."))
            }
            a => a,
        },
    );
    r.laptop.with(|m| m.host_move_back(CHAT)).unwrap();
    r.laptop.with(|m| m.clear_move_undone(CHAT, home)).unwrap();
    let mut drops = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == DROP {
            drops.push(args.clone());
        }
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(drops, [json!({ "chat": CHAT })]);
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
}

fn lost(a: Result<Value, Refusal>) -> Result<Value, Refusal> {
    match a {
        Ok(v) if v["done"] == true => Err(Refusal::new("offline", "That computer did not answer.")),
        a => a,
    }
}

fn said(p: &Peers) -> Vec<String> {
    let mut v = p
        .with_quiet(|m| {
            Ok(m.history(CHAT, 10_000)?
                .iter()
                .filter(|h| h["kind"] == "message")
                .filter_map(|h| h["text"].as_str().map(str::to_string))
                .collect::<Vec<_>>())
        })
        .unwrap();
    v.sort();
    v
}

fn say(p: &Peers, text: &str) {
    p.with(|m| {
        m.with_host(CHAT, |s, sink| s.local_text(text, &[], sink, T0))?
            .map_err(|e| format!("{e:?}"))?;
        Ok(())
    })
    .unwrap();
}

fn head_of(p: &Peers) -> Option<u64> {
    p.with_quiet(|m| Ok(m.hosted(CHAT).map(HostSession::head)))
        .unwrap()
}

/// Set up an older fork on the desk while the live chat, with two messages the desk lacks, has moved to home.
/// Return the fork point.
fn fork_setup(r: &mut Rig, desk: &Peers) -> u64 {
    let (laptop, home, desk_key, bo) = (key(&r.laptop), key(&r.home), key(desk), r.bo.key());
    let (desk_peers, home_peers) = (desk.clone(), r.home.clone());
    r.net.cut(laptop, bo);
    r.net.cut(home, bo);
    r.net.cut(desk_key, bo);
    // The desk takes the chat up, its answer is lost, the person removes it, and the laptop takes the move back.
    r.host_on(desk);
    move_hosts(&r.laptop, &mut |_, method, args| {
        lost(answer(&desk_peers, laptop, method, &args).unwrap())
    });
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: desk_key })
    );
    assert_eq!(Rig::state(desk), Some(HostState::Active));
    let now = r.now;
    r.laptop
        .with(|m| m.unlink(&desk_key.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a computer that is no longer the person's")
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    let fork_at = head_of(&r.laptop).unwrap();
    // The chat goes on on the laptop while the desk is away.
    say(&r.laptop, "first while the desk was away");
    say(&r.laptop, "second while the desk was away");
    assert_eq!(head_of(&r.laptop), Some(fork_at + 2));
    // The chat moves to home and the move completes.
    r.host_on(&r.home);
    r.move_to_home();
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert_eq!(head_of(&r.home), Some(fork_at + 3));
    let texts = said(&r.home);
    assert_eq!(
        texts,
        [
            "first while the desk was away",
            "second while the desk was away"
        ]
    );
    // The desk's older copy cannot move directly to home either.
    move_hosts(desk, &mut |_, method, args| {
        answer(&home_peers, desk_key, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert_eq!(head_of(&r.home), Some(fork_at + 3));
    fork_at
}

/// A move back is a continuation even when the new host has trimmed every entry the retired copy still keeps. The
/// retired copy names the incoming host, so there is no earlier entry a comparison could reject.
#[test]
fn a_move_back_continues_when_the_new_host_has_trimmed_the_log() {
    let r = Rig::new();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home);
    r.move_to_home();
    let moved = head_of(&r.laptop).unwrap();
    for i in 0..seq_peer::host::LOG_KEEP {
        say(&r.home, &format!("line {i}"));
    }
    assert_eq!(
        head_of(&r.home),
        Some(moved + seq_peer::host::LOG_KEEP as u64)
    );
    let incoming_first = r
        .home
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().log_after(0).first().unwrap().seq))
        .unwrap();
    assert!(
        incoming_first > moved,
        "the logs have no overlapping entry: first {incoming_first}, retired head {moved}"
    );
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    r.host_on(&r.laptop);
    // Build the same bundle directly: the test-only part cap is deliberately smaller than a full kept log.
    let text = r
        .home
        .with(|m| {
            m.with_host(CHAT, |s, _| s.move_host(laptop, None, T0))?
                .map_err(|e| format!("{e:?}"))?;
            let (saved, log) = m.hosted(CHAT).unwrap().move_save();
            crate::json_to_string(&Bundle {
                saved,
                log,
                meta: ChatMeta::default(),
                team: None,
                ws_invites: Vec::new(),
                codes: Vec::new(),
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();
    r.laptop
        .with(|m| m.take_up(home, CHAT, &text, T0).map_err(|e| e.message))
        .unwrap();
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(
        Rig::state(&r.home),
        Some(HostState::Retired { host: laptop })
    );
    assert_eq!(
        head_of(&r.laptop),
        Some(moved + seq_peer::host::LOG_KEEP as u64 + 1)
    );
}

/// An older fork must not replace a retired copy and then make the live host drop its newer history through a no-seq
/// drop meant for moves taken back by older builds.
#[test]
fn an_older_fork_never_makes_the_live_host_drop_its_chat() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    let (home_peers, laptop_peers) = (r.home.clone(), r.laptop.clone());
    let fork_at = fork_setup(&mut r, &desk);
    let live_texts = said(&r.home);
    // Link the desk again and pick the laptop. Its retired copy is newer than the desk's older fork.
    r.circle();
    r.host_on(&r.laptop);
    move_hosts(&desk, &mut |_, method, args| {
        answer(&laptop_peers, desk_key, method, &args).unwrap()
    });
    // Pick home again. An accepted older fork would now ask home to drop the live chat without a seq.
    r.host_on(&r.home);
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert_eq!(head_of(&r.home), Some(fork_at + 3));
    assert_eq!(said(&r.home), live_texts, "home lost its newer messages");
    assert!(!asked.contains(&DROP.to_string()), "no drop requested");
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home }),
        "the older fork never replaced the retired copy"
    );
    assert_eq!(said(&r.laptop), live_texts);
}

/// The chat went laptop, home, desk. The desk's move to the laptop is taken back by a build that kept no record of it.
/// The laptop spoke for the owner before any move but never moved the chat to the desk, so the desk still asks the
/// laptop to drop its stale copy and the move goes on.
#[test]
fn a_take_back_without_a_record_drops_the_copy_of_an_earlier_host_that_never_moved_here() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    r.host_on(&r.home);
    r.move_to_home();
    r.host_on(&desk);
    let (desk_peers, laptop_peers) = (desk.clone(), r.laptop.clone());
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&desk_peers, home, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&desk), Some(HostState::Active));
    r.host_on(&r.laptop);
    move_hosts(&desk, &mut |_, method, args| {
        lost(answer(&laptop_peers, desk_key, method, &args).unwrap())
    });
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    desk.with(|m| m.host_move_back(CHAT)).unwrap();
    desk.with(|m| m.clear_move_undone(CHAT, laptop)).unwrap();
    assert_eq!(Rig::state(&desk), Some(HostState::Active));
    let mut drops = vec![];
    move_hosts(&desk, &mut |_, method, args| {
        if method == DROP {
            drops.push(args.clone());
        }
        answer(&laptop_peers, desk_key, method, &args).unwrap()
    });
    assert_eq!(drops, [json!({ "chat": CHAT })]);
    assert_eq!(Rig::state(&desk), Some(HostState::Retired { host: laptop }));
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
}

/// The desk's chat moving `to`, as the bundle the move ships (the test-only part cap is smaller than a full kept log).
fn bundle_to(p: &Peers, to: KeyId) -> String {
    p.with(|m| {
        m.with_host(CHAT, |s, _| s.move_host(to, None, T0))?
            .map_err(|e| format!("{e:?}"))?;
        let (saved, log) = m.hosted(CHAT).unwrap().move_save();
        crate::json_to_string(&Bundle {
            saved,
            log,
            meta: ChatMeta::default(),
            team: None,
            ws_invites: Vec::new(),
            codes: Vec::new(),
        })
        .map_err(|e| e.to_string())
    })
    .unwrap()
}

/// The chat went laptop, home, desk, and ran on the desk until its kept log no longer reaches the laptop's retired
/// copy. The laptop's copy names home, not the desk, yet the desk's move back to the laptop is taken.
#[test]
fn a_chat_moved_through_a_third_computer_comes_back_after_its_log_is_trimmed() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    r.host_on(&r.home);
    r.move_to_home();
    let moved = head_of(&r.laptop).unwrap();
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    r.host_on(&desk);
    let desk_peers = desk.clone();
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&desk_peers, home, method, &args).unwrap()
    });
    assert_eq!(
        Rig::state(&r.home),
        Some(HostState::Retired { host: desk_key })
    );
    for i in 0..seq_peer::host::LOG_KEEP {
        say(&desk, &format!("line {i}"));
    }
    let first = desk
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().log_after(0).first().unwrap().seq))
        .unwrap();
    assert!(first > moved, "no overlap: first {first}, laptop {moved}");
    r.host_on(&r.laptop);
    let text = bundle_to(&desk, laptop);
    r.laptop
        .with(|m| m.take_up(desk_key, CHAT, &text, T0).map_err(|e| e.message))
        .unwrap();
    assert_eq!(Rig::state(&r.laptop), Some(HostState::Active));
    assert_eq!(
        head_of(&r.laptop),
        Some(moved + 2 + seq_peer::host::LOG_KEEP as u64)
    );
}

/// The desk's older fork runs on until its kept log no longer reaches the laptop's retired copy. It still never
/// replaces that copy: if it did, the laptop would ask home, the live host, to drop its chat without a seq, and the
/// messages only home and the laptop hold would be gone.
#[test]
fn an_older_fork_past_the_kept_log_never_replaces_the_retired_copy() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    let fork_at = fork_setup(&mut r, &desk);
    let live_texts = said(&r.home);
    r.circle();
    // Past the laptop's head as well: the fork starts two entries behind it.
    for i in 0..seq_peer::host::LOG_KEEP + 2 {
        say(&desk, &format!("fork {i}"));
    }
    let first = desk
        .with_quiet(|m| Ok(m.hosted(CHAT).unwrap().log_after(0).first().unwrap().seq))
        .unwrap();
    assert!(
        first > fork_at + 3,
        "no overlap: first {first}, laptop {}",
        fork_at + 3
    );
    r.host_on(&r.laptop);
    let text = bundle_to(&desk, laptop);
    let took = r
        .laptop
        .with(|m| m.take_up(desk_key, CHAT, &text, T0).map_err(|e| e.message));
    assert!(took.is_err(), "the older fork was taken up");
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(said(&r.laptop), live_texts);
    // A laptop running the fork would now ask home to drop its chat (`move_one`, which the test-only part cap stops
    // before it asks): home must still hold it.
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert_eq!(head_of(&r.home), Some(fork_at + 3));
    assert_eq!(said(&r.home), live_texts, "home lost its newer messages");
}

/// Home, holding no copy, takes up the desk's older fork and moves it to the laptop with its log in another order. The
/// laptop's retired copy is still compared from the incoming log's oldest entry, so the fork is refused.
#[test]
fn an_older_fork_in_another_order_never_replaces_the_retired_copy() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    let fork_at = fork_setup(&mut r, &desk);
    let live_texts = said(&r.laptop);
    r.circle();
    r.home.with(|m| m.forget_chat(CHAT)).unwrap();
    let text = bundle_to(&desk, home);
    r.home
        .with(|m| m.take_up(desk_key, CHAT, &text, T0).map_err(|e| e.message))
        .unwrap();
    assert_eq!(head_of(&r.home), Some(fork_at + 2));
    let mut b: Bundle = crate::json_from_str(&bundle_to(&r.home, laptop)).unwrap();
    b.log.reverse();
    let text = crate::json_to_string(&b).unwrap();
    let took = r
        .laptop
        .with(|m| m.take_up(home, CHAT, &text, T0).map_err(|e| e.message));
    assert!(took.is_err(), "the older fork was taken up");
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(said(&r.laptop), live_texts);
}

fn held(p: &Peers) -> bool {
    p.with_quiet(|m| Ok(m.hosted(CHAT).unwrap().move_held()))
        .unwrap()
}

/// The desk's older fork moved on to the den, so the desk holds a retired copy the live chat does not continue. Home,
/// which runs the chat, is asked to move it to the desk: the desk refuses the take, home takes its move back and runs
/// the chat as before, and it asks the desk again only once the chat has gone on.
#[test]
fn a_move_onto_a_retired_fork_is_taken_back_and_not_asked_again() {
    let mut r = Rig::new();
    let desk = r.third();
    let fork_at = fork_setup(&mut r, &desk);
    let live_texts = said(&r.home);
    let den = r.third();
    let (home, desk_key, den_key) = (key(&r.home), key(&desk), key(&den));
    r.host_on(&den);
    let den_peers = den.clone();
    move_hosts(&desk, &mut |_, method, args| {
        answer(&den_peers, desk_key, method, &args).unwrap()
    });
    assert_eq!(
        Rig::state(&desk),
        Some(HostState::Retired { host: den_key })
    );
    r.host_on(&desk);
    let desk_peers = desk.clone();
    let mut asked = vec![];
    let pass = |asked: &mut Vec<String>| {
        move_hosts(&r.home, &mut |_, method, args| {
            asked.push(method.to_string());
            answer(&desk_peers, home, method, &args).unwrap()
        })
    };
    pass(&mut asked);
    assert_eq!(asked.first().map(String::as_str), Some(PREPARE));
    assert_eq!(asked.last().map(String::as_str), Some(TAKE));
    let first = asked.len();
    pass(&mut asked);
    pass(&mut asked);
    assert_eq!(asked.len(), first, "asked again: {asked:?}");
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert!(!held(&r.home));
    assert_eq!(head_of(&r.home), Some(fork_at + 3));
    assert_eq!(said(&r.home), live_texts);
    assert_eq!(
        Rig::state(&desk),
        Some(HostState::Retired { host: den_key })
    );
    // The desk never took the move: nothing here would ask it to drop a copy of it.
    let undone = r.home.with_quiet(|m| Ok(m.moves_undone())).unwrap();
    assert!(undone.iter().all(|(_, k, _)| *k != desk_key), "{undone:?}");
    // The chat goes on: home asks again (and is refused again).
    say(&r.home, "later");
    pass(&mut asked);
    assert_eq!(asked.len(), 2 * first, "{asked:?}");
    assert_eq!(asked[first], PREPARE);
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert!(!asked.iter().any(|m| m == DROP));
}

/// Home takes the laptop's move but its answer is lost, and before the laptop asks again the person picks the desk and
/// home moves the chat on. Home took that very move, so it says so: the laptop tells its move, and Bo follows the chat
/// home and on to the desk.
#[test]
fn a_move_whose_answer_was_lost_completes_after_the_new_host_moved_on() {
    let mut r = Rig::new();
    let desk = r.third();
    let (laptop, home, desk_key) = (key(&r.laptop), key(&r.home), key(&desk));
    let home_peers = r.home.clone();
    r.host_on(&r.home);
    move_hosts(&r.laptop, &mut |_, method, args| {
        lost(answer(&home_peers, laptop, method, &args).unwrap())
    });
    assert_eq!(Rig::state(&r.home), Some(HostState::Active));
    assert!(held(&r.laptop));
    r.host_on(&desk);
    let desk_peers = desk.clone();
    move_hosts(&r.home, &mut |_, method, args| {
        answer(&desk_peers, home, method, &args).unwrap()
    });
    assert_eq!(Rig::state(&desk), Some(HostState::Active));
    move_hosts(&r.laptop, &mut |_, method, args| {
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert!(!held(&r.laptop), "the laptop's move is still held");
    assert_eq!(
        Rig::state(&r.laptop),
        Some(HostState::Retired { host: home })
    );
    r.until("Bo follows the chat on to the desk", |r| {
        r.bo.joined_session(CHAT)
            .is_some_and(|s| s.host() == desk_key)
    });
}

/// Bo shared files before the move. Only the owner's files ship with it, so home has no bytes of Bo's files until Bo
/// follows; then home pulls every one from Bo again, past the few it pulls at once, and the chat can open them.
#[test]
fn a_friends_files_open_from_the_new_host_once_the_friend_follows() {
    let mut r = Rig::new();
    let has = |p: &Peers, hash: &str| {
        p.with_quiet(|m| {
            Ok(m.hosted(CHAT)
                .and_then(|s| s.blob(hash))
                .map(|(_, b)| b.to_vec()))
        })
        .unwrap()
    };
    let mut files = vec![];
    for i in 0..=seq_peer::host::MAX_UPLOADS_PER_MEMBER {
        let bytes = format!("bo's notes {i} from before the move").into_bytes();
        let hash = seq_peer::blob::file_hash(&bytes);
        let now = r.now;
        r.bo.with_member(CHAT, |s| {
            s.share(&format!("notes-{i}.txt"), "text/plain", &bytes, None, now)
        })
        .unwrap()
        .unwrap();
        r.until("the laptop has Bo's file", |r| {
            has(&r.laptop, &hash).is_some()
        });
        files.push((hash, bytes));
    }
    let home = r.home.with_quiet(|m| Ok(m.key())).unwrap();
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(CHAT).is_some_and(|s| s.host() == home)
    });
    for (hash, bytes) in files {
        r.until("home has Bo's file", |r| has(&r.home, &hash).is_some());
        assert_eq!(has(&r.home, &hash), Some(bytes));
    }
}

/// Bo runs the team "crew"; Alex's laptop is in it and hosts a team chat Bo is in. Home becomes the host: the chat
/// cannot go there while the team names the laptop for Alex, and only Bo's machine changes the team. The laptop asks
/// it to move Alex's place to home and the chat says on whom it waits; once Bo's chain comes back with the move, the
/// chat goes home with it. Bo follows, keeps talking, and his team changes reach home.
#[test]
fn a_team_chat_whose_team_another_person_runs_moves_once_that_team_moves_the_place() {
    let mut r = Rig::new();
    r.bo_team();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(state_of(&r.home, TEAM_CHAT), None);
    assert_eq!(move_waiting(&r.laptop), json!({ "on": "Bo" }));
    r.until("Bo's team names home for Alex", |r| {
        bo_place(r) == Some(home)
    });
    r.until("the laptop takes the chain that moved it", |r| {
        crew_place(&r.laptop) == Some(home)
    });
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    r.move_to_home();
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(
        crew_place(&r.home),
        Some(home),
        "home took the team naming it"
    );
    assert_eq!(place_ask(&r.laptop), None, "the request is done with");
    r.until("Bo follows the team chat home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
    assert_ne!(r.bo.joined_session(TEAM_CHAT).unwrap().host(), laptop);
    let head = |p: &Peers| {
        p.with_quiet(|m| Ok(m.hosted(TEAM_CHAT).unwrap().head()))
            .unwrap()
    };
    let moved = head(&r.home);
    r.bo.send(TEAM_CHAT, "after the move", &[], None, r.now)
        .unwrap();
    r.until("home logs Bo's message", |r| head(&r.home) > moved);
    let rename = json!({ "op": "rename", "name": "Crew Inc" });
    let now = r.now;
    r.bo.team_op(&rename, now).unwrap();
    r.until("home has the team as Bo changed it", |r| {
        (r.home
            .with_quiet(|m| Ok(m.teams["crew"].team().name.clone()))
            .unwrap())
            == "Crew Inc"
    });
}

/// Bo's machine turns the laptop's request down (its clock is twenty minutes ahead, so the request is stale there):
/// the team still names the laptop, the chat keeps running there and says it waits on Bo, and the request goes again,
/// less often each time, also after the laptop starts again. Once Bo's machine takes it, the chat moves.
#[test]
fn a_team_place_move_the_team_host_refuses_leaves_the_chat_and_is_asked_again() {
    let mut r = Rig::new();
    r.bo_team();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    r.move_to_home();
    let skewed = |r: &mut Rig, rounds: usize| {
        for _ in 0..rounds {
            r.now += 20;
            let now = r.now;
            for p in [&r.laptop, &r.home] {
                p.with_quiet(|m| {
                    m.pump(now)?;
                    m.take_events();
                    Ok(())
                })
                .unwrap();
            }
            r.bo.pump(now + 20 * 60_000).unwrap();
        }
    };
    let asked = r.now;
    skewed(&mut r, 5);
    let (tries, first) = place_ask(&r.laptop).unwrap();
    assert_eq!(tries, 1, "asked once");
    assert!(first - asked <= EVERY_MS + 200, "{}", first - asked);
    r.now = first;
    skewed(&mut r, 5);
    let (tries, second) = place_ask(&r.laptop).unwrap();
    assert_eq!(tries, 2, "asked again when due");
    assert!(second - first >= 2 * EVERY_MS, "and later next time");
    assert_eq!(bo_place(&r), Some(laptop), "the team refused it");
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(move_waiting(&r.laptop), json!({ "on": "Bo" }));
    restart(&r.laptop, &r.net, r.now);
    // The app takes the host from its settings as it starts.
    r.host_on(&r.home.clone());
    assert_eq!(
        place_ask(&r.laptop),
        Some((2, second)),
        "kept across a restart"
    );
    assert_eq!(move_waiting(&r.laptop), json!({ "on": "Bo" }));
    r.now = second;
    r.until("Bo's machine takes the request", |r| {
        bo_place(r) == Some(home)
    });
    r.until("the laptop takes the chain that moved it", |r| {
        crew_place(&r.laptop) == Some(home)
    });
    r.move_to_home();
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(move_waiting(&r.laptop), Value::Null);
}

/// Bo's machine moves Alex's place to home, but its chain never reaches the laptop before the laptop quits. Started
/// again, the laptop takes the chain Bo's machine sends again; it quits once more before the chat moves, and the chat
/// goes home after that restart. The team and the chat end on the same computer.
#[test]
fn a_team_place_moved_before_a_crash_still_takes_the_chat_there_after_the_restart() {
    let mut r = Rig::new();
    r.bo_team();
    let (laptop, home, bo) = (key(&r.laptop), key(&r.home), r.bo.key());
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.net.lose(bo, laptop, "social", usize::MAX);
    r.until("Bo's team names home for Alex", |r| {
        bo_place(r) == Some(home)
    });
    assert_eq!(crew_place(&r.laptop), Some(laptop), "the chain never came");
    restart(&r.laptop, &r.net, r.now);
    r.host_on(&r.home.clone());
    r.net.lose(bo, laptop, "social", 0);
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    r.now += crate::peers::teams::TEAM_RESEND_MS;
    r.until("the laptop takes the chain Bo's machine sends again", |r| {
        crew_place(&r.laptop) == Some(home)
    });
    restart(&r.laptop, &r.net, r.now);
    r.host_on(&r.home.clone());
    assert_eq!(crew_place(&r.laptop), Some(home), "stored");
    r.move_to_home();
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(crew_place(&r.home), Some(home));
    r.until("Bo follows the team chat home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
}

/// The laptop runs the team "acme" (Bo is in it) with no team chat on it. Home becomes the host: the team goes there on
/// its own, its chain handed to home over the person's own channel, and the laptop hands the move over to Bo. Team
/// changes are made on home from then on and reach Bo; after a restart the laptop has nothing more to send.
#[test]
fn a_team_with_no_chat_here_moves_to_the_host_on_its_own() {
    let mut r = Rig::new();
    let now = r.now;
    (r.laptop)
        .with(|m| m.team_create("acme", "Acme", now))
        .unwrap();
    r.enroll(false);
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    assert_eq!(place(&r.laptop), Some(laptop));
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(place(&r.home), Some(home), "home runs the team");
    assert_eq!(place(&r.laptop), Some(home));
    r.until("Bo takes the team from the laptop's hand-over", |r| {
        (r.bo.teams.get("acme")).is_some_and(|l| l.team().owner().map(|o| o.key) == Some(home))
    });
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    let now = r.now;
    assert!(r.laptop.with(|m| m.team_op(&rename, now)).is_err());
    r.home.with(|m| m.team_op(&rename, now)).unwrap();
    r.until("Bo has the team as home changed it", |r| {
        r.bo.team_view().is_some_and(|v| v["name"] == "Acme Inc")
    });
    restart(&r.laptop, &r.net, r.now);
    r.host_on(&r.home.clone());
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of home: the team moved already")
    });
}

/// A team chat of the laptop's team "acme" still runs on the laptop (home turns it down for now): the team stays with
/// it and is never handed on its own. The chat's move carries the team, and nothing more is sent after it.
#[test]
fn a_team_whose_chat_still_runs_here_moves_only_with_that_chat() {
    let mut r = Rig::new();
    r.team();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    let home_peers = r.home.clone();
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        if args["chat"] == TEAM_CHAT {
            return Err(Refusal::new("refused", "Not now."));
        }
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert!(!asked.iter().any(|m| m == TEAM), "{asked:?}");
    assert_eq!(
        place(&r.laptop),
        Some(laptop),
        "the team stays with its chat"
    );
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    asked.clear();
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home_peers, laptop, method, &args).unwrap()
    });
    assert!(!asked.iter().any(|m| m == TEAM), "{asked:?}");
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(
        place(&r.laptop),
        Some(home),
        "the chat's move carried the team"
    );
}

/// Bo's machine, the team host, still reaches the laptop after it moved Alex's place to home, but only for the
/// hand-over: past it the laptop is no teammate of Bo's, also after Bo's app starts again.
#[test]
fn the_team_host_lets_the_computer_a_place_left_go_after_the_hand_over() {
    let mut r = Rig::new();
    r.bo_team();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo's team names home for Alex", |r| {
        bo_place(r) == Some(home)
    });
    r.run(3);
    assert!(r.bo.social.is_teammate(&laptop), "during the hand-over");
    r.now += crate::peers::teams::HAND_OVER_MS;
    r.run(2);
    assert!(!r.bo.social.is_teammate(&laptop), "after it");
    start_again(&mut r.bo, &r.net, "Bo", r.now).unwrap();
    r.run(2);
    assert!(!r.bo.social.is_teammate(&laptop), "and after a restart");
}

/// The laptop runs the team "acme", with no chat of it here, and its chain has outgrown the parts a move ships: the
/// team stays where it runs. Home is asked nothing of it and no team op names home, so the laptop still changes it.
#[test]
fn a_team_too_large_to_move_stays_where_it_runs() {
    let r = Rig::new();
    let now = r.now;
    (r.laptop)
        .with(|m| m.team_create("acme", "Acme", now))
        .unwrap();
    let mut n = 0;
    while (r.laptop.with_quiet(|m| m.team_parts("acme"))).is_ok() {
        let rename = json!({ "op": "rename", "name": format!("Acme {n} {}", "x".repeat(60)) });
        r.laptop.with(|m| m.team_op(&rename, now)).unwrap();
        n += 1;
    }
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    let home = r.home.clone();
    let mut asked = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        asked.push(method.to_string());
        answer(&home, laptop, method, &args).unwrap()
    });
    assert!(!asked.iter().any(|m| m == TEAM), "{asked:?}");
    assert_eq!(
        place(&r.laptop),
        Some(laptop),
        "the team stays where it runs"
    );
    let rename = json!({ "op": "rename", "name": "Acme Inc" });
    r.laptop.with(|m| m.team_op(&rename, now)).unwrap();
}

/// Every team whose chain is on its way here counts on its own toward the chats buffered at once: a fifth team's part
/// is refused while four teams wait for theirs.
#[test]
fn teams_on_their_way_here_each_count_toward_the_buffered_moves() {
    let r = Rig::new();
    let part = |tid: &str| {
        let args = json!({ "team": tid, "part": 0, "parts": 2, "data": "[" });
        answer(&r.home, key(&r.laptop), TEAM, &args).unwrap()
    };
    for tid in ["t0", "t1", "t2", "t3"] {
        assert_eq!(part(tid).unwrap()["done"], false, "{tid}");
    }
    let fifth = part("t4");
    assert!(fifth.is_err(), "{fifth:?}");
    assert_eq!(
        part("t0").unwrap()["done"],
        false,
        "a team already on its way goes on"
    );
}

/// Pumps past several waits between requests, then what the laptop's request to Bo's team host came to: how many times
/// it went.
fn asks_after_a_while(r: &mut Rig) -> Option<u32> {
    for _ in 0..4 {
        r.now += ASK_MAX_MS;
        r.run(3);
    }
    place_ask(&r.laptop).map(|(tries, _)| tries)
}

/// Bo's machine runs an older build: it applies a teammate's team change (`SocialFrame::TeamRequest`) but drops the
/// place move's own frame kind, which it does not know. It never moves Alex's place, so the team never names a
/// computer the chat is not on: the chat keeps running on the laptop and says it waits on Bo, and the request goes
/// again with its waits.
#[test]
fn a_team_host_that_drops_the_place_move_never_moves_the_place() {
    let mut r = Rig::new();
    r.bo_team();
    let laptop = key(&r.laptop);
    r.bo.drops_place_moves = true;
    r.host_on(&r.home.clone());
    r.move_to_home();
    let tries = asks_after_a_while(&mut r).unwrap();
    assert!(tries >= 2, "asked again: {tries}");
    assert_eq!(bo_place(&r), Some(laptop));
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(move_waiting(&r.laptop), json!({ "on": "Bo" }));
}

/// Bo's machine moves Alex's place, but its answer with the chain does not reach the laptop, whose app starts again:
/// the chain comes again (Bo's machine answers the next request with it, and sends it again to the computer the place
/// left), and the chat goes home.
#[test]
fn a_lost_answer_is_recovered_and_the_chat_moves() {
    let mut r = Rig::new();
    r.bo_team();
    let (laptop, home, bo) = (key(&r.laptop), key(&r.home), r.bo.key());
    r.net.lose(bo, laptop, "social", usize::MAX);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo's team names home for Alex", |r| {
        bo_place(r) == Some(home)
    });
    restart(&r.laptop, &r.net, r.now);
    r.host_on(&r.home.clone());
    r.net.lose(bo, laptop, "social", 0);
    assert_eq!(crew_place(&r.laptop), Some(laptop), "the answer was lost");
    r.now = place_ask(&r.laptop).unwrap().1;
    r.run(10);
    assert_eq!(
        crew_place(&r.laptop),
        Some(home),
        "the next request brought it"
    );
    r.move_to_home();
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
}

/// Bo runs the team "crew" and has moved Alex's place from the laptop to home, the chat with it.
fn place_moved_home() -> Rig {
    let mut r = Rig::new();
    r.bo_team();
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("Bo's team names home for Alex", |r| {
        bo_place(r) == Some(home)
    });
    r.until("the laptop takes the chain that moved it", |r| {
        crew_place(&r.laptop) == Some(home)
    });
    r.move_to_home();
    r.run(3);
    r
}

/// The laptop's request to move Alex's place to home, as it would send it again at `now`; and the frames Bo's machine
/// has queued for the laptop once it took it.
fn ask_again(r: &mut Rig, now: i64) -> usize {
    let id = r.laptop.with_quiet(|m| Ok(m.identity().clone())).unwrap();
    let op = TeamOp::MoveHost { key: key(&r.home) };
    let req = TeamLog::request(&id, "crew", op, now);
    r.bo.on_place_move(id.key(), req, now);
    r.bo.social.pending_for(&id.key())
}

/// The hand-over is over: a request to move Alex's place, asked again from the laptop (still a friend of Bo's), gets
/// no chain.
#[test]
fn a_place_move_asked_again_after_the_hand_over_gets_no_chain() {
    let mut r = place_moved_home();
    let laptop = key(&r.laptop);
    let before = r.bo.social.pending_for(&laptop);
    let now = r.now + crate::peers::teams::HAND_OVER_MS;
    assert_eq!(ask_again(&mut r, now), before, "no chain went");
}

/// A move made already, asked for again twice within the resend: one chain goes, not two (a lost one comes with the
/// hand-over's next resend).
#[test]
fn a_place_move_asked_again_twice_within_the_resend_gets_one_chain() {
    let mut r = place_moved_home();
    let laptop = key(&r.laptop);
    let before = r.bo.social.pending_for(&laptop);
    let now = r.now + crate::peers::teams::TEAM_RESEND_MS;
    assert_eq!(ask_again(&mut r, now), before + 1, "the chain went");
    assert_eq!(ask_again(&mut r, now + 1), before + 1, "and not again");
}

impl Rig {
    /// Make `p` and `friend` friends via a friend code on `p`.
    fn befriend(&mut self, p: &Peers, cy: bool) {
        let now = self.now;
        let made = p
            .with(|m| m.create_invite("friend", None, false, None, now))
            .unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        let maker = p.clone();
        let r = self
            .teammate_mut(cy)
            .redeem_blocking(&code, true, now, || {
                maker.with_quiet(|m| m.pump(now)).unwrap()
            })
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        self.run(3);
        let key_hex = self.teammate(cy).key().to_hex();
        let joins = p.with_quiet(|m| Ok(m.pending_joins())).unwrap();
        let join = joins.iter().find(|j| j["key"] == key_hex.as_str()).unwrap();
        let req = join["request"].as_str().unwrap().to_string();
        let now = self.now;
        p.with(|m| m.approve_join(&req, true, now)).unwrap();
        self.now += REDEEM_RETRY_MS;
        let maker_hex = key(p).to_hex();
        self.until("friend hears the yes", |r| {
            r.teammate(cy).list_friends()["friends"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["key"] == maker_hex.as_str())
        });
    }

    /// The laptop shares a workspace "Studio", invites Bo and waits for Bo to join; returns the workspace team id.
    fn shared_workspace(&mut self) -> String {
        let now = self.now;
        let tid = self.laptop.with(|m| m.ws_share("Studio", now)).unwrap();
        let bo_hex = self.bo.key().to_hex();
        let inv = self
            .laptop
            .with(|m| m.ws_invite(&tid, &bo_hex, seq_peer::team::TeamRole::Member, now))
            .unwrap();
        let inv_id = inv["id"].as_str().unwrap().to_string();
        self.until("Bo receives workspace invite", |r| {
            r.bo.ws_invites(r.now)["received"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == inv_id.as_str())
        });
        let now = self.now;
        assert!(self.bo.ws_join(&inv_id, now).unwrap());
        self.until("Bo joins the shared workspace", |r| {
            r.bo.teams
                .get(&tid)
                .is_some_and(|l| l.team().person_by_key(&r.bo.key()).is_some())
        });
        tid
    }

    /// The laptop hosts [`TEAM_CHAT`] in workspace `tid` and Bo joins it.
    fn workspace_chat(&mut self, tid: &str) {
        let now = self.now;
        let bo_hex = self.bo.key().to_hex();
        self.laptop
            .with(|m| {
                m.host_chat(
                    TEAM_CHAT,
                    "Studio Chat",
                    None,
                    &[],
                    Mode::Ask,
                    Some(tid),
                    now,
                )?;
                m.invite_to_chat(TEAM_CHAT, &bo_hex, now)
            })
            .unwrap();
        self.until("Bo gets the workspace chat invitation", |r| {
            r.bo.invitations.iter().any(|i| i.chat_id == TEAM_CHAT)
        });
        self.bo
            .accept_invite(TEAM_CHAT, true, None, self.now)
            .unwrap();
        self.until("Bo is welcomed to the workspace chat", |r| {
            r.bo.members(TEAM_CHAT).is_ok_and(|m| {
                m.iter()
                    .any(|p| p["id"] == "bo" || p["key"] == r.bo.key().to_hex())
            })
        });
    }
}

/// The computer workspace `tid` held on `p` names as its owner (host).
fn ws_owner(p: &Peers, tid: &str) -> Option<KeyId> {
    p.with_quiet(|m| {
        Ok(m.teams
            .get(tid)
            .and_then(|l| l.team().owner().map(|o| o.key)))
    })
    .unwrap()
}

/// A shared workspace's chat moves to the picked host with its workspace chain; Bo follows the chat and takes
/// workspace changes (role changes) from the new host.
#[test]
fn a_shared_workspace_chat_moves_with_its_workspace_chain_and_members_follow() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    let due = r.laptop.with_quiet(|m| Ok(m.host_moves())).unwrap();
    assert!(due.contains(&(TEAM_CHAT.to_string(), home)), "{due:?}");
    r.move_to_home();
    assert_eq!(
        state_of(&r.laptop, TEAM_CHAT),
        Some(HostState::Retired { host: home })
    );
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    r.until("Bo follows the workspace chat home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
    r.until("home owns the shared workspace", |r| {
        ws_owner(&r.home, &tid) == Some(home)
    });
    r.until("Bo sees home as workspace owner", |r| {
        r.bo.teams
            .get(&tid)
            .and_then(|l| l.team().owner().map(|o| o.key))
            == Some(home)
    });
    // Home changes Bo's role in the workspace; laptop cannot.
    let bo_hex = r.bo.key().to_hex();
    let now = r.now;
    assert!(r
        .laptop
        .with(|m| m.ws_set_role(&tid, &bo_hex, seq_peer::team::TeamRole::Admin, now))
        .is_err());
    r.home
        .with(|m| m.ws_set_role(&tid, &bo_hex, seq_peer::team::TeamRole::Admin, now))
        .unwrap();
    r.until("Bo receives role change from home", |r| {
        r.bo.teams
            .get(&tid)
            .and_then(|l| l.team().role_of(&r.bo.key()))
            == Some(seq_peer::team::TeamRole::Admin)
    });
}

/// A shared workspace with no chat on the old host moves to the picked host on its own (`host_move_team`).
#[test]
fn a_shared_workspace_with_no_chat_moves_to_the_host_on_its_own() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(ws_owner(&r.home, &tid), Some(home));
    assert_eq!(ws_owner(&r.laptop, &tid), Some(home));
    r.until(
        "Bo takes the moved workspace from the laptop's hand-over",
        |r| {
            r.bo.teams
                .get(&tid)
                .and_then(|l| l.team().owner().map(|o| o.key))
                == Some(home)
        },
    );
    let bo_hex = r.bo.key().to_hex();
    let now = r.now;
    r.home
        .with(|m| m.ws_set_role(&tid, &bo_hex, seq_peer::team::TeamRole::Admin, now))
        .unwrap();
    r.until("Bo takes role change from home", |r| {
        r.bo.teams
            .get(&tid)
            .and_then(|l| l.team().role_of(&r.bo.key()))
            == Some(seq_peer::team::TeamRole::Admin)
    });
    restart(&r.laptop, &r.net, r.now);
    r.host_on(&r.home.clone());
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of home: the shared workspace moved already")
    });
}

/// Bo hosts a shared workspace; Alex's laptop is a member and hosts a chat in it. When home becomes the host, the
/// laptop asks Bo's machine (`PlaceMove`) to move Alex's place to home, then moves the chat home.
#[test]
fn a_shared_workspace_chat_whose_workspace_another_person_runs_moves_once_they_move_the_place() {
    let mut r = Rig::new();
    r.now = now_ms();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    let now = r.now;
    let tid = r.bo.ws_share("Bo Studio", now).unwrap();
    let inv =
        r.bo.ws_invite(
            &tid,
            &laptop.to_hex(),
            seq_peer::team::TeamRole::Member,
            now,
        )
        .unwrap();
    let inv_id = inv["id"].as_str().unwrap().to_string();
    r.until("laptop receives Bo's workspace invite", |r| {
        r.laptop
            .with_quiet(|m| Ok(m.ws_invites(r.now)["received"].as_array().unwrap().len()))
            .unwrap()
            == 1
    });
    let now = r.now;
    assert!(r.laptop.with(|m| m.ws_join(&inv_id, now)).unwrap());
    r.until("laptop joins Bo's shared workspace", |r| {
        r.laptop
            .with_quiet(|m| Ok(m.teams.contains_key(&tid)))
            .unwrap()
    });
    r.workspace_chat(&tid);
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(move_waiting(&r.laptop), json!({ "on": "Bo" }));
    r.until("Bo's workspace moves Alex's place to home", |r| {
        r.bo.teams
            .get(&tid)
            .and_then(|l| l.team().person_by_key(&home))
            .is_some()
    });
    r.until(
        "laptop receives the chain moving Alex's place to home",
        |r| {
            r.laptop
                .with_quiet(|m| {
                    Ok(m.teams
                        .get(&tid)
                        .and_then(|l| l.team().person_by_key(&home))
                        .is_some())
                })
                .unwrap()
        },
    );
    r.move_to_home();
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    r.until("Bo follows the chat home", |r| {
        r.bo.joined_session(TEAM_CHAT)
            .is_some_and(|s| s.host() == home)
    });
}

/// Open workspace invites on the old host: friends of the new host receive a fresh invite from the new host and can
/// join while the old host is offline; friends only of the old host receive a clean withdrawal instead of hanging.
#[test]
fn shared_workspace_invites_move_to_friends_of_the_new_host_and_close_on_the_old() {
    let mut r = Rig::new();
    r.now = now_ms();
    r.cy = Some(machine(&r.net, "Cy"));
    let laptop_peers = r.laptop.clone();
    let home_peers = r.home.clone();
    // Bo is friends with BOTH laptop and home; Cy is friends ONLY with laptop.
    r.befriend(&home_peers, false);
    r.befriend(&laptop_peers, true);
    let now = r.now;
    let tid = r.laptop.with(|m| m.ws_share("Studio", now)).unwrap();
    let (bo_hex, cy_hex) = (r.bo.key().to_hex(), r.teammate(true).key().to_hex());
    let bo_inv = r
        .laptop
        .with(|m| m.ws_invite(&tid, &bo_hex, seq_peer::team::TeamRole::Admin, now))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let cy_inv = r
        .laptop
        .with(|m| m.ws_invite(&tid, &cy_hex, seq_peer::team::TeamRole::Member, now))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    r.until("Bo and Cy receive laptop's invites", |r| {
        let has = |m: &Machine, id: &str| {
            m.ws_invites(r.now)["received"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == id)
        };
        has(&r.bo, &bo_inv) && has(r.teammate(true), &cy_inv)
    });
    let home = key(&r.home);
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(ws_owner(&r.home, &tid), Some(home));
    // Cy's invite on laptop is withdrawn cleanly.
    r.until("Cy's stale invite from laptop is cleared", |r| {
        r.teammate(true).ws_invites(r.now)["received"]
            .as_array()
            .unwrap()
            .is_empty()
    });
    // Now laptop sleeps (cut off from Bo): Bo still gets home's fresh invite and joins as Admin!
    r.net.cut(laptop, r.bo.key());
    r.until("Bo receives home's fresh workspace invite", |r| {
        r.bo.ws_invites(r.now)["received"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["from"] == home.to_hex().as_str() && i["team"] == tid.as_str())
    });
    let new_id = r.bo.ws_invites(r.now)["received"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["from"] == home.to_hex().as_str() && i["team"] == tid.as_str())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let now = r.now;
    assert!(r.bo.ws_join(&new_id, now).unwrap());
    r.until("Bo joins the workspace on home as Admin", |r| {
        r.bo.teams
            .get(&tid)
            .and_then(|l| l.team().role_of(&r.bo.key()))
            == Some(seq_peer::team::TeamRole::Admin)
    });
}

/// An open workspace join code handed out before the move keeps working on the new host while the laptop is offline;
/// a pending code already submitted to the old host is declined cleanly.
#[test]
fn open_workspace_join_codes_work_on_the_new_host_and_pending_ones_decline() {
    let mut r = Rig::new();
    r.now = now_ms();
    r.cy = Some(machine(&r.net, "Cy"));
    let tid = r.shared_workspace();
    let now = r.now;
    let into = json!({ "into": "team", "team_id": tid, "role": "member" });
    let open_code = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into.clone()), true, None, now))
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let pending_code = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), false, None, now))
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    // Cy submits a join on `pending_code` before the move (so it is Pending on laptop).
    let laptop_peers = r.laptop.clone();
    let pending = r
        .teammate_mut(true)
        .redeem_blocking(&pending_code, true, now, || {
            laptop_peers.with_quiet(|m| m.pump(now)).unwrap()
        })
        .unwrap();
    assert_eq!(pending["reply"], "pending", "{pending}");
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(ws_owner(&r.home, &tid), Some(home));
    // Cy's pending request on laptop gets Declined cleanly on retry.
    r.now += REDEEM_RETRY_MS;
    r.until("Cy's pending code is declined cleanly", |r| {
        r.teammate(true).waits() == 0
    });
    // Now laptop shuts down: Cy redeems `open_code` (handed out before the move) straight against home and joins!
    r.laptop
        .with_quiet(|m| {
            m.shutdown();
            Ok(())
        })
        .unwrap();
    let home_peers = r.home.clone();
    let now = r.now;
    let joined = r
        .teammate_mut(true)
        .redeem_blocking(&open_code, true, now, || {
            home_peers.with_quiet(|m| m.pump(now)).unwrap()
        })
        .unwrap();
    assert_eq!(joined["reply"], "accepted", "{joined}");
    r.now += crate::peers::teams::TEAM_RESEND_MS;
    r.until("Cy joins the workspace via the moved code on home", |r| {
        r.teammate(true)
            .teams
            .get(&tid)
            .is_some_and(|l| l.team().owner().map(|o| o.key) == Some(home))
    });
}

/// An older build that does not advertise `workspace: true` is never sent a shared workspace or its chat: both stay
/// safely on the laptop without retiring or appending `MoveHost`.
#[test]
fn an_older_build_without_workspace_support_gets_no_shared_workspace_or_chat() {
    let mut r = Rig::new();
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    let mut methods = vec![];
    move_hosts(&r.laptop, &mut |_, method, args| {
        if args["chat"] == TEAM_CHAT || args["team"] == tid.as_str() {
            methods.push(method.to_string());
        }
        match method {
            // Older build: knows `team`, not `workspace`.
            PREPARE => Ok(json!({ "ok": true, "team": true })),
            TEAM => Ok(json!({ "ok": true })),
            _ => answer(&r.home, key(&r.laptop), method, &args).unwrap(),
        }
    });
    assert_eq!(methods, [PREPARE], "nothing of the workspace chat shipped");
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(ws_owner(&r.laptop, &tid), Some(laptop));
    assert_eq!(ws_owner(&r.home, &tid), None);
}

/// A member removed from a shared workspace before the move still receives the removal chain from the old host even
/// after the remaining members catch up with the move.
#[test]
fn a_removed_workspace_member_still_receives_parting_chain_after_move() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    let (laptop, home, bo) = (key(&r.laptop), key(&r.home), r.bo.key());
    r.net.cut(laptop, bo);
    let now = r.now;
    r.laptop
        .with(|m| m.ws_remove(&tid, &bo.to_hex(), now))
        .unwrap();
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(ws_owner(&r.home, &tid), Some(home));
    // Home is the only remaining member and has caught up, yet laptop still keeps the chain for parting Bo.
    for _ in 0..3 {
        r.now += crate::peers::teams::TEAM_RESEND_MS;
        r.run(10);
    }
    assert!(
        r.laptop
            .with_quiet(|m| Ok(m.teams.contains_key(&tid)))
            .unwrap(),
        "laptop keeps the workspace chain while parting Bo is still pending"
    );
    r.net.mend(laptop, bo);
    r.now += crate::peers::teams::TEAM_RESEND_MS;
    r.until(
        "Bo receives the removal chain and drops the workspace",
        |r| !r.bo.teams.contains_key(&tid),
    );
}

/// An older build that does not advertise `workspace: true` on `host_move_team` is never sent a workspace-only move:
/// no `MoveHost` is appended and the workspace stays on the laptop.
#[test]
fn an_older_build_without_workspace_support_gets_no_workspace_only_move() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    let laptop = key(&r.laptop);
    r.host_on(&r.home.clone());
    let mut team_calls = 0;
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == TEAM && args["team"] == tid.as_str() {
            team_calls += 1;
            assert!(args.get("data").is_none(), "no parts sent to older build");
            return Ok(json!({ "ok": true }));
        }
        answer(&r.home, key(&r.laptop), method, &args).unwrap()
    });
    assert_eq!(team_calls, 1);
    assert_eq!(ws_owner(&r.laptop, &tid), Some(laptop));
    assert_eq!(ws_owner(&r.home, &tid), None);
}

/// A workspace chat move taken back before `host_move_done` never activates staged workspace invites or open join
/// codes on the removed computer, and the laptop keeps its open invites and codes intact.
#[test]
fn a_moved_workspace_chat_taken_back_never_sends_staged_invites_or_codes() {
    let mut r = Rig::new();
    r.now = now_ms();
    r.cy = Some(machine(&r.net, "Cy"));
    let laptop_peers = r.laptop.clone();
    let home_peers = r.home.clone();
    r.befriend(&laptop_peers, true);
    r.befriend(&home_peers, true);
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let now = r.now;
    let cy_hex = r.teammate(true).key().to_hex();
    r.laptop
        .with(|m| m.ws_invite(&tid, &cy_hex, seq_peer::team::TeamRole::Member, now))
        .unwrap();
    let into = json!({ "into": "team", "team_id": tid, "role": "member" });
    r.laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap();
    let (laptop, home) = (key(&r.laptop), key(&r.home));
    r.host_on(&r.home.clone());
    // Home takes the chat up (staging invites and codes) but its `done` answer is lost.
    move_hosts(&r.laptop, &mut |_, method, args| match answer(
        &home_peers,
        key(&r.laptop),
        method,
        &args,
    )
    .unwrap()
    {
        Ok(v) if v["done"] == true => Err(Refusal::new("offline", "That computer did not answer.")),
        a => a,
    });
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    // Home does NOT own the workspace yet, so it sent no invite and opened no team code.
    let open_team_codes = |p: &Peers| {
        p.with_quiet(|m| {
            Ok(m.list_invites()
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["state"]["state"] == "open" && c["target"]["into"] == "team")
                .count())
        })
        .unwrap()
    };
    assert!(
        r.home
            .with_quiet(|m| Ok(m.ws_invites(r.now)["sent"].as_array().unwrap().is_empty()))
            .unwrap(),
        "home must not send staged invites before owning the workspace"
    );
    assert_eq!(
        open_team_codes(&r.home),
        0,
        "home must not open staged codes before owning the workspace"
    );
    // Unlink home so laptop takes the move back: laptop keeps owning the workspace, its open invite, and its open code.
    let now = r.now;
    r.laptop
        .with(|m| m.unlink(&home.to_hex(), now).map(|_| ()))
        .unwrap();
    move_hosts(&r.laptop, &mut |_, method, _| {
        panic!("{method} asked of a removed computer")
    });
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    assert_eq!(ws_owner(&r.laptop, &tid), Some(laptop));
    assert_eq!(
        r.laptop
            .with_quiet(|m| Ok(m.ws_invites(r.now)["sent"].as_array().unwrap().len()))
            .unwrap(),
        2
    );
    assert_eq!(open_team_codes(&r.laptop), 1);
}

/// When a shared workspace moves WITH a workspace chat (`Bundle`), staged open workspace invites and open join codes
/// activate on the new host once the moved chain naming the new host arrives via hand-over.
#[test]
fn a_workspace_chat_move_activates_staged_invites_and_codes_once_the_chain_moves() {
    let mut r = Rig::new();
    r.now = now_ms();
    r.cy = Some(machine(&r.net, "Cy"));
    let laptop_peers = r.laptop.clone();
    let home_peers = r.home.clone();
    r.befriend(&laptop_peers, true);
    r.befriend(&home_peers, true);
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let now = r.now;
    let cy_hex = r.teammate(true).key().to_hex();
    r.laptop
        .with(|m| m.ws_invite(&tid, &cy_hex, seq_peer::team::TeamRole::Member, now))
        .unwrap();
    let into = json!({ "into": "team", "team_id": tid, "role": "member" });
    let open_code = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    r.move_to_home();
    assert_eq!(state_of(&r.home, TEAM_CHAT), Some(HostState::Active));
    r.until("home owns the workspace after hand-over", |r| {
        ws_owner(&r.home, &tid) == Some(home)
    });
    // Home activated the staged workspace invite for Cy (who is friends with home) and the staged join code.
    r.until(
        "Cy receives home's fresh invite after chat-carried move",
        |r| {
            r.teammate(true).ws_invites(r.now)["received"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["from"] == home.to_hex().as_str() && i["team"] == tid.as_str())
        },
    );
    // Shut down laptop: a fresh joiner redeems `open_code` straight on home.
    r.laptop
        .with_quiet(|m| {
            m.shutdown();
            Ok(())
        })
        .unwrap();
    let mut dan = machine(&r.net, "Dan");
    let now = r.now;
    let joined = dan
        .redeem_blocking(&open_code, true, now, || {
            home_peers.with_quiet(|m| m.pump(now)).unwrap()
        })
        .unwrap();
    assert_eq!(joined["reply"], "accepted", "{joined}");
}

fn open_team_code_ids(p: &Peers) -> Vec<String> {
    p.with_quiet(|m| {
        Ok(m.list_invites()
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["state"]["state"] == "open" && c["target"]["into"] == "team")
            .map(|c| c["id"].as_str().unwrap().to_string())
            .collect())
    })
    .unwrap()
}

/// A plain team moving on its own whose first shipping attempt fails still delivers its open join codes on retry.
#[test]
fn a_plain_teams_open_join_code_survives_a_failed_first_ship() {
    let mut r = Rig::new();
    r.now = now_ms();
    let now = r.now;
    r.laptop
        .with(|m| m.team_create("acme", "Acme", now))
        .unwrap();
    r.enroll(false);
    let now = r.now;
    let into = json!({ "into": "team", "team_id": "acme", "role": "member" });
    let made = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap();
    let code_id = made["id"].as_str().unwrap().to_string();
    let home = key(&r.home);
    let home_peers = r.home.clone();
    r.host_on(&r.home.clone());
    // First try: MoveHost is appended and the code is closed on the laptop, then the parts fail to ship.
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == TEAM && args.get("data").is_some() {
            return Err(Refusal::new("offline", "lost"));
        }
        answer(&home_peers, key(&r.laptop), method, &args).unwrap()
    });
    assert!(
        !open_team_code_ids(&r.laptop).contains(&code_id),
        "closed on the laptop"
    );
    r.move_to_home();
    r.until("home runs acme", |r| {
        ws_owner(&r.home, "acme") == Some(home)
    });
    assert!(
        open_team_code_ids(&r.home).contains(&code_id),
        "the join code handed out before the move must still open on home after retry"
    );
}

/// A join code staged by a move that was taken back and then revoked on the old host never opens on a later move.
#[test]
fn a_revoked_code_staged_by_a_taken_back_move_never_reopens_on_a_later_move() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let now = r.now;
    let into = json!({ "into": "team", "team_id": tid, "role": "member" });
    let made = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap();
    let code_id = made["id"].as_str().unwrap().to_string();
    let home = key(&r.home);
    let home_peers = r.home.clone();
    r.host_on(&r.home.clone());
    // Home takes the chat (staging the code), then its done answer is lost and the laptop takes the move back.
    move_hosts(&r.laptop, &mut |_, method, args| match answer(
        &home_peers,
        key(&r.laptop),
        method,
        &args,
    )
    .unwrap()
    {
        Ok(v) if v["done"] == true && args["chat"] == TEAM_CHAT => {
            Err(Refusal::new("offline", "lost"))
        }
        a => a,
    });
    r.laptop.with(|m| m.host_move_back(TEAM_CHAT)).unwrap();
    assert_eq!(state_of(&r.laptop, TEAM_CHAT), Some(HostState::Active));
    // Home forgets its taken-back copy so a later move succeeds, and the person revokes the code on the laptop.
    r.home.with(|m| m.forget_chat(TEAM_CHAT)).unwrap();
    let now = r.now;
    assert!(r
        .laptop
        .with(|m| Ok(m.revoke_invite(&code_id, now)))
        .unwrap());
    assert!(!open_team_code_ids(&r.laptop).contains(&code_id));
    r.host_on(&r.home.clone());
    r.move_to_home();
    r.until("home owns the shared workspace", |r| {
        ws_owner(&r.home, &tid) == Some(home)
    });
    assert!(
        !open_team_code_ids(&r.home).contains(&code_id),
        "a code revoked after a taken-back move must not open on home"
    );
}

/// A single-use join code redeemed on the old host after `TAKE` staged it but before `host_move_done` never reopens on
/// the new host.
#[test]
fn a_code_redeemed_on_the_old_host_during_ship_never_reopens_on_the_new_host() {
    let mut r = Rig::new();
    r.now = now_ms();
    let tid = r.shared_workspace();
    r.workspace_chat(&tid);
    let now = r.now;
    let into = json!({ "into": "team", "team_id": tid, "role": "member" });
    let made = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    let code_id = made["id"].as_str().unwrap().to_string();
    let home = key(&r.home);
    r.host_on(&r.home.clone());
    let (home_peers, laptop_peers) = (r.home.clone(), r.laptop.clone());
    let mut dan = machine(&r.net, "Dan");
    let mut redeemed = None;
    move_hosts(&r.laptop, &mut |_, method, args| {
        let a = answer(&home_peers, key(&r.laptop), method, &args).unwrap();
        if method == TAKE
            && args["chat"] == TEAM_CHAT
            && redeemed.is_none()
            && a.as_ref().is_ok_and(|v| v["done"] == true)
        {
            let reply = dan
                .redeem_blocking(&code, true, now, || {
                    laptop_peers.with_quiet(|m| m.pump(now)).unwrap()
                })
                .unwrap();
            redeemed = Some(reply);
        }
        a
    });
    assert_eq!(redeemed.unwrap()["reply"], "accepted");
    assert!(!open_team_code_ids(&r.laptop).contains(&code_id));
    r.until("home owns the shared workspace", |r| {
        ws_owner(&r.home, &tid) == Some(home)
    });
    assert!(
        !open_team_code_ids(&r.home).contains(&code_id),
        "a code already redeemed on the laptop must not reopen on home"
    );
}

/// A plain team chat moving to an older build (advertises `team: true` without `workspace: true`) ships no join code
/// secrets in `Bundle.codes`.
#[test]
fn a_plain_team_chat_move_to_an_older_build_sends_no_join_code_secrets() {
    let mut r = Rig::new();
    r.now = now_ms();
    r.team();
    let now = r.now;
    let into = json!({ "into": "team", "team_id": "acme", "role": "member" });
    let code = r
        .laptop
        .with(|m| m.create_invite("invitation", Some(into), true, None, now))
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let home_peers = r.home.clone();
    r.host_on(&r.home.clone());
    let mut take_payload = String::new();
    move_hosts(&r.laptop, &mut |_, method, args| {
        if method == PREPARE && args["chat"] == TEAM_CHAT {
            return Ok(json!({ "ok": true, "team": true }));
        }
        if method == TAKE && args["chat"] == TEAM_CHAT {
            if let Some(d) = args["data"].as_str() {
                take_payload.push_str(d);
            }
        }
        answer(&home_peers, key(&r.laptop), method, &args).unwrap()
    });
    assert!(
        !take_payload.is_empty(),
        "plain team chat still moved to older build"
    );
    assert!(
        !take_payload.contains(&code),
        "code secret must not be sent to a build that does not advertise workspace: true"
    );
}
