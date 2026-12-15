//! Pair two throwaway devices and verify a signed worktree receipt. See docs/CORE-API.md.
use seq_peer::{
    env::CapabilityCard,
    iroh::{IrohOptions, Relays},
};
use seq_shell::peers::{
    commands::{now_ms, Peers, PeersApp},
    env,
    iroh_net::{IrohNet, LocalPair},
    machine::R,
    testing::MemVault,
    KeyId, Machine, Redeemed, RELAY_WAIT,
};
use sequence_core::{
    detect,
    envapi::Roots,
    jobs::{Job, State},
    process::{hide_console, run_bounded},
    store::Store,
    sync::Mutex,
};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

const KEY: &str = "connect-proof";

fn main() -> R<()> {
    let profile = scratch()?;
    // Set both before starting any threads, including those started by iroh.
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", profile.path());
    std::env::set_var("SEQUENCE_DATA", profile.path());
    let args: Vec<_> = std::env::args().skip(1).collect();
    let proof = run(
        profile.path(),
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        |code| {
            println!("PAIR_CODE={code}");
            std::io::stdout().flush().map_err(|e| e.to_string())
        },
    )?;
    println!("{proof}");
    Ok(())
}

fn wait<T>(peers: &Peers, stage: &str, mut poll: impl FnMut(&mut Machine) -> R<Option<T>>) -> R<T> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        if let Some(value) = peers.with(|m| {
            m.pump(now_ms())?;
            poll(m)
        })? {
            return Ok(value);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Err(format!("Timed out waiting for {stage}"))
}

fn join(peers: &Peers, code: &str) -> R<()> {
    for accept in [false, true] {
        let mut step = Some(peers.with(|m| m.redeem_start(code, accept, now_ms()))?);
        let answer = wait(peers, "pairing response", |m| {
            match step.take().ok_or("Missing pairing response")? {
                Redeemed::Done(value) => Ok(Some(value)),
                Redeemed::Again(mut ticket) => {
                    step = Some(match ticket.poll() {
                        Some(reply) => m.redeem_finish(ticket, reply, now_ms())?,
                        None => Redeemed::Again(ticket),
                    });
                    Ok(None)
                }
            }
        })?;
        if (!accept && !answer["offer"].is_object()) || (accept && answer["reply"] != "pending") {
            return Err("Device pairing refused".into());
        }
    }
    wait(peers, "maker approval", |m| {
        let Some(c) = m.device_list().confirm.into_iter().next() else {
            return Ok(None);
        };
        m.confirm_pairing(&c.request, true, now_ms())?;
        Ok(Some(()))
    })
}

fn share(m: &mut Machine, repo: &str, dir: &Path) -> R<()> {
    // Keep even a failed run's checkout and branch out of the supplied repository.
    let source = std::path::absolute(repo).map_err(|e| e.to_string())?;
    if !source.is_dir() {
        return Err("Expected a local Git directory".into());
    }
    let target = dir.join("shared");
    let mut git = Command::new("git");
    hide_console(&mut git);
    git.args(["clone", "--local", "--shared", "--no-checkout", "--"])
        .arg(source)
        .arg(&target);
    let output = run_bounded(git, Duration::from_secs(30), 65536).map_err(|e| e.to_string())?;
    if !output.success() {
        return Err("Could not prepare local Git clone".into());
    }
    m.choose_device_folder(target, now_ms())
}

fn scratch() -> R<tempfile::TempDir> {
    match std::env::var_os("SEQUENCE_DEBUG_PROFILE") {
        Some(root) => tempfile::tempdir_in(root),
        None => tempfile::tempdir(),
    }
    .map_err(|e| e.to_string())
}

