//! One Connect login, and at most one open Add a device invite, per authenticated desktop or headless bridge.
use crate::boot;
use seq_shell::{
    account::{check_code, refresh, AccountStatus, Login, Machine, MachineState, Signin},
    connect_invite::Invites,
    e,
    peers::{connect, KeyId},
    Api, R,
};
use serde_json::{json, Value};
use std::{
    io::Write,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

/// The sign-in in progress and the open invite. Both live in memory only and end with the connection.
#[derive(Clone, Default)]
pub struct Client {
    login: Arc<Login>,
    invites: Arc<Invites>,
    pub(crate) mode: boot::PeerMode,
}

impl Client {
    pub(crate) fn registry_change<T>(&self, change: impl FnOnce() -> R<T>) -> R<T> {
        self.login.registry_change(change)
    }

    pub(crate) fn headless() -> Self {
        Self {
            mode: boot::PeerMode::Headless,
            ..Self::default()
        }
    }
}

/// The one state a computer shows on its row (`ConnectMachine.status`, docs/CORE-API.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    This,
    Online,
    /// Admitted, and the device link to it is not up yet.
    Connecting,
    /// Another computer waits for this one's allow.
    Allow,
    /// This computer waits for another's allow.
    Waiting,
    Offline,
    /// Online, on an older Nova release than this computer.
    Update,
    Removed,
}

impl Standing {
    fn code(self) -> &'static str {
        match self {
            Self::This => "this",
            Self::Online => "online",
            Self::Connecting => "connecting",
            Self::Allow => "allow",
            Self::Waiting => "waiting",
            Self::Offline => "offline",
            Self::Update => "update",
            Self::Removed => "removed",
        }
    }
}

