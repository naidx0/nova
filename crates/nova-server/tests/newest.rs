//! One computer of the person brings a server to the newest Nova. Nobody sits at that one. Two Novas, a relay of their own
//! in between, and a place for new versions that only pretends.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const KEY: &str = "0707070707070707070707070707070707070707070707070707070707070707";

struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn line(from: &mut impl BufRead) -> String {
    let mut line = String::new();
    from.read_line(&mut line).unwrap();
    line
}

fn signs(what: Option<&[u8]>) -> Vec<u8> {
    let mut signs = Command::new(env!("CARGO_BIN_EXE_pretend-sign"));
    signs.env("NOVA_SIGN", KEY).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut signs = signs.args(what.is_none().then_some("public")).spawn().unwrap();
    signs.stdin.take().unwrap().write_all(what.unwrap_or_default()).unwrap();
    signs.wait_with_output().unwrap().stdout
}

/// Where new versions lie, for one computer.
struct Web {
    at: PathBuf,
    _serves: Ends,
}

impl Web {
    fn of(it: &Try) -> Self {
        let at = it.at.path().join("web");
        fs::create_dir(&at).unwrap();
        let mut serves = Command::new("python3");
        serves.args(["-u", "-m", "http.server", "--bind", "127.0.0.1", "0", "--directory"]).arg(&at);
        let mut serves = Ends(serves.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
        let said = line(&mut BufReader::new(serves.0.stdout.as_mut().unwrap()));
        let port = said.split("port ").nth(1).unwrap().split(' ').next().unwrap().to_owned();
        let source = format!("http://127.0.0.1:{port}/\n{}", String::from_utf8(signs(None)).unwrap());
        fs::write(it.at.path().join("source"), source).unwrap();
        Self { at, _serves: serves }
    }

    /// From now on this is the newest one.
    fn offers(&self, it: &Try, says: &str) {
        let bytes = fs::read(it.version(says)).unwrap();
        fs::write(self.at.join("nova-new"), &bytes).unwrap();
        let sum: String = <sha2::Sha256 as sha2::Digest>::digest(&bytes).iter().map(|it| format!("{it:02x}")).collect();
        let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let version = says.split(' ').next().unwrap();
        let list = json!({"version": version, "made": made, "files": [
            {"system": nova_setup::SYSTEM, "name": "nova-new", "size": bytes.len(), "sha256": sum}]});
        fs::write(self.at.join("latest.txt"), signs(Some(list.to_string().as_bytes()))).unwrap();
    }
}

/// The person at their own computer.
struct Window {
    run: Ends,
    says: BufReader<std::process::ChildStdout>,
    number: u32,
}

impl Window {
    fn of(own: &Try) -> Self {
        let mut run = Command::new(env!("CARGO_BIN_EXE_pretend-window"));
        let mut run = Ends(run.arg(own.data()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
        let says = BufReader::new(run.0.stdout.take().unwrap());
        Self { run, says, number: 0 }
    }

    fn asks(&mut self, words: &[Value]) -> Value {
        self.number += 1;
        let all = [&[json!(self.number)], words].concat();
        writeln!(self.run.0.stdin.as_mut().unwrap(), "{}", Value::from(all)).unwrap();
        serde_json::from_str(&line(&mut self.says)).unwrap()
    }

    /// Says one word to that computer on a line of its own, and all that it hears within this time.
    fn newest(&mut self, id: &Value, word: &Value, ms: u32) -> Vec<Value> {
        let said = self.asks(&[json!("raw"), id.clone(), json!([word.to_string()]), json!(ms)]);
        let all = said[2]["said"].as_array().cloned().unwrap_or_default();
        all.iter().map(|it| serde_json::from_str(it.as_str().unwrap()).unwrap()).collect()
    }

    /// Asks again after each change, as a window does, until it is over there.
    fn until_over(&mut self, id: &Value, word: &Value) -> Vec<Value> {
        let (end, mut all) = (Instant::now() + Duration::from_secs(90), vec![]);
        while Instant::now() < end {
            all.extend(self.newest(id, word, 1500));
            let last = all.last().map(|it: &Value| it["far"]["is"].clone()).unwrap_or_default();
            if ["newest", "bad", "off", "rests", "refused", "away", "cannot"].iter().any(|it| last == *it) {
                return all;
            }
        }
        panic!("it is never over: {all:?}");
    }
}

/// A server with the Nova 0.1, the own computer, and what stands between them.
struct Both {
    here: Try,
    window: Window,
    id: Value,
    web: Web,
    _own: Try,
    _relay: Ends,
}

fn both() -> Both {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let relay = Command::new(env!("CARGO_BIN_EXE_pretend-relay")).arg(&port).stdout(Stdio::piped()).spawn();
    let mut relay = Ends(relay.unwrap());
    line(&mut BufReader::new(relay.0.stdout.take().unwrap()));
    let [here, own] = [(); 2].map(|()| {
        let mut it = Try::new();
        it.env.push(("NOVA_RELAY", format!("http://127.0.0.1:{port}")));
        it
    });
    let web = Web::of(&here);
    web.offers(&here, "0.1.0");
    assert!(here.runs(&here.version("0.1.0"), "start").output().unwrap().status.success());
    own.well("start");
    let mut pair = Ends(here.run("pair").stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
    let mut says = BufReader::new(pair.0.stdout.take().unwrap());
    let mut next = |what: &str| loop {
        let line = line(&mut says);
        assert!(!line.is_empty(), "no code");
        if line.contains(what) {
            break line.split_whitespace().last().unwrap().to_owned();
        }
    };
    let (link, digits) = (next("The link:"), next("The six digits:"));
    let mut window = Window::of(&own);
    let id = window.asks(&[json!("pair"), json!(link), json!(digits)]);
    assert_eq!(id[0], "reply", "{id}");
    let id = id[2].clone();
    Both { here, window, id, web, _own: own, _relay: relay }
}

fn states(all: &[Value]) -> Vec<String> {
    let mut all: Vec<_> = all.iter().map(|it| it["far"]["is"].as_str().unwrap().to_owned()).collect();
    all.dedup();
    all
}

#[test]
fn a_server_comes_to_the_newest_nova_when_its_person_says_so_elsewhere() {
    let mut it = both();
    let asks = json!({"newest": false});
    assert_eq!(states(&it.window.until_over(&it.id, &asks)), ["rests"], "nobody pressed anything");
    it.web.offers(&it.here, "0.2.0");
    assert_eq!(states(&it.window.until_over(&it.id, &asks)), ["rests"], "who only asks begins nothing");
    let all = it.window.until_over(&it.id, &json!({"newest": true}));
    let is = states(&all);
    assert!(is.iter().any(|it| it == "looks") && is.last().unwrap() == "newest", "{all:?}\n{}", it.here.log());
    assert!(it.here.well("status").contains("Nova 0.2 runs."));
}

#[test]
fn a_server_says_that_the_new_one_did_not_open_and_that_updates_are_off() {
    let mut it = both();
    it.web.offers(&it.here, "0.2.0 ends");
    let press = json!({"newest": true});
    let all = it.window.until_over(&it.id, &press);
    assert_eq!(all.last().unwrap()["far"], json!({"is": "bad", "version": "0.2.0"}), "{all:?}\n{}", it.here.log());
    assert!(it.here.well("status").contains("Nova 0.1 runs."));
    // Whoever only asks hears it too, and it is not tried again.
    let all = it.window.until_over(&it.id, &json!({"newest": false}));
    assert_eq!(states(&all), ["bad"]);
    it.here.well("updates off");
    let all = it.window.until_over(&it.id, &press);
    assert_eq!(states(&all).last().unwrap(), "off", "{all:?}");
}
