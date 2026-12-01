//! A connection that never finishes the WebSocket upgrade must not keep its connection slot: one silent client
//! could otherwise fill `max_connections` and turn every real machine away. Loopback only.
use futures_util::StreamExt;
use seq_relay::{serve, Config};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

#[test]
fn a_silent_connection_gives_its_slot_back() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let cfg = Config {
            max_connections: 1,
            handshake_timeout: Duration::from_millis(50),
            ..Config::default()
        };
        tokio::spawn(async move {
            let _ = serve(l, cfg).await;
        });
        // One client opens a socket and says nothing: it holds the only slot.
        let _idle = tokio::net::TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        // After the timeout a real client gets in and is challenged.
        let url = format!("ws://{addr}");
        let got = tokio::time::timeout(Duration::from_secs(5), async {
            let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.ok()?;
            match ws.next().await? {
                Ok(Message::Text(t)) => Some(t.to_string()),
                _ => None,
            }
        })
        .await;
        let first = got.expect("the relay answered nobody while one connection sat silent");
        assert!(first.is_some_and(|t| t.contains("challenge")));
    });
}