fn run(dir: &Path, args: &[&str], publish: impl FnOnce(&str) -> R<()>) -> R<Value> {
    let start = Instant::now();
    let mut flags = std::collections::BTreeMap::new();
    for pair in args.chunks(2) {
        if pair.len() != 2
            || !matches!(
                pair[0],
                "--role" | "--relays" | "--repo" | "--revision" | "--code" | "--check"
            )
            || flags.insert(pair[0], pair[1]).is_some()
        {
            return Err("Expected --role maker --revision SHA [--check 'git status'] or --role joiner --code CODE --repo DIR [--relays public|off]".into());
        }
    }
    let get = |key| flags.get(key).copied();
    let role = get("--role").ok_or("Missing --role")?;
    let local = match get("--relays").unwrap_or("public") {
        "off" => true,
        "public" => false,
        _ => return Err("Expected --relays public|off".into()),
    };
    let check = get("--check").map(|s| s.split_whitespace().map(String::from).collect::<Vec<_>>());
    if check.as_ref().is_some_and(Vec::is_empty) {
        return Err("Empty check".into());
    }
    let mut pair = LocalPair::default();
    let code = match role {
        "maker" => {
            if get("--code").is_some() || get("--repo").is_some() {
                return Err("Only the joiner takes --code and --repo".into());
            }
            get("--revision").ok_or("Missing --revision")?;
            None
        }
        "joiner" => {
            if check.is_some() || get("--revision").is_some() {
                return Err("Only the maker takes --revision and --check".into());
            }
            let mut code = get("--code").ok_or("Missing --code")?;
            if local {
                let (raw, port) = code.rsplit_once('@').ok_or("Missing loopback port")?;
                pair.port = Some(port.parse().map_err(|_| "Invalid loopback port")?);
                code = raw;
            }
            Some(code)
        }
        _ => return Err("Expected --role maker|joiner".into()),
    };
    let endpoint = pair.clone();
    let mut m = Machine::open(
        dir,
        &MemVault::default(),
        "Connect",
        Box::new(move |id, _| {
            let mut net = IrohNet::with_options(
                id,
                IrohOptions {
                    relays: if local { Relays::Off } else { Relays::Public },
                    bind: local.then(|| ([127, 0, 0, 1], 0).into()),
                    ..Default::default()
                },
            )?;
            net.local_pair = local.then(|| endpoint.clone());
            Ok(Box::new(net))
        }),
        now_ms(),
    )?;
    m.set_device_name(role);
    m.acknowledge(now_ms())?;
    m.set_device_agents(
        detect::detect_in(
            &sequence_core::providers::builtin_registry(),
            &std::env::var("PATH").unwrap_or_default(),
        )
        .into_iter()
        .map(|cli| (cli.kind.clone(), cli.name, cli.kind))
        .collect(),
    );
    if code.is_some() {
        share(&mut m, get("--repo").ok_or("Missing --repo")?, dir)?;
    }
    let peers = Arc::new(PeersApp::on(m));
    let store = Store::open(dir.join("sequence.db")).map_err(|e| e.to_string())?;
    let env = env::spawn(
        Arc::new(Mutex::new(store)),
        peers.clone(),
        Box::new(|_| Roots::new(None, &[], &[])),
    )
    .ok_or("Cannot serve environment")?;
    wait(&peers, "node startup", |m| {
        Ok((m.peers_status()["link"] == "online").then_some(()))
    })?;
    if let Some(code) = code {
        join(&peers, code)?;
    } else {
        let mut code = wait(&peers, "device code", |m| match m.device_code(now_ms()) {
            Ok(pair) => Ok(Some(pair.code)),
            Err(e) if e == RELAY_WAIT => Ok(None),
            Err(e) => Err(e),
        })?;
        if local {
            let port = wait(&peers, "loopback rendezvous", |_| pair.bound_port())?;
            code.push_str(&format!("@{port}"));
        }
        publish(&code)?;
        wait(&peers, "join request", |m| {
            let Some(req) = m.device_list().waiting.into_iter().next() else {
                return Ok(None);
            };
            m.approve_join(&req.request, true, now_ms())?;
            Ok(Some(()))
        })?;
    }
    let other = wait(&peers, "online link", |m| {
        Ok(m.device_list()
            .devices
            .into_iter()
            .find(|d| !d.this && d.online && d.pair_number.is_none())
            .and_then(|d| KeyId::from_hex(&d.key))
            .filter(|k| m.answering_keys().contains(k)))
    })?;
    let mut proof = if code.is_some() {
        let id = wait(&peers, "signed acknowledgement", |m| {
            Ok(m.received_job(other, KEY)?
                .and_then(|(id, acked)| acked.then_some(id)))
        })?;
        let proof = peers.with(|m| {
            Ok(json!({
                "job_id": id, "acked": true, "remote_os": std::env::consts::OS,
                "events": m.job_events(&id,0)?, "review": m.job_review(&id)?
            }))
        })?;
        // Keep env available while the maker compares its signed receipt to the worker's review.
        let grace = Instant::now();
        wait(&peers, "maker disconnect", |m| {
            Ok((grace.elapsed() >= Duration::from_secs(25)
                || !m.device_list().devices.iter().any(|d| !d.this && d.online))
            .then_some(()))
        })?;
        proof
    } else {
        dispatch(
            &peers,
            &env,
            other,
            get("--revision").ok_or("Missing --revision")?,
            check.unwrap_or_default(),
        )?
    };
    peers.shutdown();
    proof["elapsed_ms"] = json!(start.elapsed().as_millis());
    if proof["events"].as_array().and_then(|a| a.last()) != Some(&json!("completed")) {
        return Err(proof.to_string());
    }
    Ok(proof)
}