fn release(v: &str) -> Option<[u64; 3]> {
    let mut parts = v
        .strip_prefix('v')
        .unwrap_or(v)
        .split('.')
        .map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// One state and its reason for computer `m`, as this computer sees it. `theirs` is the release it answered with.
/// Only a live link to a computer both are admitted with is online; every other case is not (fail closed).
fn standing(
    s: &AccountStatus,
    m: &Machine,
    theirs: Option<&str>,
    ours: &str,
) -> (Standing, String) {
    let this = s.machine.as_ref().is_some_and(|mine| mine.key == m.key);
    let device = s.devices.iter().find(|d| d.key == m.key.to_hex());
    let name = &m.name;
    match (this, m.state, s.bound) {
        (true, MachineState::Revoked, _) => (
            Standing::Removed,
            "This computer was removed from your account. Use another computer linked to your account.".into(),
        ),
        (false, MachineState::Revoked, _) => (
            Standing::Removed,
            format!("{name} was removed from your account and can no longer reach your threads."),
        ),
        (true, MachineState::Active, true) => (Standing::This, "You are using this computer.".into()),
        (true, MachineState::Pending, _) => (
            Standing::Waiting,
            "Approve this computer on another computer linked to your account.".into(),
        ),
        (false, MachineState::Pending, true) => (
            Standing::Allow,
            format!("{name} needs your approval to join your account."),
        ),
        (false, MachineState::Active, true) => match device {
            Some(d) if d.linked && d.online => match (theirs.and_then(release), release(ours)) {
                (Some(t), Some(o)) if t < o => (
                    Standing::Update,
                    format!(
                        "{name} runs release {}, this computer runs {ours}. Update it so threads and previews keep working.",
                        theirs.unwrap_or_default()
                    ),
                ),
                _ => (Standing::Online, format!("{name} is linked to this computer.")),
            },
            Some(d) if d.linked => (
                Standing::Offline,
                format!("You can read {name}’s threads here. Keep your draft and press Send when {name} is online."),
            ),
            _ => (
                Standing::Connecting,
                format!("{name} is allowed in your account. The link starts once the app is open on it."),
            ),
        },
        (true, MachineState::Active, false) => (
            Standing::Offline,
            "Nova could not confirm this computer with your account. Check again, or sign in again.".into(),
        ),
        (false, _, false) => (
            Standing::Offline,
            format!("This computer is not in your account yet, so it cannot reach {name}."),
        ),
    }
}

fn row(s: &AccountStatus, m: &Machine) -> Value {
    let key = m.key.to_hex();
    let this = s.machine.as_ref().is_some_and(|mine| mine.key == m.key);
    let device = s.devices.iter().find(|d| d.key == key);
    let ours = env!("CARGO_PKG_VERSION");
    let (now, reason) = standing(s, m, this.then_some(ours), ours);
    let online = matches!(now, Standing::This | Standing::Online | Standing::Update);
    let transport = match device.and_then(|d| d.path.as_deref()).filter(|_| online) {
        Some("direct") => Some("Direct P2P"),
        Some("relay") => Some("Relay"),
        _ => None,
    };
    let mut v = json!({"key":key,"name":m.name,"this":this,"state":format!("{:?}",m.state),
           "online":online,"status":now.code(),"reason":reason,"seen_at":null,
           "transport":transport,"os":this.then_some(std::env::consts::OS),"providers":[],"rtt_ms":null,
           "version":this.then_some(ours)});
    // A pending computer's code is read off its own screen and typed on the approver, never handed to the approver.
    if this || m.state != MachineState::Pending {
        v["fingerprint"] = json!(m.key.fingerprint());
    } else {
        // Already linked here (by the person's GitHub account or a pairing code): the link proved its key, so the
        // approver offers one Allow (`connect.allow`) instead of the typed code.
        v["linked"] = json!(device.is_some_and(|d| d.linked));
    }
    v
}

fn status(s: &AccountStatus) -> Value {
    let pending = s
        .machines
        .iter()
        .filter(|m| m.state == MachineState::Pending && s.bound)
        .map(|m| row(s, m))
        .collect::<Vec<_>>();
    let online = s
        .machines
        .iter()
        .filter(|m| row(s, m)["online"] == true)
        .count();
    json!({"person":s.person,"signed_in":s.signed_in,"bound":s.bound,"machine":s.machine.as_ref().map(|m|row(s,m)),"pending":pending,"online_count":online})
}

fn ready(api: &Api, s: AccountStatus, mode: boot::PeerMode) -> R<AccountStatus> {
    if s.bound {
        let live = api.live.get().ok_or("No peer runtime")?;
        if live.peers.get().is_none() {
            boot::start_peers(live, boot::app_peers(), mode)?;
            return refresh(api);
        }
    }
    Ok(s)
}

fn machines(api: &Api, s: &AccountStatus) -> R<Value> {
    let devices = if s.bound {
        api.devices_list()?.devices
    } else {
        vec![]
    };
    let mut rows = vec![];
    for m in &s.machines {
        let mut v = row(s, m);
        if let Some(d) = devices.iter().find(|d| d.key == v["key"]) {
            v["providers"] = json!(d.agents.iter().map(|a| &a.provider).collect::<Vec<_>>());
            v["seen_at"] = json!(d.seen_at);
        }
        if v["online"] == true && v["this"] == false {
            if let Ok(info) = connect::info(api, m.key) {
                v["os"] = info["os"].clone();
                v["providers"] = info["providers"].clone();
                v["rtt_ms"] = info["rtt_ms"].clone();
                v["version"] = info["version"].clone();
                let (now, reason) =
                    standing(s, m, info["version"].as_str(), env!("CARGO_PKG_VERSION"));
                v["status"] = json!(now.code());
                v["reason"] = json!(reason);
            }
        }
        rows.push(v)
    }
    Ok(Value::Array(rows))
}

/// Another of the account's computers, as the registry lists it now.
fn other(api: &Api, id: KeyId) -> R<Machine> {
    let s = ready(api, refresh(api)?, boot::PeerMode::Account)?;
    if !s.bound || s.machine.as_ref().is_some_and(|m| m.key == id) {
        return Err("Sign in on another active computer".into());
    }
    let m = s.machines.into_iter().find(|m| m.key == id);
    m.ok_or_else(|| "Unknown computer".into())
}

/// Test connection (`connect.ping`): the account check and the other computer's answer share one
/// [`connect::PING_WAIT`].
pub fn ping(api: Arc<Api>, p: &Value) -> R<Value> {
    ping_within(api, p["key"].as_str().unwrap_or_default(), |api, id| {
        let m = other(api, id)?;
        match m.state {
            MachineState::Active => Ok(m.name),
            _ => Err("That computer is not active".into()),
        }
    })
}

fn ping_within(
    api: Arc<Api>,
    key: &str,
    admitted: impl FnOnce(&Api, KeyId) -> R<String> + Send + 'static,
) -> R<Value> {
    let id = KeyId::from_hex(key).ok_or("Invalid machine key")?;
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    let asked = api.clone();
    // The registry read is bounded only by its own timeouts: past the wait, its answer is dropped unread.
    std::thread::spawn(move || {
        let _ = tx.send(admitted(&asked, id));
    });
    let Ok(name) = rx.recv_timeout(connect::PING_WAIT) else {
        return Ok(json!(connect::unconfirmed()));
    };
    let left = connect::PING_WAIT.saturating_sub(start.elapsed());
    Ok(json!(connect::ping(&api, id, &name?, left)))
}

pub fn dispatch(api: &Api, client: &Client, method: &str, p: &Value) -> R<Value> {
    let arg = |k: &str| p[k].as_str().ok_or_else(|| format!("Missing {k}"));
    match method {
        "connect.signin_start" => {
            client
                .login
                .signin_start(api, arg("provider")?, p["email"].as_str())
        }
        "connect.signin_cancel" => {
            client.login.cancel_github(arg("attempt")?)?;
            Ok(Value::Null)
        }
        "connect.signin_poll" => match client.login.signin_poll(
            api,
            p["code"].as_str().or_else(|| p["credential"].as_str()),
            p["attempt"].as_str(),
            p.get("phase")
                .map(|v| v.as_str().ok_or("Invalid sign-in phase"))
                .transpose()?,
        )? {
            Signin::Pending(v) => Ok(v),
            Signin::Complete(s) => {
                Ok(json!({"pending":false,"status":status(&ready(api,*s,client.mode)?)}))
            }
        },
        "connect.auth" => Ok(json!({ "auth": api.account_auth()? })),
        "connect.status" => Ok(status(&ready(api, refresh(api)?, client.mode)?)),
        "connect.machines" => machines(api, &ready(api, refresh(api)?, client.mode)?),
        _ => {
            let key = arg("key")?;
            let id = KeyId::from_hex(key).ok_or("Invalid machine key")?;
            if method == "connect.admit" {
                // Before any registry call: a mistyped code asks nothing of the account server.
                check_code(&id, arg("code")?)?;
            }
            let m = other(api, id)?;
            match method {
                "connect.admit" if m.state == MachineState::Pending => {
                    Ok(status(&api.account_admit(key, arg("code")?)?))
                }
                "connect.allow" if m.state == MachineState::Pending => {
                    Ok(status(&api.account_allow_linked(key)?))
                }
                _ if m.state != MachineState::Active => Err("That computer is not active".into()),
                "connect.revoke" => Ok(status(&api.account_revoke(key)?)),
                "connect.port_forward" => {
                    let port =
                        serde_json::from_value(p["port"].clone()).map_err(|_| "Invalid port")?;
                    let url = match p.get("thread") {
                        Some(_) => connect::thread_port_forward(
                            api,
                            key,
                            port,
                            arg("thread")?.parse().map_err(e)?,
                            arg("preview_uid")?,
                        )?,
                        None if p.get("preview_uid").is_none() => {
                            connect::port_forward(api, key, port)?
                        }
                        None => return Err("Missing preview thread".into()),
                    };
                    Ok(json!({"url":url}))
                }
                "connect.handoff" => connect::handoff(api, key, arg("thread")?.parse().map_err(e)?),
                "connect.update" => connect::update(api, key, arg("version")?),
                _ => Err("Invalid Connect request".into()),
            }
        }
    }
}

/// Add a device (`connect.invite_*`): on a computer in the account, a single-use link and the one-click allow of the
/// computer that proves it; on the new computer, the proof.
pub fn invite(api: &Arc<Api>, client: &Client, method: &str, p: &Value) -> R<Value> {
    let arg = |k: &str| p[k].as_str().ok_or_else(|| format!("Missing {k}"));
    match method {
        "connect.invite_start" => api.connect_invite_start(&client.invites),
        "connect.invite_cancel" => Ok(api.connect_invite_cancel(&client.invites)),
        "connect.invite_allow" => {
            let s = api.connect_invite_allow(&client.invites, arg("key")?)?;
            Ok(status(&ready(api, s, client.mode)?))
        }
        "connect.invite_join" => api.connect_invite_join(arg("link")?),
        _ => Err("Invalid Connect request".into()),
    }
}

/// Refresh the admission set even when the Computers panel is closed, while there is a live session to refresh: a
/// session that ends here, or a credential store that stops reading, clears the admission set and ends the rounds
/// until the person signs in or opens Connect again (signed out, a round would only ask for their password again).
pub fn monitor(api: &Arc<Api>) {
    let weak = Arc::downgrade(api);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let Some(api) = weak.upgrade() else { break };
        if let Some(Ok(s)) = seq_shell::account::watch(&api) {
            api.events.emit("connect://status", status(&s));
        }
    });
}

