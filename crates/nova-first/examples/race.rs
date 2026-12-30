//! Who wins on a busy computer, without a window: `race [--asks] [seconds]`. One thread makes 120 pictures a second of
//! 3 ms each. A second program, started as the window starts its engine, sends a word every 10 ms, and a thread here
//! hears it. `--asks`: they say what they are, as Nova does. What keeps the computer busy is started beside it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PICTURE: f64 = 1000.0 / 120.0;
const COSTS: Duration = Duration::from_millis(3);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_micros() as u64
}

fn spin(time: Duration) {
    // What it does and not how long it takes, so that a thread that waits for a core falls behind.
    let steps = time.as_micros() as u64 * 400;
    std::hint::black_box((0..steps).fold(1u64, |a, i| std::hint::black_box(a.rotate_left(5) ^ i)));
}

fn told(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    let at = |part: f64| all.get((all.len() as f64 * part) as usize).copied().unwrap_or_default();
    format!("{:.1} / {:.1} / {:.1} / {:.1}", at(0.5), at(0.95), at(0.99), all.last().copied().unwrap_or_default())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let asks = args.iter().any(|a| a == "--asks");
    if args.iter().any(|a| a == "--engine") {
        let sends = std::thread::spawn(move || {
            if asks {
                nova_first::brings();
            }
            let mut out = std::io::stdout();
            while out.write_all(&now().to_le_bytes()).and_then(|()| out.flush()).is_ok() {
                std::thread::sleep(Duration::from_millis(10));
                spin(Duration::from_micros(300));
            }
        });
        _ = sends.join();
        return;
    }
    let seconds: f64 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(8.0);
    let me = std::env::current_exe().expect("a program has a file");
    let mut engine = Command::new(me);
    engine.arg("--engine").args(asks.then_some("--asks")).stdout(Stdio::piped());
    let mut engine = engine.spawn().expect("it starts again");
    let mut words = engine.stdout.take().expect("a pipe");
    let hears = std::thread::spawn(move || {
        if asks {
            nova_first::brings();
        }
        let (mut late, mut word) = (vec![], [0; 8]);
        while words.read_exact(&mut word).is_ok() {
            late.push(now().saturating_sub(u64::from_le_bytes(word)) as f64 / 1000.0);
        }
        late
    });
    let (began, mut costs, mut missed, mut row, mut most) = (Instant::now(), vec![], 0u32, 0u32, 0u32);
    if asks {
        nova_first::draws();
    }
    let _work = asks.then(nova_first::at_work);
    let all = (seconds * 1000.0 / PICTURE) as u32;
    for i in 1..=all {
        let due = began + Duration::from_secs_f64(f64::from(i) * PICTURE / 1000.0);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        spin(COSTS);
        let took = due.elapsed().as_secs_f64() * 1000.0;
        costs.push(took);
        let miss = took > PICTURE;
        missed += u32::from(miss);
        row = if miss { row + 1 } else { 0 };
        most = most.max(row);
    }
    _ = engine.kill();
    _ = engine.wait();
    let words = hears.join().unwrap_or_default();
    println!("ms: usual / 95 of 100 / 99 of 100 / slowest");
    println!(
        "pictures {all}, missed {:.2} %, {most} at a time, {}",
        100.0 * f64::from(missed) / f64::from(all),
        told(costs)
    );
    println!("words {}, late {}", words.len(), told(words));
}
