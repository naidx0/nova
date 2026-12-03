//! `seq-node`: this computer as a linked environment with no window (a server, a VPS, a build box). It opens the same
//! store, approval hub, run engine and peer node the app does, links to the person's other computers with a device
//! code the person types into their laptop (the same yes on both sides, with the same pairing number), or with
//! `--github` by their GitHub account (the device flow in the terminal, beside the node so the start never waits on it,
//! then the account's list says the yeses, `peers::github_link`; no agent CLI's sign-in is read or carried), and then
//! runs the turns its linked computers send it, in its work folder, on the agent CLIs installed there. It has no
//! screen: by the account it joins the circle a computer with a screen admits it to and admits nobody itself (alone on
//! the account, it shows a code), and a computer the account added gets nothing here (no run, no read, no answer, no
//! memory sync: `Machine::held_back`) until the person sees it on another computer or types `seen <name>` here. It joins
//! by the account once: removed, or its circle emptied, it says who removed it and links by the account again only
//! after the person types `link` here, or by the code it then shows (`Machine::linked_once`). `seqd` stays free of
//! network code (`crates/seq-guards`); this binary is where a server's network lives.
use crate::peers::commands::{spawn_pump, Peers};
use crate::peers::machine::Machine;
use crate::{Api, R};
use sequence_core::approval::ApprovalHub;
use sequence_core::store::Store;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

/// What the node has shown and asked so far.
#[derive(Default)]
pub struct Linking {
    /// The device code on screen and when it runs out.
    code: Option<(String, i64)>,
    /// The join it asked about, waiting for a typed answer.
    asking: Option<String>,
    /// The computer whose code this one used (`--join`) and that said yes, waiting for this side's typed yes.
    confirming: Option<String>,
    /// How this computer links.
    pub by: By,
    /// "Linked." is on screen already (this side's typed yes), so `--until-linked` does not say it twice.
    said_linked: bool,
    /// The computers that wait for the person said so far, and whether `seen` was offered (this server was seen).
    told: std::collections::HashMap<seq_peer::id::KeyId, bool>,
    /// That this server lost its links is on screen, until it links again.
    said_unlinked: bool,
}

/// How a node links to the person's other computers.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// With a device code of its own, shown in the terminal.
    #[default]
    OwnCode,
    /// With another computer's code (`--join`): it shows none of its own.
    TheirCode,
    /// By the person's GitHub account (`--github`): the account's list says the yeses; it shows no code and asks nothing.
    Account,
}

/// The device code as text a terminal shows as a QR code (two characters per module, dark as full blocks).
pub fn qr_text(rows: &[Vec<bool>]) -> String {
    let mut s = String::new();
    for row in rows {
        for &dark in row {
            s.push_str(if dark { "\u{2588}\u{2588}" } else { "  " });
        }
        s.push('\n');
    }
    s
}

/// One pass of linking: a device code while no computer is linked (a new one when it runs out, none after `--join` or
/// `--github`), a question for each computer that asks to link or whose code this one used and that said yes, and the
/// typed answer to it (`yes` links once the pairing numbers match; anything else says no). Each computer the account
/// linked is said once.
pub fn link_step(
    m: &mut Machine,
    l: &mut Linking,
    answer: Option<String>,
    out: &mut dyn Write,
    now: i64,
) -> R<()> {
    if let Some(name) = answer
        .as_deref()
        .and_then(|a| a.trim().strip_prefix("seen "))
    {
        let _ = writeln!(out, "{}", see_here(m, name.trim(), now));
        return Ok(());
    }
    let linked = m.device_list().devices.iter().any(|d| !d.this);
    if answer.as_deref().map(str::trim) == Some("link") {
        let said = match (linked, l.by) {
            (true, _) => "This computer is linked already.",
            (false, By::Account) => {
                m.link_by_account_again()?;
                "Your GitHub account links this computer once more, when a computer with a screen on it admits it."
            }
            (false, _) => {
                "This computer links by a code: start it with --github to link by your account."
            }
        };
        let _ = writeln!(out, "{said}");
        return Ok(());
    }
    if linked {
        l.said_unlinked = false;
    } else if m.linked_once() && !l.said_unlinked {
        let list = m.device_list();
        let who = (list.ended_there.last())
            .map(|e| format!("{} removed this computer.", e.name))
            .unwrap_or_else(|| "This computer is no longer linked.".into());
        let how = match l.by {
            By::Account => {
                "It does not link by your GitHub account again on its own: type link here to let it, or use the code \
                 below."
            }
            By::OwnCode => "To link it again, use the code below.",
            By::TheirCode => "To link it again, start it with a new code from your laptop (--join).",
        };
        l.said_unlinked = writeln!(out, "{who} {how}").is_ok();
    }
    let waiting = waiting_here(m);
    for j in crate::peers::github_link::joined(m) {
        // Told only once the line is written: one a closed or full terminal never took is said at the next step. One
        // that waits is said below, with how to let it in.
        let waits = waiting.iter().any(|(k, _)| k.to_hex() == j.key);
        if waits || writeln!(out, "Linked {} through your GitHub account.", j.name).is_ok() {
            crate::peers::github_link::joined_seen(m, &j.key)?;
            l.said_linked |= !waits;
        }
    }
    let seen = m.social.is_seen(&m.key());
    for (k, name) in &waiting {
        if l.told.get(k) == Some(&seen) {
            continue;
        }
        // `seen` takes its short key, which no other computer shares (or its name, while no other has it).
        let how = match seen {
            false => ".".to_string(),
            true => format!(", or type: seen {}", k.short()),
        };
        let said = writeln!(
            out,
            "{name} ({}) linked through your GitHub account. It runs nothing here until you confirm it on another \
             computer{how}",
            k.short()
        );
        if said.is_ok() {
            l.told.insert(*k, seen);
        }
    }
    let list = m.device_list();
    if let (Some(req), Some(a)) = (l.asking.clone(), answer.clone()) {
        let yes = a.trim().eq_ignore_ascii_case("yes");
        m.approve_join(&req, yes, now)?;
        let said = if yes {
            "Linked here. Confirm on the other computer."
        } else {
            "Not linked."
        };
        let _ = writeln!(out, "{said}");
        l.asking = None;
        l.code = None;
        return Ok(());
    }
    if let (Some(key), Some(a)) = (l.confirming.clone(), answer) {
        let yes = a.trim().eq_ignore_ascii_case("yes");
        m.confirm_pairing(&key, yes, now)?;
        let _ = writeln!(out, "{}", if yes { "Linked." } else { "Not linked." });
        l.confirming = None;
        l.said_linked = yes;
        return Ok(());
    }
    // Signed in to the account, the account's list says the yeses: for a listed computer's code this one used, and
    // for an ask, which came from a code read off the list, so nothing is asked here. A server leaves no code on the
    // list: an ask there came from the code it showed, and waits for the typed yes.
    let typed = l.by != By::Account || m.social.is_headless();
    if l.asking.is_none() && l.confirming.is_none() && typed {
        if let Some(c) = list.confirm.first().filter(|_| l.by != By::Account) {
            let _ = writeln!(
                out,
                "{} said yes to linking this computer. Pairing number {}. If the other screen shows the same \
                 number, type yes:",
                c.name, c.pair_number
            );
            l.confirming = Some(c.request.clone());
            return Ok(());
        }
        if let Some(w) = list.waiting.first() {
            let _ = writeln!(
                out,
                "{} asks to link with this computer. Pairing number {}. If the other screen shows the same number, \
                 type yes:",
                w.name, w.pair_number
            );
            l.asking = Some(w.request.clone());
            return Ok(());
        }
    }
    let expired = l.code.as_ref().is_some_and(|(_, at)| *at <= now);
    // A code names the relay its maker listens on: none is shown until one of this computer's relays is connected.
    let relays = m.peers_status()["relay_list"].clone();
    let on_relay = relays
        .as_array()
        .is_none_or(|l| l.is_empty() || l.iter().any(|r| r["state"] == "connected"));
    // By the account a server shows its own code while it is alone there, or once it was linked and lost its links.
    let own =
        l.by == By::OwnCode || (l.by == By::Account && (m.account_alone() || m.linked_once()));
    let idle = l.asking.is_none() && l.confirming.is_none() && own;
    if !linked && on_relay && idle && (l.code.is_none() || expired) {
        let c = m.device_code(now)?;
        let _ = writeln!(
            out,
            "To link this computer, open Devices on your laptop, choose Link a computer and enter:\n\n    {}\n\nor \
             open {}\n\n{}",
            c.code,
            c.link,
            qr_text(&c.qr)
        );
        l.code = Some((c.code, c.expires_at));
    }
    Ok(())
}

