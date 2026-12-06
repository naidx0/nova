use super::*;
use crate::peers::commands::{self, now_ms, Peers, PeersApp};
use crate::peers::env::{spawn, EnvHandle, RootsOf};
use crate::peers::machine::{Machine, NetFactory};
use crate::peers::net::{MemNetwork, Net};
use crate::peers::testing::MemVault;
use seq_peer::circle::Circle;
use seq_peer::id::KeyId;
use sequence_core::envapi::Roots;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One throwaway computer: its peer node and chat store in a temp folder, its key in memory (never the OS store), the
/// notice accepted.
struct Pc {
    peers: Peers,
    store: Arc<Mutex<Store>>,
    key: KeyId,
    _dir: tempfile::TempDir,
}

fn mem(net: &MemNetwork) -> NetFactory {
    let net = net.clone();
    Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
}

fn machine(name: &str, net: &MemNetwork, dir: &tempfile::TempDir) -> Machine {
    let mut m = Machine::open(
        &dir.path().join("peers"),
        &MemVault::default(),
        name,
        mem(net),
        now_ms(),
    )
    .unwrap();
    m.acknowledge(now_ms()).unwrap();
    m.set_device_name(name);
    m
}

fn pc(name: &str, net: &MemNetwork) -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let m = machine(name, net, &dir);
    Pc {
        key: m.key(),
        peers: Arc::new(PeersApp::on(m)),
        store: Arc::new(Mutex::new(
            Store::open(dir.path().join("sequence.db")).unwrap(),
        )),
        _dir: dir,
    }
}

fn start(p: &Pc) -> EnvHandle {
    let roots: RootsOf = Box::new(|_: &Store| Roots::new(None, &[], &[]));
    spawn(p.store.clone(), p.peers.clone(), roots).expect("the node runs")
}

/// The first computer founds the circle and admits the others; each knows the first as the host.
fn circle_with_host(pcs: &[&Pc]) {
    let first = pcs[0]
        .peers
        .with_quiet(|m| Ok(m.identity().clone()))
        .unwrap();
    let mut c = Circle::found(&first, "Studio", 1);
    for p in &pcs[1..] {
        c.add(&first, p.key, "Laptop", 2).unwrap();
    }
    for p in pcs {
        p.peers
            .with_quiet(|m| {
                assert!(m.social.set_circle(c.entries()));
                m.go_online()?;
                m.sync_links();
                m.set_device_host(Some(pcs[0].key));
                Ok(())
            })
            .unwrap();
    }
}

fn api_of(p: &Pc) -> crate::Api {
    let hub = sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto).0;
    let dir = p._dir.path().to_path_buf();
    let live = crate::live::Live::new_in(
        p.store.clone(),
        hub.clone(),
        Default::default(),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(crate::NoEvents),
        dir.clone(),
        dir,
        Box::new(Vec::new),
    );
    assert!(live.peers.set(p.peers.clone()).is_ok());
    let api = crate::Api {
        store: p.store.clone(),
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Default::default(),
        events: Arc::new(crate::NoEvents),
        live: Default::default(),
    };
    assert!(api.live.set(live).is_ok());
    api
}

/// Pump `p`'s node and the stranger's (a computer or a friend not in the circle) until `done`.
fn until(what: &str, p: &Pc, other: &mut Machine, mut done: impl FnMut(&mut Machine) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        let now = now_ms();
        p.peers.with_quiet(|m| m.pump(now)).unwrap();
        other.pump(now).unwrap();
        if done(other) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("never happened: {what}");
}

/// The line this computer falls back on: the host's name, where new links are made.
fn line_on(p: &Pc) -> String {
    p.peers
        .with_quiet(|m| Ok(m.host_refusal()))
        .unwrap()
        .unwrap_err()
}

/// The command names the CORE-API section's table lists, read from the doc itself.
fn documented() -> Vec<String> {
    let doc = include_str!("../../../../../docs/CORE-API.md").replace('\r', "");
    let start = doc
        .find("\n## New links on the host")
        .expect("the section exists");
    let rest = &doc[start + 1..];
    let section = &rest[..rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3)];
    section
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split('`').next())
        .map(String::from)
        .collect()
}

/// The host's commands are the documented set, and the host answers each (any other command is the core's).
#[test]
fn every_host_command_is_documented_and_answered() {
    let mut doc = documented();
    doc.sort();
    let mut ours: Vec<String> = COMMANDS.iter().map(|c| c.to_string()).collect();
    ours.sort();
    assert_eq!(doc, ours);
    let studio = pc("Studio", &MemNetwork::new());
    for c in COMMANDS {
        assert!(answer(&studio.peers, c, &json!({})).is_some(), "{c}");
    }
    assert!(answer(&studio.peers, "threads_list", &json!({})).is_none());
}

