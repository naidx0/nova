//! A machine stands where nobody sits: what goes wrong there mends itself or is said.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

fn until(what: &str, there: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !there() {
        assert!(Instant::now() < end, "this did not come: {what}");
        sleep(Duration::from_millis(50));
    }
}

/// What the service manager does each time that the program ended badly, until one stays.
fn begins_again(it: &Try, times: usize) -> Option<Child> {
    for _ in 0..times {
        let mut serves = it.runs(&it.door(), "serve").spawn().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while serves.try_wait().unwrap().is_none() {
            if it.log().contains("kept crashing") && it.nova("status").0 == 0 {
                return Some(serves);
            }
            assert!(Instant::now() < end, "it neither ends nor makes room:\n{}", it.log());
            sleep(Duration::from_millis(50));
        }
    }
    None
}

/// The programs that serve from this place, by number, and whether each is a new one that is just tried.
fn serve(it: &Try) -> Vec<(String, bool)> {
    let of = |at: PathBuf| {
        let words = fs::read_to_string(at.join("cmdline")).ok()?;
        let words: Vec<_> = words.split('\0').collect();
        let its = fs::read_link(at.join("exe")).ok()?.starts_with(it.at.path()) && words.get(1) == Some(&"serve");
        its.then(|| (at.file_name().unwrap().display().to_string(), words.contains(&"--under")))
    };
    fs::read_dir("/proc").unwrap().filter_map(|it| of(it.ok()?.path())).collect()
}

fn ends(number: &str, how: &str) {
    Command::new("kill").args([how, number]).status().unwrap();
}

/// The person says stop while one is just beginning. It has to be the last word.
#[test]
fn a_stop_holds_also_for_one_that_is_just_beginning() {
    let it = Try::new();
    it.well("start");
    it.well("stop");
    for n in 0..24 {
        let _ = fs::remove_file(it.data().join("stopped"));
        let mut serves = it.runs(&it.door(), "serve").spawn().unwrap();
        sleep(Duration::from_millis(5 * n));
        let said = it.well("stop");
        assert!(serve(&it).is_empty(), "it says {said:?} and one runs on, begun {} ms before", 5 * n);
        serves.wait().unwrap();
    }
}

/// While a program begins, the system already names its file and not yet its words. On a busy computer that takes a while, and
/// whoever stops Nova just then may not hear that nothing runs.
#[test]
fn a_stop_waits_for_one_that_has_no_words_yet() {
    let it = Try::new();
    it.well("start");
    it.well("stop");
    // It stays as it is at that moment until its line ends.
    let program = it.door().with_file_name("begins");
    fs::copy("/bin/sh", &program).unwrap();
    let mut begins = Command::new(&program).arg0("").stdin(Stdio::piped()).spawn().unwrap();
    let words = || fs::read(format!("/proc/{}/cmdline", begins.id())).unwrap();
    assert!(words().iter().all(|it| *it == 0), "{:?}", words());
    let line = begins.stdin.take();
    let goes = std::thread::spawn(move || {
        sleep(Duration::from_secs(1));
        drop(line);
    });
    let said = it.well("stop");
    let gone = begins.try_wait().unwrap().is_some();
    goes.join().unwrap();
    begins.wait().unwrap();
    assert!(gone && said.contains("Nova is stopped"), "it says {said:?}, and one is still beginning");
}

/// The person stops it or the computer goes down, just when a new version is tried. That says nothing about that version.
#[test]
fn a_version_that_was_stopped_while_it_was_tried_is_no_bad_one() {
    for how in ["stop", "the system"] {
        let it = Try::new();
        let [first, second] = ["0.1.0", "0.2.0"].map(|says| it.version(says));
        assert_eq!(it.runs(&first, "start").status().unwrap().code(), Some(0));
        let mut comes = it.runs(&second, "start").spawn().unwrap();
        until("the new one", || serve(&it).iter().any(|it| it.1));
        if how == "stop" {
            it.well("stop");
        } else {
            for (one, _) in serve(&it).iter().filter(|it| !it.1) {
                ends(one, "-TERM");
            }
            until("its end", || serve(&it).is_empty());
        }
        comes.kill().unwrap();
        comes.wait().unwrap();
        assert!(!it.log().contains("did not open"), "by {how}:\n{}", it.log());
        it.well("start");
        assert!(it.well("status").contains("Nova 0.2 is running."), "by {how}:\n{}", it.log());
    }
}