/// The computers that wait for the person to see them here, by name.
fn waiting_here(m: &Machine) -> Vec<(seq_peer::id::KeyId, String)> {
    (m.device_list().devices.into_iter())
        .filter(|d| !d.this)
        .filter_map(|d| {
            let k = seq_peer::id::KeyId::from_hex(&d.key).filter(|k| m.held_back(k))?;
            Some((k, d.name))
        })
        .collect()
}

/// `seen <name>` or `seen <short key>`: the person says the computer that waits by that name or key is theirs. A name
/// two computers that wait share is refused. What happened, to print.
fn see_here(m: &mut Machine, said: &str, now: i64) -> String {
    let waiting = waiting_here(m);
    let by_key = (waiting.iter()).find(|(k, _)| k.short().eq_ignore_ascii_case(said));
    let named: Vec<_> = (waiting.iter())
        .filter(|(_, n)| n.trim().eq_ignore_ascii_case(said))
        .collect();
    let (k, name) = match (by_key, named.as_slice()) {
        (Some(one), _) => one.clone(),
        (None, [one]) => (*one).clone(),
        (None, []) => return "No computer waits by that name.".into(),
        (None, [_, ..]) => {
            return format!(
                "Two computers that wait are called {said}: type seen and the key shown with the one you mean."
            )
        }
    };
    if !m.social.is_seen(&m.key()) {
        return "Confirm this computer on another of yours first.".into();
    }
    if !m.see(&k, now) || m.held_back(&k) {
        return "That did not go in. Try again.".into();
    }
    format!("{name} can use this computer now.")
}

/// How often (seconds) the GitHub keeper looks whether the sign-in still holds.
pub const KEEP_CHECK_S: u64 = 60;

/// `seq-node --github`, beside the node while it runs: keeps this computer signed in to GitHub in `store`. With no
/// session it prints the device code and where to enter it once and waits for the person's yes on github.com; the
/// linker's token source picks the session up when it lands, so nothing waits on it. A sign-in that cannot start yet
/// (GitHub not reached: a server that boots before its network) is said once and tried again each [`KEEP_CHECK_S`]; one
/// that cannot start as things are (GitHub refused it, or this run may not reach GitHub), a code that runs out, or a
/// sign-in that fails, is said in one line and the node carries on with the links it has. A session that ends while the
/// node runs (GitHub refused to renew it: its refresh token was revoked or ran out, and `github_app::token` signed out)
/// is said in one line and the code is offered again the same way. `stop` ends it between checks.
pub fn keep_github_session(
    fetch: &dyn seq_accounts::oauth::mcp::Fetch,
    store: &dyn seq_vault::Store,
    out: &mut dyn Write,
    sleep: &dyn Fn(u64),
    now: &dyn Fn() -> u64,
    stop: &dyn Fn() -> bool,
) -> R<()> {
    use crate::github_app as app;
    let id = app::client_id();
    let carry = "This computer carries on with the links it has.";
    if app::signed_in(store) {
        let _ = writeln!(out, "Signed in to GitHub.");
    }
    // Whether a start GitHub did not answer was said: once, until one starts.
    let mut told = false;
    loop {
        if !app::signed_in(store) {
            let p = match app::start(fetch, &id, now()) {
                Ok(p) => p,
                Err(why) if app::may_start_later(&why) => {
                    if !std::mem::replace(&mut told, true) {
                        let _ = writeln!(
                            out,
                            "The GitHub sign-in did not start: {why} It tries again each minute. {carry}"
                        );
                    }
                    sleep(KEEP_CHECK_S);
                    if stop() {
                        return Ok(());
                    }
                    continue;
                }
                Err(why) => {
                    let _ = writeln!(out, "The GitHub sign-in did not start: {why} {carry}");
                    return Ok(());
                }
            };
            told = false;
            let _ = writeln!(
                out,
                "To link this computer by your GitHub account, open {} and enter:\n\n    {}\n",
                p.verification_uri, p.user_code
            );
            match app::wait(fetch, store, &id, &p, &AtomicBool::new(false), sleep, now) {
                Ok(()) => {
                    let _ = writeln!(out, "Signed in to GitHub.");
                }
                Err(why) if why == app::EXPIRED => {
                    let _ = writeln!(out, "The GitHub code ran out. {carry}");
                    return Ok(());
                }
                Err(why) => {
                    let _ = writeln!(out, "The GitHub sign-in stopped: {why} {carry}");
                    return Ok(());
                }
            }
        }
        sleep(KEEP_CHECK_S);
        if stop() {
            return Ok(());
        }
        if !app::signed_in(store) {
            let _ = writeln!(
                out,
                "GitHub ended this computer's sign-in (revoked or run out). To keep linking by your account, sign in again."
            );
        }
    }
}

/// The app's back end without a window: the store in `store_dir`, the run engine and harness socket beside it, and
/// `peers` started on it (its pump, the memory sync between the person's computers). The same pieces the app boots.
pub fn boot(store_dir: &Path, data: &Path, home: PathBuf, peers: Peers) -> R<Arc<Api>> {
    std::fs::create_dir_all(store_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    sequence_core::providers::set_data_dir(data);
    let db = store_dir.join("sequence.db");
    let store = Arc::new(Mutex::new(Store::open(&db).map_err(|e| e.to_string())?));
    sequence_core::connectors::flip_interim_grants(&store.lock().unwrap())
        .map_err(|e| e.to_string())?;
    sequence_core::connectors::flip_old_agents(&store.lock().unwrap())?;
    let mode = sequence_core::router::load(&data.join("agent-settings.json")).permission;
    let (hub, mut asks) = ApprovalHub::new(mode);
    let rules = store.lock().unwrap().rules().unwrap_or_default();
    let s2 = store.clone();
    hub.load_rules(rules, move |r| {
        let _ = s2.lock().unwrap().add_rule(r);
    });
    crate::rt::spawn(async move { while asks.recv().await.is_some() {} });
    let socket = store_dir.join("approvals.sock");
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let (events, _rx) = crate::channel_events();
    let live = crate::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        socket.clone(),
        crate::seqd_path().into(),
        events.clone(),
        data.to_path_buf(),
        home,
        Box::new(seq_clis::detect),
    );
    let harness: Arc<dyn seq_mcp::Harness> = Arc::new(crate::live::AppHarness(live.clone()));
    let s2 = socket.clone();
    crate::rt::spawn(async move {
        if let Err(e) = seq_mcp::serve_socket(&s2, harness).await {
            eprintln!("The approvals socket stopped: {e}. Agents cannot ask for approval here.");
        }
    });
    let api = Arc::new(Api {
        store,
        trace_db_path: Some(db),
        hub,
        socket,
        runs,
        events,
        live: OnceLock::from(live.clone()),
    });
    let _ = live.api.set(Arc::downgrade(&api));
    api.watch_chat_changes();
    // Requests a linked computer's runs opened here are read, settled and watched as in the app.
    live.start_pr_poll();
    if live.peers.set(peers.clone()).is_ok() {
        spawn_pump(live.clone(), peers.clone());
        crate::peers::sync::spawn(live.store.clone(), live.events.clone(), peers.clone());
        // A server is one of the person's computers too: its threads, projects and folders (peers/env.rs).
        crate::peers::env::spawn(
            live.store.clone(),
            peers,
            Box::new(|s: &sequence_core::Store| sequence_core::envapi::Roots::here(s)),
        );
    }
    Ok(api)
}

