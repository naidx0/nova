//! Exercise the real listening socket. No rejected connection may start the shell.
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{client, client::IntoClientRequest, Error};

#[test]
fn bridge_rejects_unauthenticated_and_browser_connections() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seq-bridge"));
    sequence_core::process::hide_console(&mut cmd);
    let mut child = cmd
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
    child.kill().unwrap();
    child.wait().unwrap();
}
