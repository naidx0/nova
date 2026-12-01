//! `seq-relay [--listen ADDR] [--max-rooms N] [--max-peers N]`
//!
//! Listens on 127.0.0.1:7878 by default: expose it on purpose, behind a TLS proxy (Caddy, nginx) that terminates
//! wss:// (a Caddyfile is two lines: `relay.example.com {` / `reverse_proxy 127.0.0.1:7878` / `}`; see
//! docs/PEER-CHATS-PLAN.md). Clients speak only wss:// to a relay on another machine. It stores nothing and logs
//! only its listening address and errors.
use seq_relay::{serve, Config};

fn usage() -> ! {
    eprintln!("usage: seq-relay [--listen 127.0.0.1:7878] [--max-rooms 1024] [--max-peers 64]");
    std::process::exit(2)
}

fn main() {
    let mut listen = "127.0.0.1:7878".to_string();
    let mut cfg = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--listen" => listen = val(),
            "--max-rooms" => cfg.max_rooms = val().parse().unwrap_or_else(|_| usage()),
            "--max-peers" => cfg.max_peers_per_room = val().parse().unwrap_or_else(|_| usage()),
            _ => usage(),
        }
    }
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("seq-relay: {e}");
            std::process::exit(1)
        }
    };
    let res: std::io::Result<()> = rt.block_on(async {
        let l = tokio::net::TcpListener::bind(&listen).await?;
        eprintln!("seq-relay listening on ws://{}", l.local_addr()?);
        serve(l, cfg).await
    });
    if let Err(e) = res {
        eprintln!("seq-relay: {e}");
        std::process::exit(1)
    }
}