/// `seq-node --host-mailbox <addr>`: serve the friends' mailbox (`memberrelay`, the server `seqd member-relay` runs)
/// on `addr` for as long as the process lives; the address it bound.
pub fn host_mailbox(addr: &str) -> R<std::net::SocketAddr> {
    let l = std::net::TcpListener::bind(addr)
        .map_err(|e| format!("cannot host the mailbox on {addr}: {e}"))?;
    let at = l.local_addr().map_err(|e| e.to_string())?;
    std::thread::spawn(move || sequence_core::memberrelay::serve(l));
    Ok(at)
}

/// The pieces only the `seq-node` binary needs: its arguments and its loop.
#[cfg(feature = "peers")]
mod main_loop {
    use super::{boot, keep_github_session, link_step, By, Linking};
    use crate::peers::commands::{now_ms, redeem_invite, start_with, Peers};
    use crate::peers::machine::NetFactory;
    use crate::peers::RelaysSetting;
    use crate::R;
    use seq_peer::id::KeyVault;
    use seq_peer::iroh::IrohOptions;
    use std::io::BufRead;
    use std::path::PathBuf;
    use std::sync::{mpsc, Arc};

    const NOTICE: &str = "Linking this computer lets your other computers run agents here, in the work folder, with the \
    agent CLIs installed here and their sign-ins. Pass --accept-notice to agree.";

