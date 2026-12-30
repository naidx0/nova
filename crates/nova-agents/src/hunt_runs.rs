use super::*;
use std::time::Instant;

/// One look at all that runs, as the engine takes it each two seconds while an agent's program or a shell is there.
#[test]
#[ignore]
fn hunt_runs() {
    let mut all = vec![];
    for more in [0, 200, 400] {
        for _ in 0..more {
            all.push(std::process::Command::new("sleep").arg("60").spawn().unwrap());
        }
        let mut took: Vec<f64> = (0..15)
            .map(|_| {
                let began = Instant::now();
                std::hint::black_box(all_in(&Look::now()));
                began.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        took.sort_by(f64::total_cmp);
        println!("| a look at {} processes | {:.2} ms | {:.2} to {:.2} |", system::procs().len(), took[7], took[0], took[14]);
    }
    for mut it in all {
        it.kill().unwrap();
        it.wait().unwrap();
    }
}