fn dispatch(
    peers: &Peers,
    env: &env::EnvHandle,
    other: KeyId,
    revision: &str,
    check_argv: Vec<String>,
) -> R<Value> {
    let call = |method, args| {
        env.call(other, method, args, Duration::from_secs(10))
            .map_err(|e| e.message)
    };
    let card: CapabilityCard =
        serde_json::from_value(call("capabilities", json!({}))?).map_err(|e| e.to_string())?;
    if card.device_id != other || card.online_state != "online" || card.shared_repos.len() != 1 {
        return Err("Expected one online shared repo".into());
    }
    let program = check_argv.first().cloned();
    let id = peers.with(|m| {
        m.dispatch_job(
            other,
            Job {
                repo: card.shared_repos[0].clone(),
                revision: revision.into(),
                idempotency_key: KEY.into(),
                expires_ms: now_ms() + 300000,
                check_argv,
            },
        )
    })?;
    let mut events = peers.with(|m| m.job_events(&id, 0))?;
    let review = wait(peers, "terminal receipt", |m| {
        events.extend(m.job_events(&id, events.len())?);
        if events.last().is_some_and(|s| s.terminal()) {
            Ok(Some(m.job_review(&id)?))
        } else {
            Ok(None)
        }
    })?;
    let remote = call("job_events", json!({"id":id,"after":2}))?;
    if remote["events"] != json!(events[2..])
        || remote["cursor"] != events.len()
        || call("job_review", json!({"id":id}))? != json!(review)
    {
        return Err("Worker journal disagrees with the signed receipt".into());
    }
    if events.last() == Some(&State::Completed)
        && (review.what_passed.is_empty()
            || program.is_some_and(|p| !review.what_passed.contains(&format!("{p} (exit 0)"))))
    {
        return Err("Missing check proof".into());
    }
    Ok(json!({
        "mac_os": std::env::consts::OS, "remote_os": card.os,
        "transport_rung": card.transport_rung, "installed_clis": card.installed_clis,
        "shared_repos": card.shared_repos, "job_id": id, "events": events, "review": review
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connect_v2_loopback() {
        if let Ok(repo) = std::env::var("CONNECT_TEST_JOINER_REPO") {
            let code = std::env::var("CONNECT_TEST_PAIR").unwrap();
            let proof = run(
                scratch().unwrap().path(),
                &[
                    "--role", "joiner", "--relays", "off", "--code", &code, "--repo", &repo,
                ],
                |_| unreachable!(),
            )
            .unwrap();
            println!("JOINED={proof}");
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let git = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            sequence_core::process::hide_console(&mut cmd);
            let out = cmd
                .current_dir(&repo)
                .args(args)
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "-q"]);
        std::fs::write(repo.join("only-here"), "proof").unwrap();
        git(&["add", "only-here"]);
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "proof",
        ]);
        let revision = git(&["rev-parse", "HEAD"]);
        let (tx, rx) = std::sync::mpsc::channel();
        let maker = std::thread::spawn(move || {
            run(
                scratch().unwrap().path(),
                &[
                    "--role",
                    "maker",
                    "--relays",
                    "off",
                    "--revision",
                    &revision,
                    "--check",
                    "git ls-files --error-unmatch only-here",
                ],
                |code| {
                    tx.send(code.to_owned()).unwrap();
                    Ok(())
                },
            )
            .unwrap()
        });
        let code = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let mut joiner = Command::new(std::env::current_exe().unwrap());
        hide_console(&mut joiner);
        joiner
            .args(["--exact", "tests::connect_v2_loopback", "--nocapture"])
            .env("CONNECT_TEST_JOINER_REPO", &repo)
            .env("CONNECT_TEST_PAIR", code)
            .env("SEQUENCE_DEBUG_PROFILE", temp.path())
            .env("SEQUENCE_DATA", temp.path());
        let out = run_bounded(joiner, Duration::from_secs(75), 65536).unwrap();
        assert!(out.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let stdout = String::from_utf8(out.stdout).unwrap();
        let joined: Value = serde_json::from_str(
            stdout
                .lines()
                .find_map(|line| line.strip_prefix("JOINED="))
                .unwrap(),
        )
        .unwrap();
        let made = maker.join().unwrap();
        assert!(matches!(
            made["transport_rung"].as_str(),
            Some("lan" | "direct")
        ));
        assert_eq!(made["shared_repos"].as_array().unwrap().len(), 1);
        assert_eq!(made["remote_os"], std::env::consts::OS);
        assert_eq!(
            made["events"],
            json!(["queued", "dispatched", "running", "verifying", "completed"])
        );
        assert!(made["review"]["what_passed"]
            .as_str()
            .unwrap()
            .contains("git"));
        assert_eq!(joined["acked"], true);
        for field in ["job_id", "events", "review"] {
            assert_eq!(made[field], joined[field]);
        }
        assert_eq!(
            git(&["worktree", "list", "--porcelain"])
                .matches("worktree ")
                .count(),
            1
        );
    }
}