pub fn enroll(
    mut call: impl FnMut(&str, Value) -> R<Value>,
    mut sleep: impl FnMut(u64),
    out: &mut impl Write,
) -> R<()> {
    let mut s = call("connect.status", json!({}))?;
    if s["signed_in"] != true {
        let v = call("connect.signin_start", json!({"provider":"github"}))?;
        writeln!(
            out,
            "Open {} and enter {}",
            v["verification_uri"]
                .as_str()
                .ok_or("Missing verification URL")?,
            v["user_code"].as_str().ok_or("Missing device code")?
        )
        .map_err(e)?;
        let mut interval = v["interval"].as_u64().ok_or("Missing poll interval")?;
        loop {
            sleep(interval);
            let reply = call("connect.signin_poll", json!({"attempt":v["attempt"]}))?;
            if reply["pending"] != true {
                s = reply["status"].clone();
                break;
            }
            interval = reply["interval"].as_u64().unwrap_or(interval);
        }
    }
    writeln!(
        out,
        "Verification code: {}\nTo admit this computer, type this code on a computer this account already trusts.",
        s["machine"]["fingerprint"]
            .as_str()
            .ok_or("Missing verification code")?
    )
    .map_err(e)?;
    if s["machine"]["state"] == "Pending" {
        writeln!(out, "Waiting for approval on an active computer.").map_err(e)?;
        while s["machine"]["state"] == "Pending" {
            sleep(2);
            s = call("connect.status", json!({}))?;
        }
    }
    if s["signed_in"] != true || s["bound"] != true || s["machine"]["state"] != "Active" {
        return Err("This computer is not admitted".into());
    }
    Ok(())
}