/// It answered once, so it counted for good. Then it dies each time, and nobody sits there.
#[test]
fn a_version_that_answers_and_then_dies_each_time_makes_room_for_the_one_before() {
    let it = Try::new();
    let first = it.version("0.1.0");
    assert!(it.runs(&first, "start").output().unwrap().status.success());
    let second = it.version("0.2.0 dies");
    let said = it.runs(&second, "start").output().unwrap();
    assert!(String::from_utf8_lossy(&said.stdout).contains("Nova 0.2 is running."), "it answers first: {said:?}");
    until("its first end", || it.nova("status").0 == 3);
    let serves = begins_again(&it, 6);
    assert!(serves.is_some(), "the one before is not used:\n{}", it.log());
    let said = it.well("status");
    assert!(said.contains("Nova 0.1 is running.") && said.contains("Nova 0.2 kept crashing here"), "{said}");
    it.well("stop");
    serves.unwrap().wait().unwrap();
    // The next start of the computer does not try it again.
    assert!(it.well("start").contains("Nova 0.1 is running."));
}

/// The same on a computer without a service manager, as in a container: nobody else starts it again there.
#[test]
fn without_a_service_manager_it_comes_back_by_itself_and_so_does_the_one_before() {
    let it = Try::new();
    let first = it.version("0.1.0");
    assert!(it.runs(&first, "start").output().unwrap().status.success());
    // It is killed, and nobody sits there.
    let engine = || serve(&it).into_iter().map(|it| it.0).max_by_key(|it| it.parse::<u32>().unwrap());
    let was = engine().unwrap();
    ends(&was, "-KILL");
    until("it is back", || engine().is_some_and(|it| it != was) && it.nova("status").0 == 0);
    let second = it.version("0.2.0 dies");
    let said = it.runs(&second, "start").output().unwrap();
    assert!(String::from_utf8_lossy(&said.stdout).contains("Nova 0.2 is running."), "it answers first: {said:?}");
    until("the one before", || it.log().contains("kept crashing") && it.nova("status").0 == 0);
    let said = it.well("status");
    assert!(said.contains("Nova 0.1 is running.") && said.contains("Nova 0.2 kept crashing here"), "{said}");
    // A stop is the last word, and nothing of it stays.
    it.well("stop");
    assert!(serve(&it).is_empty(), "{:?}", serve(&it));
    sleep(Duration::from_secs(3));
    assert_eq!((it.nova("status").0, serve(&it).len()), (3, 0));
}

/// One that ran for a while is no new one any more. That the power goes three times is not its fault.
#[test]
fn a_version_that_lasted_stays_whatever_ends_it_later() {
    let mut it = Try::new();
    it.env.push(("NOVA_LASTS", "200".into()));
    for says in ["0.1.0", "0.2.0"] {
        assert!(it.runs(&it.version(says), "start").output().unwrap().status.success());
    }
    until("that it lasted", || fs::read_to_string(it.data().join("begins")).is_ok_and(|it| it.contains("lasted")));
    it.env[0].1 = "3600000".into();
    let mut all = vec![];
    for _ in 0..5 {
        until("it runs", || it.nova("status").0 == 0);
        for (one, _) in serve(&it) {
            ends(&one, "-KILL");
        }
        until("its end", || it.nova("status").0 == 3);
        all.push(it.runs(&it.door(), "serve").spawn().unwrap());
    }
    until("it runs", || it.nova("status").0 == 0);
    assert!(it.well("status").contains("Nova 0.2 is running."));
    it.well("stop");
    for mut it in all {
        it.wait().unwrap();
    }
}

