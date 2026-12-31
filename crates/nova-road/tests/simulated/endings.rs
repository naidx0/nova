//! A line is brought to its end in every order: while a greeting is on its way, while something is sent, while the other end
//! gives up its last path, a close in a close. Whatever happens to a line, the program that has it goes on.
//!
//! The network library holds a lock while it works. When it fails there, the next line that is put away fails in a destructor,
//! and that ends the whole program: https://github.com/n0-computer/noq/issues/807, 904 and 957.
use super::{
    net::{ALPN, Net},
    play::clear,
};
use iroh::{
    Endpoint, EndpointAddr, SecretKey,
    endpoint::{ConnectOptions, Connection},
};
use std::{
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tokio::{
    task::JoinSet,
    time::{sleep, timeout},
};

/// SplitMix64, as in `net.rs`: the same seed is the same storm.
struct Dice(u64);
impl Dice {
    fn to(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// So many times something failed inside, on any thread. A task that fails takes only itself down, so nobody else sees it.
static FAILED: AtomicUsize = AtomicUsize::new(0);

fn listens() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |it| {
        FAILED.fetch_add(1, Ordering::SeqCst);
        before(it);
    }));
}

async fn end(net: &Net, at: u8, asks_often: bool) -> Endpoint {
    let key = SecretKey::generate();
    let limits = nova_road::limits();
    let limits = if asks_often { limits.ack_frequency_config(Some(Default::default())) } else { limits };
    let builder = net.builder(at, key.public()).secret_key(key).alpns(vec![ALPN.to_vec()]);
    builder.transport_config(limits.build()).bind().await.expect("private endpoint")
}

/// Says a little and lets go of the line in one of the orders in which a program can.
async fn uses(line: Connection, mut dice: Dice) {
    let long = Duration::from_millis(dice.to(20_000));
    let talk = async {
        let (mut to, mut from) = if dice.to(2) == 0 { line.open_bi().await } else { line.accept_bi().await }.ok()?;
        for _ in 0..dice.to(6) {
            to.write_all(&vec![7; 1 + dice.to(9000) as usize]).await.ok()?;
            let _ = line.send_datagram(Default::default());
            sleep(Duration::from_millis(dice.to(400))).await;
        }
        let mut some = [0; 2000];
        let _ = timeout(Duration::from_millis(dice.to(3000)), from.read(&mut some)).await;
        Some((to, from))
    };
    let streams = timeout(long, talk).await.ok().flatten();
    match dice.to(5) {
        0 => drop((streams, line)),
        1 => drop((line, streams)),
        2 => {
            line.close(0u32.into(), b"");
            line.close(1u32.into(), b"again");
            drop(streams);
        }
        3 => {
            let other = line.clone();
            tokio::join!(async { line.close(0u32.into(), b"") }, async {
                other.closed().await;
                drop(streams);
            });
        }
        // It is held until the net has let go of it.
        _ => {
            let _ = timeout(Duration::from_secs(40), line.closed()).await;
        }
    }
}

/// Days on which lines begin and end while the net changes under them.
async fn storm(seed: u64, rounds: u64, asks_often: bool) -> usize {
    let mut dice = Dice(seed);
    let net = Net::new(seed, clear());
    let (host, window) = (end(&net, 0, asks_often).await, end(&net, 1, asks_often).await);
    let id = host.id();
    let accepts = {
        let (host, mut dice) = (host.clone(), Dice(seed ^ 0x51));
        tokio::spawn(async move {
            let mut lines = JoinSet::new();
            while let Some(it) = host.accept().await {
                let dice = Dice(dice.to(u64::MAX));
                lines.spawn(async move {
                    if let Ok(line) = it.await {
                        uses(line, dice).await;
                    }
                });
                while lines.try_join_next().is_some() {}
            }
        })
    };
    let mut met = 0;
    for _ in 0..rounds {
        net.weather(5 + dice.to(120), [0, 0, 10, 30, 50][dice.to(5) as usize]);
        let mut calls = JoinSet::new();
        for _ in 0..1 + dice.to(3) {
            let (window, wait, dice) = (window.clone(), dice.to(1500), Dice(dice.to(u64::MAX)));
            calls.spawn(async move {
                sleep(Duration::from_millis(wait)).await;
                let config = nova_road::limits().default_path_keep_alive_interval(Duration::from_millis(4700));
                let config = if asks_often { config.ack_frequency_config(Some(Default::default())) } else { config };
                let options = ConnectOptions::new().with_transport_config(config.build());
                let line =
                    async { window.connect_with_opts(EndpointAddr::new(id), ALPN, options).await.ok()?.await.ok() };
                let Ok(Some(line)) = timeout(Duration::from_secs(20), line).await else { return 0 };
                uses(line, dice).await;
                1
            });
        }
        for _ in 0..dice.to(5) {
            sleep(Duration::from_millis([dice.to(300), dice.to(2500), dice.to(20_000)][dice.to(3) as usize])).await;
            match dice.to(6) {
                0 | 1 => net.move_node(0),
                2 => net.move_node(1),
                3 => net.stop_sending(dice.to(2) as u8),
                4 => net.cut(),
                _ => net.restore(),
            }
        }
        sleep(Duration::from_millis(dice.to(20_000))).await;
        net.restore();
        while let Some(it) = calls.join_next().await {
            met += it.unwrap_or(0);
        }
    }
    accepts.abort();
    tokio::join!(host.close(), window.close());
    met
}

async fn holds(seed: u64) {
    listens();
    // Each seed is a net of its own, so that a round that went wrong is found again quickly.
    let mut met = 0;
    for nth in 0..25 {
        met += storm(seed * 1000 + nth, 20, false).await;
        assert_eq!(FAILED.load(Ordering::SeqCst), 0, "the network library failed with the seed {}", seed * 1000 + nth);
    }
    eprintln!("COUNT {met} lines came about and ended");
    assert!(met > 300, "only {met} lines came about, so little was tried");
}

macro_rules! storms {
    ($($name:ident: $seed:expr;)*) => {$(
        #[tokio::test(start_paused = true)]
        async fn $name() {
            holds($seed).await;
        }
    )*};
}
storms! {
    a_line_that_ends_never_ends_the_program_1: 1;
    a_line_that_ends_never_ends_the_program_2: 2;
    a_line_that_ends_never_ends_the_program_3: 3;
    a_line_that_ends_never_ends_the_program_4: 4;
    a_line_that_ends_never_ends_the_program_5: 5;
    a_line_that_ends_never_ends_the_program_6: 6;
}

/// The same storm with the setting that ended the engine on 30 December. It ends this program, so another test starts it.
#[tokio::test(start_paused = true)]
#[ignore = "ends the program that runs it"]
async fn a_line_that_asks_often() {
    listens();
    for seed in 0..100 {
        storm(seed, 20, true).await;
        if FAILED.load(Ordering::SeqCst) > 0 {
            std::process::exit(77);
        }
    }
}

#[test]
fn the_storm_finds_what_ended_the_engine() {
    let me = std::env::current_exe().expect("this program");
    let name = "endings::a_line_that_asks_often";
    let it = Command::new(me).args(["--exact", name, "--ignored", "--nocapture"]).output().expect("it starts");
    let said = String::from_utf8_lossy(&it.stderr);
    assert!(!it.status.success(), "the storm goes past what it is there for");
    assert!(said.contains("noq-proto"), "it ended for another reason: {said}");
}
