//! The direct address keeps answering small packets for ten minutes. Only the relay can carry a reply.
use super::*;
use crate::net::{Day, Router, SLOTS};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use std::net::Ipv4Addr;
use tokio::time::{Instant, advance, pause, resume};

async fn at(net: &Net, port: u8, relays: RelayMode) -> Device {
    let who = Identity::open(Memory::new()).expect("temporary device");
    let builder = net.builder(port, who.id());
    let device = who.bind(builder, relays).await.expect("two routes");
    timeout(Duration::from_secs(8), device.wait_online()).await.expect("private relay");
    device
}

// The test relay runs on this machine. Give it a longer trip than the direct route,
// otherwise the loopback handshake can finish before the first simulated packet arrives.
async fn slower(address: std::net::SocketAddr) -> (std::net::SocketAddr, tokio::task::JoinSet<()>) {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };
    let listen = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.expect("relay leg");
    let edge = listen.local_addr().expect("port");
    let mut job = tokio::task::JoinSet::new();
    job.spawn(async move {
        let mut pipes = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                Some(_)=pipes.join_next(), if !pipes.is_empty()=>{},
                Ok((mut from,_))=listen.accept(), if pipes.len()<8=>{
                    pipes.spawn(async move{
                        let Ok(mut to)=TcpStream::connect(address).await else{return};
                        let (mut a,mut b)=from.split();
                        let (mut c,mut d)=to.split();
                        let delay=async {
                            let mut bytes=[0;8192];
                            while let Ok(n @ 1..)=a.read(&mut bytes).await{
                                sleep(Duration::from_millis(10)).await;
                                if d.write_all(&bytes[..n]).await.is_err(){break;}
                            }
                        };
                        tokio::select! {
                            ()=delay=>{},
                            _=tokio::io::copy(&mut c,&mut b)=>{}
                        }
                    });
                }
            }
        }
    });
    (edge, job)
}

/// A line of this computer to itself. What was written into any socket here before has arrived when a letter is through.
struct Through(std::net::TcpStream, std::net::TcpStream);

impl Through {
    fn new() -> Self {
        let listen = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a socket");
        let goes = std::net::TcpStream::connect(listen.local_addr().expect("port")).expect("a line");
        goes.set_nodelay(true).expect("at once");
        Self(goes, listen.accept().expect("its other end").0)
    }

    fn wait(&mut self) {
        use std::io::{Read, Write};
        self.0.write_all(b"?").expect("a letter goes");
        self.1.read_exact(&mut [0]).expect("and comes");
    }
}

async fn bridge(blocked: u8) {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.expect("private relay");
    let address = relay.http_addr().expect("listener");
    let (address, _leg) = slower(address).await;
    let url: iroh::RelayUrl = format!("http://{address}").parse().expect("local URL");
    let mode = RelayMode::Custom(url.into());
    let net = Net::new(55, Day { router: [Router::Open; 2], delay: 1, ..clear() });
    let (server, client) = tokio::join!(at(&net, 0, mode.clone()), at(&net, 1, mode));
    let host = Host::serve(server, "shared");
    let mut reader = Window::new(host.pair(&client).await, Saved::new(), 73);
    reader.until(|w| w.agents && w.listed && w.here()).await.expect("list");
    let thread = reader.desk.new_tab(Strip::Agent);
    reader.say(thread, "say ready").expect("ask");
    reader.until(|w| w.has(thread, "ready")).await.expect("first reply");
    let route = || client.path(host.device.id()).expect("path").map(|p| p.relay);
    eprintln!("before blocking, {} simulated bytes, selected relay {:?}", net.count().bytes, route());
    timeout(Duration::from_secs(5), async {
        while route() != Some(false) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("must start on the direct path");
    let before = net.count();
    net.stop_large(blocked);
    // Drive QUIC timers while the relay uses actual sockets. Let the OS finish each read before moving again.
    pause();
    let start = Instant::now();
    let real = std::time::Instant::now();
    let mut through = Through::new();
    let mut moved = None;
    let mut first = None;
    let mut away = None;
    let mut absent = Duration::ZERO;
    let mut seen = 0;
    let script = "say this turn must arrive over the other route exactly once";
    reader.say(thread, script).expect("act while blocked");
    for _ in 0..6000 {
        advance(Duration::from_millis(100)).await;
        // The relay is reached by real sockets, and they take real time: as much as this computer has for them just now. A
        // millisecond for each step was mostly enough, and in a slow moment the line was silent for ten of these seconds.
        for _ in 0..5 {
            through.wait();
            tokio::task::yield_now().await;
        }
        loop {
            tokio::select! {
                biased;
                result=reader.step()=>{result.expect("ordered updates");seen+=1;}
                ()=std::future::ready(())=>break,
            }
        }
        if !reader.here() {
            away.get_or_insert_with(Instant::now);
        } else if let Some(at) = away.take() {
            absent += at.elapsed();
        }
        if route() == Some(true) {
            moved.get_or_insert_with(|| start.elapsed());
        }
        if reader.has(thread, &script[4..]) {
            first.get_or_insert_with(|| start.elapsed());
        }
    }
    resume();
    let count = net.count();
    eprintln!(
        "direction {blocked}, direct large lost {}, small passed {}, relay {moved:?}, first reply {first:?}, away {absent:?}, disconnects {}, updates {seen}, really {:?}",
        count.large,
        count.small,
        reader.byes,
        real.elapsed()
    );
    assert!(count.bytes > before.bytes && count.small > 0 && count.large > 0);
    assert!(count.peak <= SLOTS && !count.readable);
    assert!(moved.is_some() && first.is_some() && away.is_none() && reader.here());
    assert_eq!(
        reader.view(thread),
        [(true, "say ready".into()), (false, "ready".into()), (true, script.into()), (false, script[4..].into())]
    );
    assert_eq!(host.log().lines().filter(|line| *line == format!("say {script}")).count(), 1);
    net.resume_large();
    reader.say(thread, "say home").expect("after");
    reader.until(|w| w.has(thread, "home")).await.expect("last reply");
    drop(reader);
    client.close().await;
    host.end().await;
    relay.shutdown().await.expect("stop test relay");
}

#[tokio::test]
async fn a_ten_minute_gap_only_toward_the_host() {
    bridge(1).await;
}

#[tokio::test]
async fn a_ten_minute_gap_only_toward_the_window() {
    bridge(0).await;
}