    fn arg(args: &[String], name: &str) -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    }

    /// `seq-node`'s life: the arguments, the peer node and the back end, then linking for as long as it runs. `tune`
    /// sees the transport's options before each start (the binary leaves them as they are; a test may trust its local
    /// relay's certificate).
    pub fn run(args: &[String], tune: fn(&mut IrohOptions)) -> R<()> {
        if args.iter().any(|a| a == "--help" || a == "-h") {
            println!(
                "seq-node --work <folder> [--name <name>] [--relays public|off|<url>,...] [--join <code> | --github] \
                 [--until-linked] [--host-mailbox <addr>] --accept-notice"
            );
            return Ok(());
        }
        if args.iter().any(|a| a == "--version") {
            println!("seq-node {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        let github = args.iter().any(|a| a == "--github");
        if github && arg(args, "--join").is_some() {
            return Err(
                "--github links by your GitHub account and --join by a code: use one".into(),
            );
        }
        let work = PathBuf::from(
            arg(args, "--work").ok_or("--work <folder> is where linked computers' runs happen")?,
        );
        if !work.is_dir() {
            return Err(format!("{} is not a folder", work.display()));
        }
        if !args.iter().any(|a| a == "--accept-notice") {
            return Err(NOTICE.into());
        }
        let data = sequence_core::fakeguard::data_dir(None)?;
        let home = sequence_core::fakeguard::user_home()?;
        let name = arg(args, "--name").unwrap_or_else(|| "server".into());
        let relays = match arg(args, "--relays").as_deref() {
            None => None,
            Some("public") => Some(RelaysSetting::Public),
            Some("off") => Some(RelaysSetting::Off),
            Some(list) => Some(RelaysSetting::Custom(
                list.split(',').map(|u| u.trim().to_string()).collect(),
            )),
        };
        // H1: a mailbox for friends' invites and accepts (`memberrelay`, the same server as `seqd member-relay`),
        // on a local address the person puts behind their own TLS; its https address goes on their card.
        if let Some(addr) = arg(args, "--host-mailbox") {
            let at = super::host_mailbox(&addr)?;
            println!("Hosting a mailbox for friends on http://{at}");
        }
        let factory: NetFactory = Box::new(move |id, s| {
            let mut s = s.clone();
            if let Some(r) = &relays {
                s.relays = r.clone();
            }
            s.check()?;
            let mut o = crate::peers::iroh_net::options(&id.key(), &s);
            tune(&mut o);
            let net = crate::peers::iroh_net::IrohNet::with_options(id, o)?;
            Ok(Box::new(net) as Box<dyn crate::peers::net::Net>)
        });
        let dir = data.join("node").join("peers");
        // The OS credential store when this computer has one; a key file only this user can read when it does not.
        let user = crate::Api::user_name();
        let os = crate::peers::vault::OsVault;
        let kept = os.load("machine");
        // The GitHub sign-in lives where the key does; with no credential store, only while seq-node runs (never a file).
        let session: Arc<dyn seq_vault::Store + Send + Sync> = match kept {
            Ok(_) => Arc::from(seq_vault::default_store()),
            Err(_) => Arc::new(seq_vault::MemStore::default()),
        };
        let on_os = kept.is_ok();
        let app = match kept {
            Ok(_) => start_with(&dir, &os, factory, &user, Some(home.clone())),
            #[cfg(unix)]
            Err(_) => {
                let keys = crate::peers::keyfile::FileVault(data.join("node").join("keys"));
                eprintln!(
                    "No credential store on this computer: its key is kept in {}, which only this user can read.",
                    keys.0.display()
                );
                start_with(&dir, &keys, factory, &user, Some(home.clone()))
            }
            #[cfg(not(unix))]
            Err(why) => return Err(why),
        };
        let peers: Peers = Arc::new(app);
        if !peers.running() {
            return Err("the peer node did not start".into());
        }
        peers.with(|m| {
            m.set_device_name(&name);
            m.set_headless(true);
            m.acknowledge(now_ms())?;
            m.choose_device_folder(work.clone(), now_ms())
        })?;
        let _api = boot(&data.join("node"), &data, home, peers.clone())?;
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let linked = |p: &Peers| {
            p.with(|m| Ok::<_, String>(m.device_list().devices.iter().any(|d| !d.this)))
        };
        let mut l = Linking::default();
        // A code made on the laptop (Devices, Link a server): this computer joins with it and shows none of its own.
        if let Some(code) = arg(args, "--join").filter(|_| !linked(&peers).unwrap_or(false)) {
            l.by = By::TheirCode;
            let go = |join| {
                crate::rt::block_on(redeem_invite(&peers, code.clone(), Some(join), None, None))
            };
            let shown = go(false)?;
            let reply = if shown.get("offer").is_some() {
                go(true)?
            } else {
                shown
            };
            match reply["reply"].as_str() {
                Some("pending") => println!(
                    "Asked to link. Say yes on your laptop; this computer then asks for yours."
                ),
                _ => {
                    return Err(format!(
                        "the code was not taken: {}",
                        reply["why"].as_str().unwrap_or("no answer")
                    ))
                }
            }
        }
        if github {
            l.by = By::Account;
            if !on_os {
                println!(
                    "No credential store on this computer: the GitHub sign-in lasts while seq-node runs. The link stays."
                );
            }
            // The sign-in waits beside the node, never in front of it: the linker picks the session up when it lands.
            let kept = session.clone();
            std::thread::spawn(move || {
                let sleep = |s: u64| std::thread::sleep(std::time::Duration::from_secs(s));
                let _ = keep_github_session(
                    &crate::github_app::Site::here(),
                    &*kept,
                    &mut std::io::stdout(),
                    &sleep,
                    &crate::github_app::now_ms,
                    &|| false,
                );
            });
            let token = move || crate::peers::github_link::token_in(&*session);
            crate::peers::github_link::spawn_with(peers.clone(), Box::new(token), false);
        }
        let until = args.iter().any(|a| a == "--until-linked");
        loop {
            let answer = rx.try_recv().ok();
            let mut out = std::io::stdout();
            peers.with(|m| link_step(m, &mut l, answer, &mut out, now_ms()))?;
            if until && linked(&peers)? {
                if !l.said_linked {
                    println!("Linked.");
                }
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
}
#[cfg(feature = "peers")]
pub use main_loop::run;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peers::machine::NetFactory;
    use crate::peers::net::{MemNetwork, Net};
    use crate::peers::store::PeerDb;
    use crate::peers::testing::MemVault;

    const T0: i64 = 1_792_600_000_000;

    fn machine(net: &MemNetwork, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m =
            Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap();
        m.acknowledge(T0).unwrap();
        m
    }

    #[test]
    fn a_server_shows_a_code_asks_for_the_typed_yes_and_links() {
        let net = MemNetwork::default();
        let (mut node, mut laptop) = (machine(&net, "Rae"), machine(&net, "Rae"));
        node.set_device_name("build-box");
        laptop.set_device_name("Rae's laptop");
        let work = tempfile::tempdir().unwrap();
        node.choose_device_folder(work.path().to_path_buf(), T0)
            .unwrap();
        let (mut l, mut out, mut now) = (Linking::default(), Vec::<u8>::new(), T0);
        link_step(&mut node, &mut l, None, &mut out, now).unwrap();
        let shown = String::from_utf8(out.clone()).unwrap();
        let code = l.code.clone().unwrap().0;
        assert!(
            shown.contains(&code) && shown.contains('\u{2588}'),
            "{shown}"
        );
        // The laptop enters the code; the node asks, with the number both screens show.
        let r = laptop
            .redeem_blocking(&code, true, now, || {
                node.pump(now).unwrap();
            })
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let ask = |node: &mut Machine, l: &mut Linking, out: &mut Vec<u8>, now: i64| {
            node.pump(now).unwrap();
            link_step(node, l, None, out, now).unwrap();
            l.asking.is_some()
        };
        while !ask(&mut node, &mut l, &mut out, now) {
            now += 20;
            laptop.pump(now).unwrap();
            assert!(now < T0 + 30_000, "the join never arrived");
        }
        let number = node.pair_number_with(&laptop.key());
        assert!(String::from_utf8(out.clone()).unwrap().contains(&number));
        // Anything but yes is a no; yes links once the laptop's person says yes too.
        link_step(&mut node, &mut l, Some("yes\n".into()), &mut out, now).unwrap();
        now += crate::peers::machine::REDEEM_RETRY_MS;
        for _ in 0..1500 {
            now += 20;
            node.pump(now).unwrap();
            laptop.pump(now).unwrap();
            if !laptop.device_list().confirm.is_empty() {
                break;
            }
        }
        laptop
            .confirm_pairing(&node.key().to_hex(), true, now)
            .unwrap();
        for _ in 0..1500 {
            now += 20;
            node.pump(now).unwrap();
            laptop.pump(now).unwrap();
            if node.device_list().devices.iter().any(|d| !d.this) {
                break;
            }
        }
        assert!(node
            .device_list()
            .devices
            .iter()
            .any(|d| !d.this && d.name == "Rae's laptop"));
        // Linked: no new code is shown.
        let before = out.len();
        link_step(&mut node, &mut l, None, &mut out, now + 10 * 60_000).unwrap();
        assert_eq!(out.len(), before);
    }

    #[test]
    fn a_server_that_joins_shows_no_code_and_links_on_the_typed_yes() {
        let net = MemNetwork::default();
        let (mut node, mut laptop) = (machine(&net, "Rae"), machine(&net, "Rae"));
        node.set_device_name("build-box");
        laptop.set_device_name("Rae's laptop");
        let work = tempfile::tempdir().unwrap();
        node.choose_device_folder(work.path().to_path_buf(), T0)
            .unwrap();
        let lwork = tempfile::tempdir().unwrap();
        laptop
            .choose_device_folder(lwork.path().to_path_buf(), T0)
            .unwrap();
        let mut now = T0;
        let code = laptop.device_code(now).unwrap().code;
        let r = node
            .redeem_blocking(&code, true, now, || {
                laptop.pump(now).unwrap();
            })
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let (mut l, mut out) = (
            Linking {
                by: By::TheirCode,
                ..Linking::default()
            },
            Vec::<u8>::new(),
        );
        link_step(&mut node, &mut l, None, &mut out, now).unwrap();
        assert!(
            out.is_empty(),
            "a server that joined shows no code of its own"
        );
        // A typed line before anything asks is not an answer to anything.
        link_step(&mut node, &mut l, Some("yes\n".into()), &mut out, now).unwrap();
        assert!(node.device_list().devices.iter().all(|d| d.this));
        // The laptop's person says yes; the server shows the pairing number and waits for its own typed yes.
        while laptop.device_list().waiting.is_empty() {
            now += 20;
            node.pump(now).unwrap();
            laptop.pump(now).unwrap();
            assert!(now < T0 + 30_000, "the join never reached the laptop");
        }
        let req = laptop.device_list().waiting[0].request.clone();
        laptop.approve_join(&req, true, now).unwrap();
        while l.confirming.is_none() {
            now += 20;
            node.pump(now).unwrap();
            laptop.pump(now).unwrap();
            link_step(&mut node, &mut l, None, &mut out, now).unwrap();
            assert!(now < T0 + 60_000, "the laptop's yes never arrived");
        }
        let shown = String::from_utf8(out.clone()).unwrap();
        assert!(
            shown.contains("Rae's laptop said yes")
                && shown.contains(&node.pair_number_with(&laptop.key())),
            "{shown}"
        );
        assert!(
            node.device_list().devices.iter().all(|d| d.this),
            "not linked before the typed yes"
        );
        link_step(&mut node, &mut l, Some("yes\n".into()), &mut out, now).unwrap();
        assert!(String::from_utf8(out.clone())
            .unwrap()
            .ends_with("Linked.\n"));
        assert!(node
            .device_list()
            .devices
            .iter()
            .any(|d| !d.this && d.name == "Rae's laptop"));
    }

    /// A GitHub device flow that answers each POST from a queue and counts them.
    struct DeviceFlow(Mutex<Vec<&'static str>>, std::sync::atomic::AtomicUsize);

    impl seq_accounts::oauth::mcp::Fetch for DeviceFlow {
        fn get_url(&self, _: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            Err(seq_accounts::oauth::mcp::Failed::Other("no GET".into()))
        }
        fn post_form(&self, _: &str, _: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            (self.0.lock().unwrap().pop().map(String::from)).ok_or(
                seq_accounts::oauth::mcp::Failed::Other("no answer left".into()),
            )
        }
        fn post_json(&self, _: &str, _: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            Err(seq_accounts::oauth::mcp::Failed::Other("no JSON".into()))
        }
    }

    const CODE: &str = r#"{"device_code":"dc1","user_code":"WDJB-MJHT","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#;
    const CODE_2: &str = r#"{"device_code":"dc2","user_code":"QRST-2345","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#;
    const PENDING: &str = r#"{"error":"authorization_pending"}"#;

    /// `seq-node --github` signs in with GitHub's device flow in the terminal: the code and where to enter it, then the
    /// wait for the person's yes on github.com. The session is kept in the node's store, never a file; signed in
    /// already, it asks GitHub nothing.
    /// Contract change: the sign-in ran before the node started and held it until the person said yes; the keeper now
    /// runs beside the node (`keep_github_session`), so these lines come from it.
    #[test]
    fn a_server_signs_in_to_github_in_the_terminal() {
        let gh = DeviceFlow(
            Mutex::new(vec![
                r#"{"access_token":"tok_node","expires_in":28800}"#,
                PENDING,
                CODE,
            ]),
            Default::default(),
        );
        let store = seq_vault::MemStore::default();
        let mut out = Vec::new();
        keep_github_session(&gh, &store, &mut out, &|_| {}, &|| 2_000, &|| true).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert!(
            shown.contains("WDJB-MJHT") && shown.contains("https://github.com/login/device"),
            "the code and where to enter it: {shown}"
        );
        assert!(
            crate::github_app::signed_in(&store),
            "kept in the node's store"
        );
        let mut again = Vec::new();
        keep_github_session(&gh, &store, &mut again, &|_| {}, &|| 3_000, &|| true).unwrap();
        assert_eq!(
            gh.1.load(std::sync::atomic::Ordering::SeqCst),
            3,
            "nothing asked when signed in"
        );
        assert!(!String::from_utf8(again).unwrap().contains("WDJB-MJHT"));
    }

    /// A terminal several threads write to.
    #[derive(Clone, Default)]
    struct Screen(Arc<Mutex<Vec<u8>>>);

    impl Write for Screen {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Screen {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    /// A GitHub that keeps the code pending until the person says yes.
    #[derive(Default)]
    struct Later {
        yes: std::sync::atomic::AtomicBool,
    }

    impl seq_accounts::oauth::mcp::Fetch for Later {
        fn get_url(&self, _: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            Err(seq_accounts::oauth::mcp::Failed::Other("no GET".into()))
        }
        fn post_form(
            &self,
            url: &str,
            _: &str,
        ) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            let yes = self.yes.load(std::sync::atomic::Ordering::SeqCst);
            Ok(match () {
                _ if url.ends_with("/login/device/code") => CODE,
                _ if yes => r#"{"access_token":"tok_node","expires_in":28800}"#,
                _ => PENDING,
            }
            .into())
        }
        fn post_json(&self, _: &str, _: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            Err(seq_accounts::oauth::mcp::Failed::Other("no JSON".into()))
        }
    }

    /// On a server with no credential store, the node does not wait for the code: the keeper prints it once and waits
    /// beside the node, and the linker's token source picks the session up when the person's yes lands.
    #[test]
    fn a_server_signs_in_beside_the_node_and_the_linker_picks_the_session_up() {
        use crate::github_app as app;
        let (gh, store) = (
            Arc::new(Later::default()),
            Arc::new(seq_vault::MemStore::default()),
        );
        let (screen, stop) = (
            Screen::default(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        let keeper = {
            let (gh, store, mut screen, stop) =
                (gh.clone(), store.clone(), screen.clone(), stop.clone());
            std::thread::spawn(move || {
                let sleep = |_| std::thread::sleep(std::time::Duration::from_millis(2));
                let stop = || stop.load(std::sync::atomic::Ordering::SeqCst);
                keep_github_session(&*gh, &*store, &mut screen, &sleep, &|| 2_000, &stop)
            })
        };
        let soon = |what: &str, done: &dyn Fn() -> bool| {
            let t = std::time::Instant::now();
            while !done() {
                assert!(t.elapsed() < std::time::Duration::from_secs(5), "{what}");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        soon("the code is shown", &|| screen.text().contains("WDJB-MJHT"));
        let token = || app::token(&*store, &*gh, &app::client_id(), 2_000);
        assert_eq!(token(), None, "no session yet, and nothing waits on it");
        gh.yes.store(true, std::sync::atomic::Ordering::SeqCst);
        soon("the session lands", &|| app::signed_in(&*store));
        assert_eq!(
            token().as_deref(),
            Some("tok_node"),
            "the linker's token source has it"
        );
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        keeper.join().unwrap().unwrap();
        assert_eq!(
            screen.text().matches("WDJB-MJHT").count(),
            1,
            "the code shown once"
        );
    }

    /// GitHub not reached for its first `down` calls (the network is not up yet), then answered by `then`.
    struct Offline(std::sync::atomic::AtomicUsize, DeviceFlow);

    impl seq_accounts::oauth::mcp::Fetch for Offline {
        fn get_url(&self, url: &str) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            self.1.get_url(url)
        }
        fn post_form(
            &self,
            url: &str,
            form: &str,
        ) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            use std::sync::atomic::Ordering::SeqCst;
            if self
                .0
                .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                .is_ok()
            {
                return Err(seq_accounts::oauth::mcp::Failed::Other(
                    "curl: (6) Could not resolve host: github.com".into(),
                ));
            }
            self.1.post_form(url, form)
        }
        fn post_json(
            &self,
            url: &str,
            body: &str,
        ) -> Result<String, seq_accounts::oauth::mcp::Failed> {
            self.1.post_json(url, body)
        }
    }

    /// A server that boots before its network is up cannot start the sign-in: it says so once, looks again each
    /// [`KEEP_CHECK_S`], and signs in once GitHub answers.
    #[test]
    fn a_server_that_boots_before_its_network_signs_in_once_it_is_up() {
        use crate::github_app as app;
        let gh = Offline(
            3.into(),
            DeviceFlow(
                Mutex::new(vec![
                    r#"{"access_token":"tok_node","expires_in":28800}"#,
                    CODE,
                ]),
                Default::default(),
            ),
        );
        let store = seq_vault::MemStore::default();
        let checks = std::cell::Cell::new(0);
        let sleep = |s: u64| checks.set(checks.get() + usize::from(s == KEEP_CHECK_S));
        let mut out = Vec::new();
        let stop = || app::signed_in(&store) || checks.get() > 10;
        keep_github_session(&gh, &store, &mut out, &sleep, &|| 2_000, &stop).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert!(
            app::signed_in(&store),
            "signed in once the network was up: {shown}"
        );
        assert_eq!(
            shown.matches("did not start").count(),
            1,
            "said once: {shown}"
        );
        assert_eq!(shown.matches("WDJB-MJHT").count(), 1, "{shown}");
        assert!(
            checks.get() >= 3,
            "it waited between tries: {}",
            checks.get()
        );
    }

    /// An answer that cannot change stops the keeper after one line, with no wait: a run that may not reach GitHub,
    /// and GitHub refusing the sign-in.
    #[test]
    fn a_server_whose_sign_in_cannot_start_says_so_once_and_stops() {
        let refused =
            crate::github_app::Site::on(&seq_vault::Backend::Profile(std::env::temp_dir()));
        let disabled = DeviceFlow(
            Mutex::new(vec![
                r#"{"error":"device_flow_disabled","error_description":"Device flow is disabled for this app."}"#,
            ]),
            Default::default(),
        );
        let gates: [&dyn seq_accounts::oauth::mcp::Fetch; 2] = [&refused, &disabled];
        for gh in gates {
            let store = seq_vault::MemStore::default();
            let waits = std::cell::Cell::new(0);
            let mut out = Vec::new();
            let sleep = |_| waits.set(waits.get() + 1);
            keep_github_session(gh, &store, &mut out, &sleep, &|| 2_000, &|| false).unwrap();
            let shown = String::from_utf8(out).unwrap();
            assert_eq!(
                shown.lines().filter(|l| !l.trim().is_empty()).count(),
                1,
                "{shown}"
            );
            assert!(shown.contains("did not start"), "{shown}");
            assert_eq!(waits.get(), 0, "no wait: {shown}");
        }
    }

    /// A code nobody enters runs out: the node says so in one line and carries on with the links it has.
    #[test]
    fn a_server_whose_code_runs_out_says_so_once_and_carries_on() {
        let gh = DeviceFlow(Mutex::new(vec![CODE]), Default::default());
        let store = seq_vault::MemStore::default();
        let t = std::cell::Cell::new(0u64);
        let now = || {
            t.set(t.get() + 600_000);
            t.get()
        };
        let mut out = Vec::new();
        let kept = keep_github_session(&gh, &store, &mut out, &|_| {}, &now, &|| false);
        let shown = String::from_utf8(out).unwrap();
        assert!(kept.is_ok(), "the node carries on: {kept:?}");
        assert_eq!(shown.matches("WDJB-MJHT").count(), 1, "{shown}");
        let after: Vec<&str> = shown
            .split("WDJB-MJHT")
            .nth(1)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        assert_eq!(after.len(), 1, "one line: {shown}");
        assert!(
            after[0].contains("ran out") && after[0].contains("links it has"),
            "{shown}"
        );
    }

    /// A session GitHub stops renewing while the node runs (its refresh token revoked): the node says so in one line
    /// and offers the code again the same way, beside the node.
    #[test]
    fn a_server_whose_github_session_is_revoked_says_so_and_offers_the_code_again() {
        use crate::github_app as app;
        let gh = DeviceFlow(
            Mutex::new(vec![
                r#"{"access_token":"tok_new","expires_in":28800}"#,
                CODE_2,
                r#"{"error":"bad_refresh_token"}"#,
                r#"{"access_token":"tok_old","expires_in":1,"refresh_token":"ghr_old","refresh_token_expires_in":15897600}"#,
                CODE,
            ]),
            Default::default(),
        );
        let store = seq_vault::MemStore::default();
        keep_github_session(&gh, &store, &mut Vec::new(), &|_| {}, &|| 2_000, &|| true).unwrap();
        assert!(app::signed_in(&store));
        // Between checks the linker asks for a token: GitHub refuses to renew it, which signs this computer out.
        let linker = |s: u64| {
            if s == KEEP_CHECK_S {
                let _ = app::token(&store, &gh, &app::client_id(), 2_000);
            }
        };
        let checks = std::cell::Cell::new(0);
        let stop = || {
            checks.set(checks.get() + 1);
            checks.get() > 1
        };
        let mut out = Vec::new();
        keep_github_session(&gh, &store, &mut out, &linker, &|| 2_000, &stop).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert_eq!(
            shown.matches("GitHub ended").count(),
            1,
            "said once: {shown}"
        );
        assert!(shown.contains("QRST-2345"), "the code again: {shown}");
        assert!(app::signed_in(&store), "signed in again");
        assert_eq!(
            app::token(&store, &gh, &app::client_id(), 2_000).as_deref(),
            Some("tok_new")
        );
    }

    /// A server signed in to the person's GitHub account links to their other computers by the account: it shows no
    /// device code and asks no typed yes, and says once which computer it linked.
    #[test]
    fn a_server_signed_in_to_github_links_by_the_account_and_shows_no_code() {
        use crate::peers::github_link::{fake::FakeGitHub, fetch, store, Linker};
        let net = MemNetwork::default();
        let (mut node, mut laptop) = (machine(&net, "Rae"), machine(&net, "Rae"));
        node.set_device_name("build-box");
        laptop.set_device_name("Rae's laptop");
        let gh = FakeGitHub::new(&[("tok_node", "octo"), ("tok_laptop", "octo")]);
        let (mut on_node, mut on_laptop) = (Linker::default(), Linker::default());
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        let (mut out, mut now) = (Vec::<u8>::new(), T0);
        let both = |a: &Machine, b: &Machine| {
            a.is_linked(&b.key().to_hex()) && b.is_linked(&a.key().to_hex())
        };
        for _ in 0..2000 {
            now += 500;
            for (m, li, tok) in [
                (&mut node, &mut on_node, "tok_node"),
                (&mut laptop, &mut on_laptop, "tok_laptop"),
            ] {
                let mut r = fetch(&gh, tok).unwrap();
                if li.step(m, &mut r.board, now).unwrap() {
                    store(&gh, tok, &mut r).unwrap();
                }
                m.pump(now).unwrap();
            }
            link_step(&mut node, &mut l, None, &mut out, now).unwrap();
            if both(&node, &laptop) && l.said_linked {
                break;
            }
        }
        let shown = String::from_utf8(out).unwrap();
        assert!(both(&node, &laptop), "linked by the account: {shown}");
        assert!(
            l.code.is_none() && !shown.contains("enter:"),
            "no device code: {shown}"
        );
        assert!(!shown.contains("type yes"), "no typed yes: {shown}");
        assert_eq!(
            shown
                .matches("Linked Rae's laptop through your GitHub account.")
                .count(),
            1,
            "said once: {shown}"
        );
    }

    /// Computers signed in to one fake account, each with its linker, pumped together; `None` is not signed in yet.
    struct Account {
        gh: crate::peers::github_link::fake::FakeGitHub,
        m: Vec<Machine>,
        l: Vec<crate::peers::github_link::Linker>,
        tok: Vec<Option<&'static str>>,
        now: i64,
    }

    impl Account {
        fn new(net: &MemNetwork, who: &[(&str, Option<&'static str>)]) -> Account {
            use crate::peers::github_link::{fake::FakeGitHub, Linker};
            let tokens: Vec<(&'static str, &'static str)> = (who.iter())
                .filter_map(|(_, t)| *t)
                .chain(["tok_late"])
                .map(|t| (t, "octo"))
                .collect();
            let m = (who.iter())
                .map(|(n, _)| {
                    let mut m = machine(net, "Rae");
                    m.set_device_name(n);
                    m
                })
                .collect();
            Account {
                gh: FakeGitHub::new(&tokens),
                m,
                l: who.iter().map(|_| Linker::default()).collect(),
                tok: who.iter().map(|(_, t)| *t).collect(),
                now: T0,
            }
        }
        fn round(&mut self) {
            use crate::peers::github_link::{fetch, store};
            self.now += 500;
            for i in 0..self.m.len() {
                let Some(tok) = self.tok[i] else { continue };
                let mut r = fetch(&self.gh, tok).unwrap();
                if self.l[i]
                    .step(&mut self.m[i], &mut r.board, self.now)
                    .unwrap()
                {
                    store(&self.gh, tok, &mut r).unwrap();
                }
            }
            for m in self.m.iter_mut() {
                m.pump(self.now).unwrap();
            }
        }
    }

    /// A server is the only computer on the account: with nobody to admit it, it shows a device code once it reaches its
    /// relay and asks for the typed yes, and the laptop that typed the code is linked and seen. Control: with a
    /// computer that has a screen on the account, it shows none.
    #[test]
    fn a_server_alone_on_the_account_links_by_a_code_and_the_typed_yes() {
        let net = MemNetwork::default();
        let mut a = Account::new(
            &net,
            &[("Build Box", Some("tok_node")), ("Bo's laptop", None)],
        );
        a.m[0].set_headless(true);
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        let mut out = Vec::<u8>::new();
        for _ in 0..4 {
            a.round();
            link_step(&mut a.m[0], &mut l, None, &mut out, a.now).unwrap();
        }
        let code = l.code.clone().expect("alone on the account, a code").0;
        assert_eq!(
            String::from_utf8(out.clone())
                .unwrap()
                .matches("enter:")
                .count(),
            1
        );
        let now = a.now;
        let (node, laptop) = a.m.split_at_mut(1);
        let r = laptop[0]
            .redeem_blocking(&code, true, now, || node[0].pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        for _ in 0..200 {
            if l.asking.is_some() {
                break;
            }
            a.round();
            link_step(&mut a.m[0], &mut l, None, &mut out, a.now).unwrap();
        }
        assert!(String::from_utf8(out.clone()).unwrap().contains("type yes"));
        link_step(&mut a.m[0], &mut l, Some("yes".into()), &mut out, a.now).unwrap();
        for _ in 0..200 {
            let held: Vec<String> = (a.m[1].device_list().confirm.iter())
                .map(|c| c.request.clone())
                .collect();
            for k in held {
                a.m[1].confirm_pairing(&k, true, a.now).unwrap();
            }
            if a.m[0].is_linked(&a.m[1].key().to_hex()) && a.m[1].is_linked(&a.m[0].key().to_hex())
            {
                break;
            }
            a.round();
        }
        let lk = a.m[1].key();
        assert!(
            a.m[0].is_linked(&lk.to_hex()) && a.m[0].social.is_seen(&lk),
            "linked by its code, seen"
        );

        let mut b = Account::new(
            &net,
            &[
                ("Build Box", Some("tok_node")),
                ("Home PC", Some("tok_home")),
            ],
        );
        b.m[0].set_headless(true);
        // The home PC signed in before: its line is on the account when the server first reads it.
        let tok = b.tok[0].take();
        b.round();
        b.tok[0] = tok;
        let (mut l, mut out) = (
            Linking {
                by: By::Account,
                ..Linking::default()
            },
            Vec::<u8>::new(),
        );
        for _ in 0..4 {
            b.round();
            link_step(&mut b.m[0], &mut l, None, &mut out, b.now).unwrap();
        }
        assert!(
            l.code.is_none(),
            "control: a screen admits it: {}",
            String::from_utf8(out).unwrap()
        );
    }

    /// A server says which computer admitted it, and says each computer that waits for the person to see it, with the
    /// one command that lets it in. That command works once the person saw the server itself; before, it says so.
    #[test]
    fn a_server_lets_a_waiting_computer_in_when_the_person_types_seen() {
        let net = MemNetwork::default();
        let mut a = Account::new(
            &net,
            &[
                ("Build Box", Some("tok_node")),
                ("Home PC", Some("tok_home")),
                ("Bo's laptop", None),
            ],
        );
        a.m[0].set_headless(true);
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        let out = Screen::default();
        let mut w = out.clone();
        let step = |a: &mut Account, l: &mut Linking, w: &mut Screen, typed: Option<&str>| {
            link_step(&mut a.m[0], l, typed.map(String::from), w, a.now).unwrap();
        };
        for _ in 0..4000 {
            if out
                .text()
                .contains("Linked Home PC through your GitHub account.")
            {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(
            out.text()
                .contains("Linked Home PC through your GitHub account."),
            "{}",
            out.text()
        );
        a.tok[2] = Some("tok_late");
        let short = a.m[2].key().short();
        let waits = format!(
            "Bo's laptop ({short}) linked through your GitHub account. It runs nothing here until you confirm it on \
             another computer."
        );
        for _ in 0..4000 {
            if out.text().contains(&waits) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(out.text().contains(&waits), "{}", out.text());
        let lk = a.m[2].key();
        step(&mut a, &mut l, &mut w, Some("seen Bo's laptop"));
        assert!(
            out.text()
                .ends_with("Confirm this computer on another of yours first.\n"),
            "{}",
            out.text()
        );
        assert!(a.m[0].held_back(&lk));
        // The person reads the server's notice on the home PC: the server is seen, and says the command again.
        let node = a.m[0].key().to_hex();
        crate::peers::github_link::joined_seen(&mut a.m[1], &node).unwrap();
        let how = format!(
            "It runs nothing here until you confirm it on another computer, or type: seen {short}\n"
        );
        for _ in 0..200 {
            if out.text().contains(&how) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(out.text().contains(&how), "{}", out.text());
        step(&mut a, &mut l, &mut w, Some("seen bo's laptop"));
        assert!(
            out.text()
                .ends_with("Bo's laptop can use this computer now.\n"),
            "{}",
            out.text()
        );
        assert!(!a.m[0].held_back(&lk));
        step(&mut a, &mut l, &mut w, Some("seen Desk PC"));
        assert!(
            out.text().ends_with("No computer waits by that name.\n"),
            "{}",
            out.text()
        );
    }

    /// A server joins by the account once, and says which computer admitted it. Removed, it does not link by the
    /// account again on its own: a computer the account lists leaves it a code and it does not take it. It says who
    /// removed it, what to type, and shows a code of its own. Once the person types `link` at its terminal, the
    /// account links it again.
    #[test]
    fn a_removed_server_links_by_the_account_again_only_when_the_person_says_so_here() {
        use crate::peers::github_link::{fetch, store, Invite};
        let net = MemNetwork::default();
        let mut a = Account::new(
            &net,
            &[
                ("Build Box", Some("tok_node")),
                ("Home PC", Some("tok_home")),
                ("Desk PC", None),
            ],
        );
        a.m[0].set_headless(true);
        // The home PC signed in before: its line is on the account when the server first reads it.
        let tok = a.tok[0].take();
        a.round();
        a.tok[0] = tok;
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        let out = Screen::default();
        let mut w = out.clone();
        let step = |a: &mut Account, l: &mut Linking, w: &mut Screen, typed: Option<&str>| {
            link_step(&mut a.m[0], l, typed.map(String::from), w, a.now).unwrap();
        };
        let joined = "Linked Home PC through your GitHub account.";
        for _ in 0..4000 {
            if out.text().contains(joined) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(out.text().contains(joined), "{}", out.text());
        assert!(
            !out.text().contains("enter:"),
            "a screen admitted it: {}",
            out.text()
        );
        let node = a.m[0].key().to_hex();
        assert!(a.m[1].unlink(&node, a.now).unwrap());
        // The home PC stops reading the account; the desk signs in and leaves the server a code.
        a.tok[1] = None;
        a.tok[2] = Some("tok_late");
        a.round();
        let desk = a.m[2].key().to_hex();
        let code = a.m[2].device_code(a.now).unwrap();
        let mut r = fetch(&a.gh, "tok_late").unwrap();
        r.board.invites.push(Invite {
            from: desk.clone(),
            to: node.clone(),
            code: code.code,
            expires_at: code.expires_at,
        });
        store(&a.gh, "tok_late", &mut r).unwrap();
        for _ in 0..600 {
            if a.m[0].is_linked(&desk) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(
            !a.m[0].is_linked(&desk) && !a.m[0].is_linked(&a.m[1].key().to_hex()),
            "removed, it stays unlinked: {}",
            out.text()
        );
        // It quits and starts again on the same store and key: what it keeps says it was linked once.
        {
            use seq_peer::id::KeyVault as _;
            let vault = MemVault::default();
            (vault.store(seq_peer::id::MACHINE_KEY_LABEL, &a.m[0].id.secret_seed())).unwrap();
            let db = std::mem::replace(&mut a.m[0].db, PeerDb::memory().unwrap());
            let net = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
            a.m[0] = Machine::with_db(db, &vault, "Rae", f, a.now).unwrap();
            a.m[0].set_headless(true);
        }
        a.l[0] = crate::peers::github_link::Linker::default();
        for _ in 0..200 {
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(
            !a.m[0].is_linked(&desk),
            "after a restart too: {}",
            out.text()
        );
        let said = "Home PC removed this computer. It does not link by your GitHub account again on its own: type \
                    link here to let it, or use the code below.";
        assert_eq!(out.text().matches(said).count(), 1, "{}", out.text());
        assert!(
            out.text().contains("enter:"),
            "its own code: {}",
            out.text()
        );
        step(&mut a, &mut l, &mut w, Some("link"));
        assert!(
            out.text().ends_with(
                "Your GitHub account links this computer once more, when a computer with a screen on it admits it.\n"
            ),
            "{}",
            out.text()
        );
        for _ in 0..4000 {
            if a.m[0].is_linked(&desk) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(a.m[0].is_linked(&desk), "linked again: {}", out.text());
    }

    /// Two computers that wait share a name: the server shows each with its short key, refuses `seen` by the name
    /// they share, and takes the key; once one is in, the name is the other's alone.
    #[test]
    fn a_server_tells_two_waiting_computers_of_one_name_apart_by_their_keys() {
        let net = MemNetwork::default();
        let mut a = Account::new(
            &net,
            &[
                ("Build Box", Some("tok_node")),
                ("Home PC", Some("tok_home")),
                ("Bo's laptop", None),
                ("Bo's laptop", None),
            ],
        );
        a.m[0].set_headless(true);
        let tok = a.tok[0].take();
        a.round();
        a.tok[0] = tok;
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        let out = Screen::default();
        let mut w = out.clone();
        let step = |a: &mut Account, l: &mut Linking, w: &mut Screen, typed: Option<&str>| {
            link_step(&mut a.m[0], l, typed.map(String::from), w, a.now).unwrap();
        };
        let node = a.m[0].key();
        for _ in 0..4000 {
            if a.m[1].is_linked(&node.to_hex()) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        crate::peers::github_link::joined_seen(&mut a.m[1], &node.to_hex()).unwrap();
        (a.tok[2], a.tok[3]) = (Some("tok_late"), Some("tok_late"));
        let (one, two) = (a.m[2].key(), a.m[3].key());
        let line = |k: &seq_peer::id::KeyId| {
            format!(
                "Bo's laptop ({}) linked through your GitHub account. It runs nothing here until you confirm it on \
                 another computer, or type: seen {}\n",
                k.short(),
                k.short()
            )
        };
        for _ in 0..4000 {
            if out.text().contains(&line(&one)) && out.text().contains(&line(&two)) {
                break;
            }
            a.round();
            step(&mut a, &mut l, &mut w, None);
        }
        assert!(
            out.text().contains(&line(&one)) && out.text().contains(&line(&two)),
            "{}",
            out.text()
        );
        step(&mut a, &mut l, &mut w, Some("seen Bo's laptop"));
        assert!(
            out.text().ends_with(
                "Two computers that wait are called Bo's laptop: type seen and the key shown with the one you mean.\n"
            ),
            "{}",
            out.text()
        );
        assert!(
            a.m[0].held_back(&one) && a.m[0].held_back(&two),
            "neither let in"
        );
        step(
            &mut a,
            &mut l,
            &mut w,
            Some(&format!("seen {}", one.short())),
        );
        assert!(
            out.text()
                .ends_with("Bo's laptop can use this computer now.\n"),
            "{}",
            out.text()
        );
        assert!(
            !a.m[0].held_back(&one) && a.m[0].held_back(&two),
            "the one by its key"
        );
        step(&mut a, &mut l, &mut w, Some("seen bo's laptop"));
        assert!(!a.m[0].held_back(&two), "the name is the other's alone now");
    }

    /// A line the terminal never took (a closed or full pipe) did not tell the person: the computer stays to be said
    /// at the next step, and is marked told only once its line was written.
    #[cfg(feature = "peers")]
    #[test]
    fn a_server_marks_a_computer_told_only_once_its_line_is_written() {
        use crate::peers::github_link::{fake::FakeGitHub, fetch, joined, store, Linker};
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let net = MemNetwork::default();
        let (mut node, mut laptop) = (machine(&net, "Rae"), machine(&net, "Rae"));
        laptop.set_device_name("Rae's laptop");
        let gh = FakeGitHub::new(&[("tok_node", "octo"), ("tok_laptop", "octo")]);
        let (mut on_node, mut on_laptop) = (Linker::default(), Linker::default());
        let mut now = T0;
        for _ in 0..2000 {
            if !joined(&node).is_empty() {
                break;
            }
            now += 500;
            for (m, li, tok) in [
                (&mut node, &mut on_node, "tok_node"),
                (&mut laptop, &mut on_laptop, "tok_laptop"),
            ] {
                let mut r = fetch(&gh, tok).unwrap();
                if li.step(m, &mut r.board, now).unwrap() {
                    store(&gh, tok, &mut r).unwrap();
                }
                m.pump(now).unwrap();
            }
        }
        assert_eq!(joined(&node).len(), 1, "the account linked the laptop");
        let mut l = Linking {
            by: By::Account,
            ..Linking::default()
        };
        link_step(&mut node, &mut l, None, &mut Closed, now).unwrap();
        assert_eq!(joined(&node).len(), 1, "a line not written is still to say");
        assert!(!l.said_linked);
        let mut out = Vec::<u8>::new();
        link_step(&mut node, &mut l, None, &mut out, now).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert_eq!(shown, "Linked Rae's laptop through your GitHub account.\n");
        assert!(joined(&node).is_empty() && l.said_linked, "written: told");
    }

    /// The account and a typed code are two ways to link; asked for both, the node says so before it starts anything.
    #[cfg(feature = "peers")]
    #[test]
    fn a_server_links_by_the_account_or_by_a_code_not_both() {
        let args: Vec<String> = ["--github", "--join", "ABCD-EFGH"]
            .map(String::from)
            .to_vec();
        let e = run(&args, |_| {}).unwrap_err();
        assert!(e.contains("--github") && e.contains("--join"), "{e}");
    }

    #[test]
    fn the_hosted_mailbox_holds_a_post_until_its_box_is_read() {
        use std::io::{Read, Write};
        let at = super::host_mailbox("127.0.0.1:0").unwrap();
        let call = |req: String| {
            let mut c = std::net::TcpStream::connect(at).unwrap();
            c.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let b = "box_0123456789abcdef0123456789abcdef01234567";
        let body = "{\"v\":1,\"sealed\":\"00\"}";
        let post = call(format!(
            "POST /box/{b} HTTP/1.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
        assert!(post.starts_with("HTTP/1.1 204"), "{post}");
        let got = call(format!(
            "GET /box/{b} HTTP/1.1\r\nConnection: close\r\n\r\n"
        ));
        assert!(got.ends_with(&format!("[{body}]")), "{got}");
        assert!(
            super::host_mailbox(&at.to_string()).is_err(),
            "a taken address is refused"
        );
    }
}
