//! `install/install.ps1` as somebody runs it who has no Nova yet, with the PowerShell that every Windows has.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use nova_setup::hex;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    sync::{Arc, Mutex},
};

/// Runs it against a server that has only these files. Gives what it asked for, and what it said when it did not go well.
fn installs(files: Vec<(&'static str, Vec<u8>)>) -> (Vec<String>, Result<(), String>) {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    // Only what is asked for behind this counts: a Nova that runs here asks every new server for the name of its page.
    let ours = "/of-this-test";
    let (from, asked) = (format!("http://{}{ours}", door.local_addr().unwrap()), Arc::new(Mutex::new(vec![])));
    let heard = asked.clone();
    std::thread::spawn(move || {
        for mut to in door.incoming().flatten() {
            let lines: Vec<String> = BufReader::new(to.try_clone().unwrap())
                .lines()
                .map_while(Result::ok)
                .take_while(|it| !it.is_empty())
                .collect();
            let name = lines.first().and_then(|it| it.split(' ').nth(1)?.strip_prefix(ours)?.strip_prefix('/'));
            let Some(name) = name else { continue };
            heard.lock().unwrap().push(name.to_owned());
            let (says, bytes) =
                files.iter().find(|it| it.0 == name).map_or(("404 Not Found", &[][..]), |it| ("200 OK", &it.1));
            let long = bytes.len();
            let _ = write!(to, "HTTP/1.1 {says}\r\nConnection: close\r\nContent-Length: {long}\r\n\r\n");
            let _ = to.write_all(bytes);
        }
    });
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../install/install.ps1");
    let line = format!("Get-Content -Raw -LiteralPath '{script}' | iex");
    let words = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &line];
    let made = Command::new("powershell").args(words).env("NOVA_FROM", from).output().unwrap();
    let said = String::from_utf8_lossy(&made.stderr).into_owned();
    let asked = asked.lock().unwrap().clone();
    (asked, if made.status.success() { Ok(()) } else { Err(said) })
}

/// A download of 169 MB is 63 packed, and Windows opens it by itself. Whatever is wrong with it, the whole one comes.
#[test]
fn the_packed_program_is_fetched_first_and_the_whole_one_when_that_does_not_work() {
    // It says how it is used, and ends.
    let program = fs::read(r"C:\Windows\System32\where.exe").unwrap();
    let pack = |bytes: &[u8]| {
        let mut to = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        to.write_all(bytes).unwrap();
        to.finish().unwrap()
    };
    let sums = format!("{}  Nova.exe\n", hex(&Sha256::digest(&program))).into_bytes();
    let packed = pack(&program);
    let half = packed[..packed.len() / 2].to_vec();
    let all = [
        ("it works", Some(packed), &["SHA256SUMS", "Nova.exe.gz"][..]),
        ("there is none", None, &["SHA256SUMS", "Nova.exe.gz", "Nova.exe"]),
        ("half of it", Some(half), &["SHA256SUMS", "Nova.exe.gz", "Nova.exe"]),
        ("it is none", Some(b"nonsense".to_vec()), &["SHA256SUMS", "Nova.exe.gz", "Nova.exe"]),
        ("another program", Some(pack(b"another")), &["SHA256SUMS", "Nova.exe.gz", "Nova.exe"]),
    ];
    std::thread::scope(|s| {
        for (why, packed, wants) in all {
            let mut files = vec![("SHA256SUMS", sums.clone()), ("Nova.exe", program.clone())];
            files.extend(packed.map(|it| ("Nova.exe.gz", it)));
            s.spawn(move || {
                let (asked, came) = installs(files);
                assert_eq!((asked, came), (wants.iter().map(|it| (*it).to_owned()).collect(), Ok(())), "{why}");
            });
        }
        // What was not published is not started, whichever way it came.
        let files =
            vec![("SHA256SUMS", sums.clone()), ("Nova.exe", b"other".to_vec()), ("Nova.exe.gz", pack(b"other"))];
        s.spawn(move || {
            // It breaks its lines where the screen would end.
            let plain = |it: &str| it.split_whitespace().collect::<String>();
            let why = installs(files).1.unwrap_err();
            assert!(
                plain(&why)
                    .contains(&plain("The downloaded file does not match the published one. Nothing was installed.")),
                "{why}"
            );
        });
    });
}
