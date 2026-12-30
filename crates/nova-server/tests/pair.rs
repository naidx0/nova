//! What the terminal says of a code while it waits. Two Novas, and a relay of their own in between.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

#[path = "helpers/one.rs"]
mod one;
#[path = "../../nova-keys/tests/pretend_store/mod.rs"]
mod pretend_store;

use one::Try;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `nova pair` in a terminal, as far as the code.
struct Pair {
    run: Ends,
    says: BufReader<std::process::ChildStdout>,
    link: String,
    digits: String,
}

impl Pair {
    fn new(it: &Try) -> Self {
        let mut run = Ends(it.run("pair").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap());
        let mut says = BufReader::new(run.0.stdout.take().unwrap());
        let mut next = |what: &str| {
            let mut line = String::new();
            while !line.contains(what) {
                line.clear();
                assert!(says.read_line(&mut line).unwrap() > 0, "no code");
            }
            line.split_whitespace().last().unwrap().to_owned()
        };
        let (link, digits) = (next("The link:"), next("The six digits:"));
        Self { run, says, link, digits }
    }

    /// How it ended and all it said, soon.
    fn ends(mut self) -> (bool, String) {
        let end = Instant::now() + Duration::from_secs(20);
        while self.run.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "the terminal still waits, and nobody can use that code any more");
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut said = String::new();
        self.says.read_to_string(&mut said).unwrap();
        self.run.0.stderr.take().unwrap().read_to_string(&mut said).unwrap();
        (self.run.0.wait().unwrap().success(), said)
    }
}

/// The person at their own computer. What came of it.
fn uses(own: &Try, code: &Pair, digits: &str) -> String {
    let mut window = Command::new(env!("CARGO_BIN_EXE_pretend-window"));
    let mut window = Ends(window.arg(own.data()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
    writeln!(window.0.stdin.as_mut().unwrap(), "{}", serde_json::json!([1, "pair", code.link, digits])).unwrap();
    let mut line = String::new();
    BufReader::new(window.0.stdout.take().unwrap()).read_line(&mut line).unwrap();
    line
}

#[test]
fn the_terminal_hears_what_became_of_its_code() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let relay = Command::new(env!("CARGO_BIN_EXE_pretend-relay")).arg(&port).stdout(Stdio::piped()).spawn();
    let mut relay = Ends(relay.unwrap());
    BufReader::new(relay.0.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
    let [here, own, other] = [(); 3].map(|()| {
        let mut it = Try::new();
        it.env.push(("NOVA_RELAY", format!("http://127.0.0.1:{port}")));
        it.well("start");
        it
    });
    // The second time this one knows that computer already, as when Nova was set up anew there.
    for time in ["first", "second"] {
        let code = Pair::new(&here);
        let came = uses(&own, &code, &code.digits);
        assert!(came.contains("reply"), "the {time} time: {came}");
        let (well, said) = code.ends();
        assert!(well && said.contains("Connected."), "the {time} time: {said}");
    }
    let (first, code) = (Pair::new(&here), Pair::new(&here));
    let (well, said) = first.ends();
    assert!(!well && said.contains("not good any more"), "a newer code takes its place: {said}");
    let wrong = if code.digits == "000000" { "111111" } else { "000000" };
    for _ in 0..3 {
        assert!(uses(&other, &code, wrong).contains("\"no\""));
    }
    let (well, said) = code.ends();
    assert!(!well && said.contains("wrong three times"), "{said}");
}
