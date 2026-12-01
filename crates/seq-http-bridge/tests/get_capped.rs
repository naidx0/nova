//! `get_capped` reads a whole body under its cap and refuses one over it, rather than cutting it (the ACP registry is
//! read this way). A loopback server of the test's own.
use seq_http_bridge::get_capped;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn serve(body: Vec<u8>, status: &'static str) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes()).await;
            let _ = s.write_all(&body).await;
        }
    });
    format!("http://{addr}/registry.json")
}

#[tokio::test]
async fn a_body_under_the_cap_is_read_whole_and_one_over_it_is_refused() {
    let url = serve(vec![b'x'; 1000], "200 OK").await;
    assert_eq!(
        get_capped(&url, 1000, Duration::from_secs(10))
            .await
            .unwrap()
            .len(),
        1000
    );
    let e = get_capped(&url, 999, Duration::from_secs(10))
        .await
        .unwrap_err();
    assert!(e.contains("more than 999 bytes"), "{e}");
    let missing = serve(vec![], "404 Not Found").await;
    let e = get_capped(&missing, 10, Duration::from_secs(10))
        .await
        .unwrap_err();
    assert!(e.contains("404"), "{e}");
    let e = get_capped(
        "http://example.com/registry.json",
        10,
        Duration::from_secs(10),
    )
    .await
    .unwrap_err();
    assert!(
        e.contains("https://"),
        "plain http leaves this computer only as https: {e}"
    );
}
