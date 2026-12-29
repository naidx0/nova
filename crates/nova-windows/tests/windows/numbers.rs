//! What it costs. Run by hand, see docs/proof/window-lent.md: other work on the computer changes the numbers.

use std::time::{Duration, Instant};

use nova_windows::Want;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use crate::world::{Specimen, World, hidden};

pub fn middle(mut all: Vec<f64>) -> (f64, f64) {
    all.sort_by(f64::total_cmp);
    (all[all.len() / 2], all[all.len() - 1])
}

#[test]
#[ignore = "a measurement"]
fn how_long_a_look_and_a_picture_take() {
    if !hidden("numbers::how_long_a_look_and_a_picture_take") {
        return;
    }
    let w = World::new();
    for (name, more) in [("small", &["--rows", "10"][..]), ("large", &["--rows", "20000", "--size", "1800,1000"][..])] {
        let it = Specimen::new("old", more);
        let id = w.windows.lend(it.id()).unwrap();
        let time = |want: &Want| {
            let times = (0..10).map(|_| {
                let from = Instant::now();
                let answer = w.ask(id, want.clone(), Duration::from_secs(20)).recv().expect("an answer");
                assert_eq!(answer.end, nova_windows::End::Done, "{}", answer.text);
                from.elapsed().as_secs_f64() * 1000.0
            });
            middle(times.collect())
        };
        for (what, want) in [
            ("a look at what is in sight", Want::Look { all: false }),
            ("a look at everything", Want::Look { all: true }),
            ("a picture", Want::Run { program: "picture()".into() }),
            ("a press", Want::Run { program: "press('Save')".into() }),
        ] {
            let (usual, slowest) = time(&want);
            println!("{name}: {what} {usual:.0} ms, slowest of 10 {slowest:.0} ms");
        }
        w.windows.end(id);
    }
}

#[test]
#[ignore = "a measurement"]
fn what_the_pointer_costs_in_an_old_window() {
    if hidden("numbers::what_the_pointer_costs_in_an_old_window") {
        costs(&Specimen::new("old", &[]));
    }
}

#[test]
#[ignore = "a measurement"]
fn what_the_pointer_costs_in_a_modern_window() {
    if hidden("numbers::what_the_pointer_costs_in_a_modern_window") {
        costs(&Specimen::modern("wpf"));
    }
}

/// The same twenty steps with the pointer and without, by turns.
fn costs(it: &Specimen) {
    let program = "for (let n = 0; n < 4; n++) { type('Name', 'Grace Hopper ' + n); choose('Country', n % 2 ? \
                   'Norway' : 'Austria'); press('Remember me'); press('Save'); waitFor('Saved') }";
    let w = World::new();
    let id = w.windows.lend(it.id()).unwrap();
    w.look(id);
    let mut took = [vec![], vec![]];
    for n in 0..10 {
        w.windows.still(n % 2 == 1);
        let from = Instant::now();
        w.does(id, program);
        took[n % 2].push(from.elapsed().as_secs_f64() * 1000.0);
    }
    // The quickest of each: what else this computer does only ever makes them longer.
    let [with, without] = took.map(|all| all.into_iter().fold(f64::MAX, f64::min));
    let more = (with / without - 1.0) * 100.0;
    println!("twenty steps take {without:.0} ms, with the pointer {with:.0} ms: {more:.1} % longer");
    assert!(more <= 15.0, "too slow");
}

/// Seconds of the processor that this program has used until now.
fn used() -> f64 {
    let [mut born, mut died, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: writes four times.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut born, &mut died, &mut kernel, &mut user) }.expect("times");
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64;
    (ticks(kernel) + ticks(user)) / 1e7
}

#[test]
#[ignore = "a measurement"]
fn what_it_costs_at_rest() {
    if !hidden("numbers::what_it_costs_at_rest") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let rest = |what: &str| {
        let from = used();
        std::thread::sleep(Duration::from_secs(10));
        println!("{what}: {:.1} ms of the processor in 10 s", (used() - from) * 1000.0);
    };
    rest("nothing is lent");
    let id = w.windows.lend(it.id()).unwrap();
    rest("a window is lent and nobody works in it");
    let answer = w.start(id, "look(); pause(12)");
    rest("an agent has it, with frame and watch, and waits");
    w.windows.take(id);
    drop(answer);
}
