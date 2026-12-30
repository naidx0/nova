//! A slow line between a client and a server on this computer: `line <listen> <to> <Mbit/s> <round trip ms> <loss %> [cut]`.
//! It keeps the client waiting as TCP would: one round trip to open, a window of ten segments that doubles, one queue of
//! 200 ms that all connections share, and a lost segment that costs a round trip and three tenths of the window.
//! `cut`: the connection that brings the byte of this number is broken off there, once.
//! A model and not the system's own TCP. Prints `{"connections":..,"down":..,"up":..,"queue_ms":..}` when stdin ends.
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::{sleep, spawn},
    time::{Duration, Instant},
};

const MSS: usize = 1448;
const QUEUE: f64 = 0.2;

struct Line {
    rate: f64,
    trip: f64,
    loss: f64,
    free: Mutex<Instant>,
    chance: AtomicU64,
    connections: AtomicU64,
    down: AtomicU64,
    up: AtomicU64,
    cut: u64,
    was_cut: AtomicBool,
}

impl Line {
    fn lost(&self) -> bool {
        // SplitMix64: the same row of chances each time for the same number of connections.
        let mut z = self.chance.fetch_add(0x9E37_79B9_7F4A_7C15, Relaxed);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) as f64 / u64::MAX as f64) < self.loss
    }
}

fn until(at: Instant) {
    let now = Instant::now();
    if at > now {
        sleep(at - now);
    }
}

fn s(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

fn one(line: Arc<Line>, client: TcpStream, to: String) {
    line.connections.fetch_add(1, Relaxed);
    let opened = Instant::now() + s(line.trip);
    let server = TcpStream::connect(to).unwrap();
    for it in [&client, &server] {
        it.set_nodelay(true).unwrap();
    }
    let (mut from, mut into) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    let l = line.clone();
    spawn(move || {
        let (send, receive) = mpsc::sync_channel::<(Instant, Vec<u8>)>(1024);
        spawn(move || {
            for (at, bytes) in receive {
                until(at);
                if into.write_all(&bytes).is_err() {
                    return;
                }
            }
            let _ = into.shutdown(Shutdown::Write);
        });
        let mut some = vec![0; 16 << 10];
        while let Ok(n @ 1..) = from.read(&mut some) {
            l.up.fetch_add(n as u64, Relaxed);
            if send.send((Instant::now().max(opened) + s(l.trip / 2.), some[..n].to_vec())).is_err() {
                return;
            }
        }
    });
    let (send, receive) = mpsc::sync_channel::<(Instant, Vec<u8>)>(8192);
    let mut client_ = client.try_clone().unwrap();
    let gone = Arc::new(AtomicBool::new(false));
    let (l, g) = (line.clone(), gone.clone());
    let writer = spawn(move || {
        for (at, bytes) in receive {
            until(at);
            let before = l.down.fetch_add(bytes.len() as u64, Relaxed);
            let cuts = l.cut > 0 && before + bytes.len() as u64 >= l.cut && !l.was_cut.swap(true, Relaxed);
            if cuts || client_.write_all(&bytes).is_err() {
                g.store(true, Relaxed);
                break;
            }
        }
        let _ = client_.shutdown(Shutdown::Both);
    });
    let mut server = server;
    let (mut window, mut limit) = (10. * MSS as f64, f64::MAX);
    let mut away: VecDeque<(Instant, usize)> = VecDeque::new();
    let (mut inflight, mut last, mut shrank) = (0, Instant::now(), Instant::now() - Duration::from_secs(9));
    let mut some = vec![0; 45 * MSS];
    'all: while let Ok(came @ 1..) = server.read(&mut some) {
        for segment in some[..came].chunks(MSS) {
            let n = segment.len();
            loop {
                let now = Instant::now();
                while away.front().is_some_and(|it| it.0 <= now) {
                    let (_, bytes) = away.pop_front().unwrap();
                    inflight -= bytes;
                    window += if window < limit { bytes as f64 } else { (MSS * bytes) as f64 / window };
                    window = window.min(4e6);
                }
                if inflight == 0 || (inflight + n) as f64 <= window {
                    break;
                }
                until(away[0].0);
            }
            let now = Instant::now();
            let (sent, full) = {
                let mut free = line.free.lock().unwrap();
                let full = free.saturating_duration_since(now) > s(QUEUE);
                *free = (*free).max(now) + s(n as f64 * 8. / line.rate);
                (*free, full)
            };
            let lost = line.lost();
            if (lost || full) && now - shrank > s(line.trip) {
                window = (window * 0.7).max(2. * MSS as f64);
                limit = window;
                shrank = now;
            }
            last = last.max(sent + s(line.trip / 2.) + if lost { s(line.trip) } else { Duration::ZERO });
            away.push_back((sent + s(line.trip), n));
            inflight += n;
            if gone.load(Relaxed) || send.send((last, segment.to_vec())).is_err() {
                break 'all;
            }
        }
    }
    drop(send);
    let _ = writer.join();
    let _ = server.shutdown(Shutdown::Both);
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| words.get(i).map_or(0., |it| it.parse::<f64>().unwrap());
    let seed = std::env::var("SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(1);
    let line = Arc::new(Line {
        rate: n(2) * 1e6,
        trip: n(3) / 1e3,
        loss: n(4) / 100.,
        cut: n(5) as u64,
        free: Mutex::new(Instant::now()),
        chance: AtomicU64::new(seed),
        connections: 0.into(),
        down: 0.into(),
        up: 0.into(),
        was_cut: false.into(),
    });
    // What anything else on this line would have to wait for, looked at 100 times a second.
    let waits = Arc::new(Mutex::new((0., 0u64)));
    let (l, w) = (line.clone(), waits.clone());
    spawn(move || {
        loop {
            sleep(Duration::from_millis(10));
            let queue = l.free.lock().unwrap().saturating_duration_since(Instant::now()).as_secs_f64();
            let mut w = w.lock().unwrap();
            *w = (w.0 + queue, w.1 + 1);
        }
    });
    let door = TcpListener::bind(&words[0]).unwrap();
    let (l, to) = (line.clone(), words[1].clone());
    spawn(move || {
        for client in door.incoming().flatten() {
            let (l, to) = (l.clone(), to.clone());
            spawn(move || one(l, client, to));
        }
    });
    let _ = std::io::stdin().read(&mut [0]);
    let w = waits.lock().unwrap();
    println!(
        r#"{{"connections":{},"down":{},"up":{},"queue_ms":{:.1}}}"#,
        line.connections.load(Relaxed),
        line.down.load(Relaxed),
        line.up.load(Relaxed),
        w.0 / w.1 as f64 * 1e3
    );
}
