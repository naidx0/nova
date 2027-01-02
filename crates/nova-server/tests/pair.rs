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
        let (link, digits) = (next("Link:"), next("Six-digit code:"));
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

/// So many Novas that run, and the relay that they all use, with its port.
fn all<const N: usize>() -> ([Try; N], Ends, String) {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let relay = Command::new(env!("CARGO_BIN_EXE_pretend-relay")).arg(&port).stdout(Stdio::piped()).spawn();
    let mut relay = Ends(relay.unwrap());
    BufReader::new(relay.0.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
    let all = [(); N].map(|()| {
        let mut it = Try::new();
        it.env.push(("NOVA_RELAY", format!("http://127.0.0.1:{port}")));
        it.well("start");
        it
    });
    (all, relay, port)
}

#[test]
fn the_terminal_hears_what_became_of_its_code() {
    let ([here, own, other], _relay, _) = all();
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
    assert!(!well && said.contains("no longer valid"), "a newer code takes its place: {said}");
    let wrong = if code.digits == "000000" { "111111" } else { "000000" };
    for _ in 0..3 {
        assert!(uses(&other, &code, wrong).contains("\"no\""));
    }
    let (well, said) = code.ends();
    assert!(!well && said.contains("wrong three times"), "{said}");
}

/// Until the log of this one has such a line, and all that it has by then.
fn writes(it: &Try, words: &str) -> String {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let log = it.log();
        if log.lines().any(|it| it.ends_with(words)) {
            return log;
        }
        assert!(Instant::now() < end, "{words:?} is not in the log:\n{log}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Who looks why their other computer was away finds it in `engine.log`, and nothing that says which computer that is.
#[test]
fn the_log_says_when_a_line_to_another_computer_comes_and_why_it_goes_and_names_nobody() {
    let ([here, own], _relay, port) = all();
    let code = Pair::new(&here);
    let mut window = Command::new(env!("CARGO_BIN_EXE_pretend-window"));
    let mut window = Ends(window.arg(own.data()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
    let mut says = BufReader::new(window.0.stdout.take().unwrap()).lines();
    let mut asks = |it: serde_json::Value| writeln!(window.0.stdin.as_mut().unwrap(), "{it}").unwrap();
    asks(serde_json::json!([1, "pair", code.link, code.digits]));
    let came: serde_json::Value = serde_json::from_str(&says.next().unwrap().unwrap()).unwrap();
    let id = came[2].as_str().unwrap().to_owned();
    // It stays as long as this window has it open.
    asks(serde_json::json!([2, "open", "far", id]));
    says.next().unwrap().unwrap();
    writes(&own, " Connection to computer 1 is up, over the relay.");
    writes(&here, " Connection from computer 1 is up, over the relay.");
    here.well("stop");
    let logs = [
        writes(&own, " Connection to computer 1 ended: that computer is going to sleep or Nova is quitting there."),
        here.log(),
    ];
    for who in [id.as_str(), "127.0.0.1", &port, &code.link, &code.digits] {
        assert!(!logs.iter().any(|log| log.contains(who)), "{who} is in a log: {logs:?}");
    }
}

/// The door through which windows reach the other computers is one of the engine's own. Without it they all seem to be away.
#[test]
fn the_log_says_that_no_window_reaches_another_computer_any_more() {
    let it = Try::new();
    std::fs::create_dir_all(it.data().join("road/host.sock")).unwrap();
    it.well("start");
    let log =
        writes(&it, " Nova's windows can't reach other computers until Nova restarts: Is a directory (os error 21).");
    assert!(!log.contains(&it.data().display().to_string()), "{log}");
}