fn headless_providers(args: &[String]) -> R<Option<Vec<String>>> {
    if args.is_empty() {
        return Ok(None);
    }
    if args.len() != 2 || args[0] != "--providers" {
        return Err("Usage: seq-bridge connect [--providers codex,claude] (set SEQUENCE_ID_URL to the registry)".into());
    }
    let registry = sequence_core::providers::builtin_registry().shown();
    let mut ids = Vec::new();
    for id in args[1].split(',') {
        if registry.provider(id).is_none() || ids.iter().any(|s| s == id) {
            return Err("Use distinct supported provider IDs separated by commas.".into());
        }
        ids.push(id.to_string());
    }
    Ok(Some(ids))
}

pub fn headless() -> R<()> {
    let providers = headless_providers(&std::env::args().skip(2).collect::<Vec<_>>())?;
    let app = boot::boot_with_seqd(
        boot::open_store(boot::Paths::app()?).map_err(e)?,
        None,
        None,
        seq_shell::seqd_path().into(),
        false,
    )
    .map_err(e)?;
    if let Some(ids) = providers {
        app.api
            .live
            .get()
            .ok_or("No peer runtime")?
            .headless_providers
            .set(ids)
            .map_err(|_| "Headless providers already set")?;
    }
    let client = Client::headless();
    let rx = app.events.clone();
    seq_shell::rt::spawn(async move { while rx.recv().await.is_ok() {} });
    enroll(
        |method, args| dispatch(&app.api, &client, method, &args),
        |n| std::thread::sleep(Duration::from_secs(n)),
        &mut std::io::stdout(),
    )?;
    println!("Connected. Serving sealed peer requests until stopped.");
    loop {
        std::thread::sleep(Duration::from_secs(30));
        if !refresh(&app.api)?.bound {
            return Err("Computer admission ended".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_shell::account::DeviceState;
    use sequence_core::sync::Mutex;

    #[test]
    fn headless_providers_reject_ambiguous_or_unsupported_lists() {
        let parse = |raw: &str| headless_providers(&["--providers".into(), raw.into()]);
        assert_eq!(headless_providers(&[]).unwrap(), None);
        assert_eq!(parse("pi,codex").unwrap().unwrap(), ["pi", "codex"]);
        for raw in ["", "pi,", "pi,pi", "unknown", "gemini", " pi"] {
            assert!(parse(raw).is_err(), "{raw}");
        }
        assert!(headless_providers(&["--providers".into()]).is_err());
    }

    /// RFC 8032's first three test public keys: real points, none weak.
    const KEYS: [&str; 3] = [
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
    ];

    fn machine(i: usize, state: MachineState) -> Machine {
        Machine {
            key: KeyId::from_hex(KEYS[i]).unwrap(),
            person_id: "p-rae".into(),
            name: "Air".into(),
            state,
            attested_at: 1,
            added_at: 1,
            circle: None,
            relay_hint: 0,
        }
    }

    fn api() -> (tempfile::TempDir, Arc<Api>) {
        let dir = tempfile::tempdir().unwrap();
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(
                sequence_core::store::Store::open(dir.path().join("sequence.db")).unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: Default::default(),
            runs: Default::default(),
            events: Arc::new(seq_shell::NoEvents),
            live: Default::default(),
        };
        (dir, Arc::new(api))
    }

    /// Test connection's account check and the other computer's answer share one wait: an account read slower than
    /// the whole wait ends in a report within it, with nothing about the link.
    #[test]
    fn test_connection_answers_within_one_wait_even_when_the_account_check_is_slow() {
        let (_dir, api) = api();
        let start = std::time::Instant::now();
        let v = ping_within(api.clone(), KEYS[1], |_, _| {
            // wait: simulates a slow registry call exceeding the 3s PING_WAIT deadline
            std::thread::sleep(Duration::from_secs(10));
            Ok("Studio".into())
        })
        .unwrap();
        assert!(
            start.elapsed() < connect::PING_WAIT + Duration::from_millis(500),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(v["reachable"], false, "{v}");
        assert!(v["transport"].is_null(), "{v}");
        assert!(
            v["problem"].as_str().unwrap().contains("could not confirm"),
            "{v}"
        );
        // A quick check leaves the rest of the wait to the computer asked: with no peer runtime here, still a report.
        let v = ping_within(api.clone(), KEYS[1], |_, _| Ok("Studio".into())).unwrap();
        assert_eq!(v["reachable"], false, "{v}");
        assert!(v["transport"].is_null(), "{v}");
        // A refused account check is the refusal, and a bad key never asks the account at all.
        let why = ping_within(api.clone(), KEYS[1], |_, _| {
            Err("That computer is not active".into())
        });
        assert_eq!(why.unwrap_err(), "That computer is not active");
        let why = ping_within(api, "nope", |_, _| {
            panic!("asked the account for a bad key")
        });
        assert_eq!(why.unwrap_err(), "Invalid machine key");
    }

    /// The code that proves a new computer is shown on that computer only: the approver must type it from there,
    /// so a pending row never carries one to click through. Admitted computers keep theirs for reference.
    #[test]
    fn a_pending_computer_shows_its_96_bit_code_only_on_its_own_screen() {
        let (me, peer, active) = (
            machine(0, MachineState::Pending),
            machine(1, MachineState::Pending),
            machine(2, MachineState::Active),
        );
        let s = AccountStatus {
            url: None,
            signed_in: true,
            bound: true,
            person: None,
            machine: Some(me.clone()),
            machines: vec![me.clone(), peer.clone(), active.clone()],
            devices: vec![],
        };
        let v = status(&s);
        assert_eq!(v["machine"]["fingerprint"], me.key.fingerprint());
        assert_eq!(me.key.fingerprint().replace(' ', "").len(), 24);
        let pending = v["pending"].as_array().unwrap();
        assert_eq!(pending.len(), 2);
        assert!(pending[1].get("fingerprint").is_none(), "{}", pending[1]);
        assert_eq!(row(&s, &active)["fingerprint"], active.key.fingerprint());
    }

    fn fleet(
        me: &Machine,
        other: &Machine,
        bound: bool,
        device: Option<DeviceState>,
    ) -> AccountStatus {
        AccountStatus {
            url: None,
            signed_in: true,
            bound,
            person: None,
            machine: Some(me.clone()),
            machines: vec![me.clone(), other.clone()],
            devices: device.into_iter().collect(),
        }
    }

    #[test]
    fn a_live_link_without_an_info_reply_only_confirms_the_link() {
        let me = machine(0, MachineState::Active);
        let other = machine(1, MachineState::Active);
        let live = DeviceState {
            key: other.key.to_hex(),
            linked: true,
            online: true,
            ..Default::default()
        };
        // machines keeps this row unchanged when connect.info times out.
        let v = row(&fleet(&me, &other, true, Some(live)), &other);
        assert_eq!(v["status"], "online");
        assert!(v["rtt_ms"].is_null());
        assert_eq!(v["reason"], "Air is linked to this computer.");
    }

    #[test]
    fn a_revoked_computer_cannot_sign_back_in_with_the_same_key() {
        let me = machine(0, MachineState::Revoked);
        let s = fleet(&me, &machine(1, MachineState::Active), false, None);
        let v = row(&s, &me);
        assert_eq!(v["status"], "removed");
        assert_eq!(v["reason"], "This computer was removed from your account. Use another computer linked to your account.");
    }

    #[test]
    fn pending_reasons_leave_the_approval_method_to_the_controls() {
        let active = machine(0, MachineState::Active);
        let pending = machine(1, MachineState::Pending);
        for linked in [false, true] {
            let device = DeviceState {
                key: pending.key.to_hex(),
                linked,
                ..Default::default()
            };
            let approver = fleet(&active, &pending, true, Some(device));
            let v = status(&approver);
            assert_eq!(
                v["pending"][0]["reason"],
                "Air needs your approval to join your account."
            );
            assert!(v["pending"][0].get("fingerprint").is_none());
        }
        let joining = fleet(&pending, &active, false, None);
        let v = status(&joining);
        assert_eq!(
            v["machine"]["reason"],
            "Approve this computer on another computer linked to your account."
        );
        assert_eq!(v["machine"]["fingerprint"], pending.key.fingerprint());
    }

    /// Every combination of account state, device link, link liveness and version gives one state with a reason, and
    /// only a live link to an admitted computer reads online: anything else is never shown as online (fail closed).
    #[test]
    fn each_computer_has_exactly_one_state_with_a_reason() {
        let me = machine(0, MachineState::Active);
        let states = [
            MachineState::Pending,
            MachineState::Active,
            MachineState::Revoked,
        ];
        let links = [None, Some(false), Some(true)];
        let versions = [
            None,
            Some("0.9.0"),
            Some("1.0.0"),
            Some("2.0.0"),
            Some("junk"),
        ];
        let mut seen = std::collections::BTreeSet::new();
        for bound in [true, false] {
            for state in states {
                for link in links {
                    for live in [false, true] {
                        for theirs in versions {
                            let other = machine(1, state);
                            let device = link.map(|linked| DeviceState {
                                key: other.key.to_hex(),
                                linked,
                                online: linked && live,
                                ..Default::default()
                            });
                            let s = fleet(&me, &other, bound, device);
                            let (standing, reason) = standing(&s, &other, theirs, "1.0.0");
                            seen.insert(standing.code());
                            assert!(!reason.is_empty(), "{standing:?}");
                            let expect = match (bound, state, link, live, theirs) {
                                (_, MachineState::Revoked, ..) => Standing::Removed,
                                (true, MachineState::Pending, ..) => Standing::Allow,
                                (true, MachineState::Active, None | Some(false), ..) => {
                                    Standing::Connecting
                                }
                                (true, MachineState::Active, Some(true), true, Some("0.9.0")) => {
                                    Standing::Update
                                }
                                (true, MachineState::Active, Some(true), true, _) => {
                                    Standing::Online
                                }
                                _ => Standing::Offline,
                            };
                            assert_eq!(
                                standing, expect,
                                "{bound} {state:?} {link:?} {live} {theirs:?}"
                            );
                            let online = row(&s, &other)["online"] == true;
                            assert_eq!(
                                online,
                                matches!(expect, Standing::Online | Standing::Update),
                                "{expect:?}"
                            );
                        }
                    }
                }
            }
        }
        // This computer: in the account, waiting for its allow, or removed.
        for (state, bound, expect) in [
            (MachineState::Active, true, Standing::This),
            (MachineState::Active, false, Standing::Offline),
            (MachineState::Pending, false, Standing::Waiting),
            (MachineState::Revoked, false, Standing::Removed),
        ] {
            let mine = machine(0, state);
            let s = fleet(&mine, &machine(1, MachineState::Active), bound, None);
            let (standing, reason) = standing(&s, &mine, Some("1.0.0"), "1.0.0");
            assert_eq!(standing, expect, "{state:?} {bound}");
            assert!(!reason.is_empty());
            seen.insert(standing.code());
        }
        assert_eq!(seen.len(), 8, "{seen:?}");
        // The row carries the one state, its reason and the time it was last seen.
        let other = machine(1, MachineState::Active);
        let gone = DeviceState {
            key: other.key.to_hex(),
            linked: true,
            ..Default::default()
        };
        let v = row(&fleet(&me, &other, true, Some(gone)), &other);
        assert_eq!(v["status"], "offline", "{v}");
        assert!(v["reason"].as_str().unwrap().contains("Air"), "{v}");
        assert_eq!(
            v["reason"],
            "You can read Air’s threads here. Keep your draft and press Send when Air is online."
        );
        assert!(v["seen_at"].is_null(), "{v}");
    }

    /// Another computer's pending row says whether this computer already links it (by the person's GitHub account or
    /// a pairing code): only then does the approver offer one Allow instead of a typed code.
    #[test]
    fn a_pending_row_says_whether_this_computer_already_links_it() {
        let (me, linked, other) = (
            machine(0, MachineState::Active),
            machine(1, MachineState::Pending),
            machine(2, MachineState::Pending),
        );
        let device = |m: &Machine, linked: bool| seq_shell::account::DeviceState {
            key: m.key.to_hex(),
            linked,
            ..Default::default()
        };
        let s = AccountStatus {
            url: None,
            signed_in: true,
            bound: true,
            person: None,
            machine: Some(me.clone()),
            machines: vec![me.clone(), linked.clone(), other.clone()],
            devices: vec![device(&linked, true), device(&other, false)],
        };
        let v = status(&s);
        let pending = v["pending"].as_array().unwrap();
        assert_eq!(pending[0]["linked"], true, "{}", pending[0]);
        assert_eq!(pending[1]["linked"], false, "{}", pending[1]);
        assert!(
            row(&s, &me).get("linked").is_none(),
            "only another computer's pending row"
        );
    }
}
