//! One Connect login per authenticated desktop or headless bridge.
use crate::boot;
use seq_shell::{
    account::{check_code, refresh, AccountStatus, Login, Machine, MachineState, Signin},
    e,
    peers::{connect, KeyId},
    Api, R,
};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::{io::Write, sync::Arc, time::Duration};

pub type Client = Arc<Mutex<Login>>;

fn row(s: &AccountStatus, m: &Machine) -> Value {
    let key = m.key.to_hex();
    let this = s.machine.as_ref().is_some_and(|mine| mine.key == m.key);
    let device = s.devices.iter().find(|d| d.key == key);
    let online =
        s.bound && m.state == MachineState::Active && (this || device.is_some_and(|d| d.online));
    let transport = match device.and_then(|d| d.path.as_deref()).filter(|_| online) {
        Some("direct") => Some("Direct P2P"),
        Some("relay") => Some("Relay"),
        _ => None,
    };
    let mut v = json!({"key":key,"name":m.name,"this":this,"state":format!("{:?}",m.state),
           "online":online,"transport":transport,"os":this.then_some(std::env::consts::OS),"providers":[],"rtt_ms":null,
           "version":this.then_some(env!("CARGO_PKG_VERSION"))});
    // A pending computer's code is read off its own screen and typed on the approver, never handed to the approver.
    if this || m.state != MachineState::Pending {
        v["fingerprint"] = json!(m.key.fingerprint());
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

fn ready(api: &Api, s: AccountStatus) -> R<AccountStatus> {
    if s.bound {
        let live = api.live.get().ok_or("No peer runtime")?;
        if live.peers.get().is_none() {
            boot::start_peers(live, boot::app_peers(), true)?;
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
        }
        if v["online"] == true && v["this"] == false {
            if let Ok(info) = connect::info(api, m.key) {
                v["os"] = info["os"].clone();
                v["providers"] = info["providers"].clone();
                v["rtt_ms"] = info["rtt_ms"].clone();
                v["version"] = info["version"].clone();
            }
        }
        rows.push(v)
    }
    Ok(Value::Array(rows))
}

pub fn dispatch(api: &Api, client: &Client, method: &str, p: &Value) -> R<Value> {
    let arg = |k: &str| p[k].as_str().ok_or_else(|| format!("Missing {k}"));
    match method {
        "connect.signin_start" => {
            client
                .lock()
                .map_err(e)?
                .signin_start(api, arg("provider")?, p["email"].as_str())
        }
        "connect.signin_poll" => match client
            .lock()
            .map_err(e)?
            .signin_poll(api, p["code"].as_str().or_else(|| p["credential"].as_str()))?
        {
            Signin::Pending(v) => Ok(v),
            Signin::Complete(s) => Ok(json!({"pending":false,"status":status(&ready(api,*s)?)})),
        },
        "connect.status" => Ok(status(&ready(api, refresh(api)?)?)),
        "connect.machines" => machines(api, &ready(api, refresh(api)?)?),
        _ => {
            let key = arg("key")?;
            let id = KeyId::from_hex(key).ok_or("Invalid machine key")?;
            if method == "connect.admit" {
                // Before any registry call: a mistyped code asks nothing of the account server.
                check_code(&id, arg("code")?)?;
            }
            let s = ready(api, refresh(api)?)?;
            if !s.bound || s.machine.as_ref().is_some_and(|m| m.key == id) {
                return Err("Sign in on another active computer".into());
            }
            let m = s
                .machines
                .iter()
                .find(|m| m.key == id)
                .ok_or("Unknown computer")?;
            match method {
                "connect.admit" if m.state == MachineState::Pending => {
                    Ok(status(&api.account_admit(key, arg("code")?)?))
                }
                _ if m.state != MachineState::Active => Err("That computer is not active".into()),
                "connect.revoke" => Ok(status(&api.account_revoke(key)?)),
                "connect.port_forward" => Ok(
                    json!({"url":connect::port_forward(api, key,serde_json::from_value(p["port"].clone()).map_err(|_|"Invalid port")?)?}),
                ),
                "connect.handoff" => connect::handoff(api, key, arg("thread")?.parse().map_err(e)?),
                "connect.update" => connect::update(api, key, arg("version")?),
                "connect.ping" => Ok(json!(connect::ping(api, id, &m.name))),
                _ => Err("Invalid Connect request".into()),
            }
        }
    }
}

/// Refresh the admission set even when the Computers panel is closed.
pub fn monitor(api: &Arc<Api>) {
    let weak = Arc::downgrade(api);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let Some(api) = weak.upgrade() else { break };
        if api.live.get().is_some_and(|l| l.peers.get().is_some()) {
            // Refreshed signed in or not: a lost session or a credential store that cannot be read clears the
            // admission set too (refresh admits nobody unless the read is bound).
            let signed_in = seq_shell::account::signed_in();
            if let (true, Ok(s)) = (signed_in, refresh(&api)) {
                api.events.emit("connect://status", status(&s));
            }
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
            let reply = call("connect.signin_poll", json!({}))?;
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

pub fn headless() -> R<()> {
    if std::env::args().len() != 2 {
        return Err("Usage: seq-bridge connect (set SEQUENCE_ID_URL to the registry)".into());
    }
    let app = boot::boot_with_seqd(
        boot::Paths::app()?,
        None,
        None,
        seq_shell::seqd_path().into(),
        false,
    )
    .map_err(e)?;
    let client = Client::default();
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
}
