use seq_http_bridge::relay::HttpsRelay;
use sequence_core::memberrelay::{serve, RelayHttp};
use std::net::TcpListener;

#[test]
fn it_posts_and_collects_over_loopback_and_refuses_plain_http_elsewhere() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || serve(l));
    let h = HttpsRelay::new().unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let path = "/box/abcdefghijklmnop12";
    assert_eq!(h.call(&base, "POST", path, "{\"a\":1}").unwrap().0, 204);
    assert_eq!(
        h.call(&base, "GET", path, "").unwrap(),
        (200, "[{\"a\":1}]".into())
    );
    assert_eq!(h.call(&base, "GET", path, "").unwrap(), (200, "[]".into()));
    let e = h.call("http://relay.example", "GET", path, "").unwrap_err();
    assert!(e.contains("https"), "{e}");
    // Called from inside an async task, as the app does.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async { assert_eq!(h.call(&base, "GET", path, "").unwrap().0, 200) });
}
