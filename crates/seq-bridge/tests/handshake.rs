//! Exercise the real listening socket. No rejected connection may start the shell.
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::{client, client::IntoClientRequest, Error};

#[test]
fn bridge_rejects_unauthenticated_and_browser_connections() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let app = root.join("app");
    std::fs::create_dir(&app).unwrap();
    let db = sequence_core::Store::open(app.join("sequence.db")).unwrap();
    let thread = db.create_thread("Session", "codex", None).unwrap();
    let row = db
        .queue_add_as(thread, "Review", Some("live-session:one"))
        .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seq-bridge"));
    sequence_core::process::hide_console(&mut cmd);
    let mut child = cmd
        .env("SEQUENCE_DEBUG_PROFILE", root)
        .env("SEQUENCE_DATA", root.join("data"))
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("PATH", root)
        .env("SEQUENCE_ID_URL", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    let nonce = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    writeln!(child.stdin.as_mut().unwrap(), "{nonce}").unwrap();
    let mut endpoint = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut endpoint)
        .unwrap();
    let port = endpoint.trim().parse::<u16>().unwrap();
    assert_ne!(port, 0);
    for browser in [false, true] {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut request = format!("ws://127.0.0.1:{port}/")
            .into_client_request()
            .unwrap();
        if browser {
            request
                .headers_mut()
                .insert("origin", "null".parse().unwrap());
            request
                .headers_mut()
                .insert("authorization", format!("Bearer {nonce}").parse().unwrap());
        }
        assert!(
            matches!(client(request,stream),Err(tokio_tungstenite::tungstenite::HandshakeError::Failure(Error::Http(ref r))) if r.status().as_u16()==403)
        );
    }
    // The store opens during the handshake. Only the authenticated shell may clear the last session's prompts.
    let until = Instant::now() + Duration::from_secs(5);
    while !app.join("instance.lock").exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.join("instance.lock").exists());
    let prompt_after = |seconds| {
        let until = Instant::now() + Duration::from_secs(seconds);
        while db.prompt_who(row.id).unwrap().is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        db.prompt_who(row.id).unwrap()
    };
    let before = prompt_after(1);
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let mut request = format!("ws://127.0.0.1:{port}/")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {nonce}").parse().unwrap());
    let (_socket, _) = client(request, stream).unwrap();
    let after = prompt_after(5);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(
        before.as_deref(),
        Some("live-session:one"),
        "shell ran before authentication"
    );
    assert_eq!(after, None);
}
