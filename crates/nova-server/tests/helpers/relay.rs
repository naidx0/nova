//! A relay of its own for a try, so that nothing of it goes over one of the world: `pretend-relay <port>`.

#[cfg(target_os = "linux")]
#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let port: u16 = std::env::args().nth(1).ok_or("pretend-relay <port>")?.parse()?;
    let mut settings = ServerConfig::default();
    settings.relay = Some(RelayConfig::new((std::net::Ipv4Addr::UNSPECIFIED, port)));
    let relay = Server::spawn(settings).await?;
    println!("{}", relay.http_addr().ok_or("no listener")?);
    std::future::pending().await
}

#[cfg(not(target_os = "linux"))]
fn main() {}