/// The laptop is not the host: Add device makes the code on the studio, the computer that uses it waits there, the
/// laptop lists that wait with the studio's pairing number (the one the new computer shows) and its Link says yes on
/// the studio. The laptop's own node made no code and holds no ask. With the studio out of reach the laptop says the
/// host line, as before.
#[test]
fn a_device_code_is_made_on_the_host_and_its_join_is_answered_from_here() {
    let net = MemNetwork::new();
    let (studio, laptop) = (pc("Studio", &net), pc("Laptop", &net));
    circle_with_host(&[&studio, &laptop]);
    let (_there, _here) = (start(&studio), start(&laptop));
    let api = api_of(&laptop);
    assert!(
        api.devices_from_host() && !api_of(&studio).devices_from_host(),
        "the laptop's codes come from the studio, so its window asks off its own thread"
    );
    let code = api.devices_pair().expect("the studio makes it");
    assert!(code.link.ends_with(&code.code) && code.qr.len() == 29);

    let phone_dir = tempfile::tempdir().unwrap();
    let mut phone = machine("Phone", &net, &phone_dir);
    let now = now_ms();
    let r = phone
        .redeem_blocking(&code.link, true, now, || {
            studio.peers.with_quiet(|m| m.pump(now_ms())).unwrap();
        })
        .unwrap();
    assert_eq!(r["reply"], "pending", "{r}");
    until(
        "the studio holds the phone's ask",
        &studio,
        &mut phone,
        |_| {
            (studio.peers)
                .with_quiet(|m| Ok(m.device_list().waiting.len() == 1))
                .unwrap()
        },
    );
    let shown = phone.pair_number_with(&studio.key);
    let end = Instant::now() + Duration::from_secs(20);
    let wait = loop {
        let w = api.devices_list().unwrap().waiting;
        if !w.is_empty() || Instant::now() > end {
            break w;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(wait.len(), 1, "the studio's ask is listed here: {wait:?}");
    assert_eq!(
        (wait[0].name.as_str(), wait[0].pair_number.as_str()),
        ("Phone", shown.as_str())
    );
    assert!(wait[0].request.starts_with(ON_HOST), "{wait:?}");
    let mine = laptop
        .peers
        .with_quiet(|m| Ok((m.device_list().waiting, m.pending_joins())))
        .unwrap();
    assert_eq!(
        mine,
        (vec![], vec![]),
        "nothing waits on the laptop's own node"
    );

    api.devices_answer(wait[0].request.clone(), true).unwrap();
    assert!(
        (studio.peers)
            .with_quiet(|m| Ok(m.device_list().waiting.is_empty()))
            .unwrap(),
        "the yes was said on the studio"
    );
    until(
        "the phone hears the studio's yes",
        &studio,
        &mut phone,
        |p| !p.device_list().confirm.is_empty(),
    );

    net.cut(laptop.key, studio.key);
    assert_eq!(
        api.devices_pair().unwrap_err(),
        line_on(&laptop),
        "the studio out of reach: the host line"
    );
}

/// A friend code asked for on the laptop is made on the studio; the friend's ask waits there, is listed among the
/// laptop's asks, and the laptop's yes makes them the studio's friend.
#[test]
fn a_friend_code_is_made_on_the_host_and_its_ask_is_answered_from_here() {
    let net = MemNetwork::new();
    let (studio, laptop) = (pc("Studio", &net), pc("Laptop", &net));
    circle_with_host(&[&studio, &laptop]);
    let (_there, _here) = (start(&studio), start(&laptop));
    let api = api_of(&laptop);
    let made =
        commands::create_invite(&api, &laptop.peers, "friend".into(), None, None, None, None)
            .expect("the studio makes it");
    let ana_dir = tempfile::tempdir().unwrap();
    let mut ana = machine("Ana", &net, &ana_dir);
    let now = now_ms();
    let r = ana
        .redeem_blocking(made["link"].as_str().unwrap(), true, now, || {
            studio.peers.with_quiet(|m| m.pump(now_ms())).unwrap();
        })
        .unwrap();
    assert_eq!(r["reply"], "pending", "{r}");
    until("the studio holds Ana's ask", &studio, &mut ana, |_| {
        (studio.peers)
            .with_quiet(|m| Ok(m.pending_joins().len() == 1))
            .unwrap()
    });
    let end = Instant::now() + Duration::from_secs(20);
    let asks = loop {
        let a = commands::pending_joins(&laptop.peers).unwrap();
        if !a.is_empty() || Instant::now() > end {
            break a;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert_eq!(asks[0]["key"], ana.key().to_hex());
    let request = asks[0]["request"].as_str().unwrap().to_string();
    assert!(request.starts_with(ON_HOST), "{request}");
    commands::approve_join(&laptop.peers, request, true, None).unwrap();
    let friends = (studio.peers)
        .with_quiet(|m| Ok(m.social.friends().iter().map(|f| f.key).collect::<Vec<_>>()))
        .unwrap();
    assert_eq!(friends, vec![ana.key()], "Ana is the studio's friend");
}

/// An SSH link from the laptop takes its code from the studio, and the server's confirmation is answered only with the
/// number of the studio's ask for that code: none before the ask, none for another code.
#[test]
fn an_ssh_link_takes_its_number_from_the_host_s_ask_for_its_code() {
    let net = MemNetwork::new();
    let (studio, laptop) = (pc("Studio", &net), pc("Laptop", &net));
    circle_with_host(&[&studio, &laptop]);
    let (_there, _here) = (start(&studio), start(&laptop));
    let (id, code) = device_code(&laptop.peers, None)
        .expect("on the studio")
        .expect("the studio makes it");
    assert_eq!(pair_number(&laptop.peers, &id), None, "no ask yet");
    let server_dir = tempfile::tempdir().unwrap();
    let mut server = machine("Build Box", &net, &server_dir);
    let now = now_ms();
    server
        .redeem_blocking(&code.link, true, now, || {
            studio.peers.with_quiet(|m| m.pump(now_ms())).unwrap();
        })
        .unwrap();
    until(
        "the studio holds the server's ask",
        &studio,
        &mut server,
        |_| {
            (studio.peers)
                .with_quiet(|m| Ok(m.device_list().waiting.len() == 1))
                .unwrap()
        },
    );
    assert_eq!(
        pair_number(&laptop.peers, &id),
        Some(server.pair_number_with(&studio.key))
    );
    assert_eq!(pair_number(&laptop.peers, "another-code"), None);
}