/// The network takes everything and answers nothing. What is looked for then may not hold up the engine.
#[test]
fn a_network_that_answers_nothing_holds_no_start_up() {
    let it = Try::new();
    let deaf = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let public =
        Command::new(env!("CARGO_BIN_EXE_pretend-sign")).arg("public").env("NOVA_SIGN", "07".repeat(32)).output();
    let source =
        format!("http://{}/\n{}", deaf.local_addr().unwrap(), String::from_utf8(public.unwrap().stdout).unwrap());
    fs::write(it.at.path().join("source"), source).unwrap();
    it.well("start");
    let mut all = vec![];
    for _ in 0..4 {
        for (one, _) in serve(&it) {
            ends(&one, "-KILL");
        }
        until("its end", || it.nova("status").0 == 3);
        let begun = Instant::now();
        all.push(it.runs(&it.door(), "serve").spawn().unwrap());
        until("it runs", || it.nova("status").0 == 0);
        assert!(begun.elapsed() < Duration::from_secs(20), "it took {:?}:\n{}", begun.elapsed(), it.log());
    }
    // It did ask, or this says nothing.
    deaf.set_nonblocking(true).unwrap();
    assert!(deaf.accept().is_ok());
    it.well("stop");
    for mut it in all {
        it.wait().unwrap();
    }
}

/// The first one ever has nobody before it. What mends it is looked for before the engine begins, and not after a minute that
/// it never has.
#[test]
fn a_version_that_dies_early_looks_for_the_one_that_mends_it() {
    let it = Try::new();
    let web = it.at.path().join("web");
    fs::create_dir(&web).unwrap();
    let key = "07".repeat(32);
    let signs = || {
        let mut signs = Command::new(env!("CARGO_BIN_EXE_pretend-sign"));
        signs.env("NOVA_SIGN", &key).stdin(Stdio::piped()).stdout(Stdio::piped());
        signs
    };
    let mut serves = Command::new("python3")
        .args(["-u", "-m", "http.server", "--bind", "127.0.0.1", "0", "--directory"])
        .arg(&web)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut said = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(serves.stdout.as_mut().unwrap()), &mut said).unwrap();
    let port = said.split("port ").nth(1).unwrap().split(' ').next().unwrap();
    let public = signs().arg("public").output().unwrap().stdout;
    let source = format!("http://127.0.0.1:{port}/\n{}", String::from_utf8(public).unwrap());
    fs::write(it.at.path().join("source"), source).unwrap();

    let mends = it.version("0.2.0");
    let bytes = fs::read(&mends).unwrap();
    fs::write(web.join("nova-2"), &bytes).unwrap();
    let sum: String = <sha2::Sha256 as sha2::Digest>::digest(&bytes).iter().map(|it| format!("{it:02x}")).collect();
    let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let list = serde_json::json!({"version": "0.2.0", "made": made, "files": [
        {"system": nova_setup::SYSTEM, "name": "nova-2", "size": bytes.len(), "sha256": sum}]});
    let mut sign = signs().spawn().unwrap();
    std::io::Write::write_all(sign.stdin.as_mut().unwrap(), list.to_string().as_bytes()).unwrap();
    fs::write(web.join("latest.txt"), sign.wait_with_output().unwrap().stdout).unwrap();

    it.runs(&it.version("0.1.0 dies"), "start").output().unwrap();
    let mut mended = false;
    for _ in 0..8 {
        let mut serve = it.runs(&it.door(), "serve").spawn().unwrap();
        let end = Instant::now() + Duration::from_secs(60);
        while !mended && serve.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "{}", it.log());
            sleep(Duration::from_millis(50));
            mended = it.nova("status").1.contains("Nova 0.2 is running.");
        }
        if mended {
            it.well("stop");
            serve.wait().unwrap();
            break;
        }
    }
    serves.kill().unwrap();
    serves.wait().unwrap();
    assert!(mended, "{}", it.log());
}
