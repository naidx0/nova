//! What a reader of numbers one can change tried, who did not build them (#743).

use nova_model::parts::Back;
use nova_model::sums::{Kind, Sums};

/// Whatever is sent is heard as the same numbers again, for each number that can be shown there.
#[test]
fn what_is_sent_is_heard_as_the_same_number() {
    let mut bad = vec![];
    for (unit, to) in [("", 5), ("", 900), ("", 5_000), ("€", 20_000), (" kg", 3_000)] {
        for (by, behind) in [("1", 0), ("0.5", 1), ("0.25", 2), ("0.125", 3), ("0.001", 3)] {
            let of = |it: &str| if unit == "€" { format!("€{it}") } else { format!("{it}{unit}") };
            let text = format!("w | {} to {} by {by}, *{}", of("0"), of(&to.to_string()), of("2"));
            for is in [0.125, 0.5, 1.0, 1.125, 1.25, 2.375, 4.875, 100.5, 999.875, 1000.125, 1234.5, 2999.0] {
                let is = (is * 10_f64.powi(behind)).round() / 10_f64.powi(behind);
                if is > f64::from(to) {
                    continue;
                }
                let mut sums = Sums::default();
                sums.read(0, Kind::Numbers, &text, true).unwrap();
                let words = sums.back(&sums.reckon(|_| Some(is))).says();
                let heard = Back::read(&words).and_then(|it| sums.hears(&it));
                if heard != Some(vec![(0, is)]) {
                    bad.push(format!("{text}: {is} goes as {words:?} and is heard as {heard:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of them: {bad:#?}", bad.len());
}

/// 45 parts with 40 numbers each that one can change, and a chart that hangs on them.
fn wide(rows: usize, names: usize) -> (String, String) {
    let part = |p: usize| (0..40).map(|n| format!("f{} | 1 to 9, *5\n", p * 40 + n)).collect::<String>();
    let text = (0..45).map(|p| format!("```numbers\n{}```\n", part(p))).collect();
    let rule =
        |at: usize| (0..names).map(|k| format!("f{}", 1000 + (at * 31 + k * 17) % 800)).collect::<Vec<_>>().join("+");
    let row = |r: usize| format!("r{r}{}\n", (0..8).map(|c| format!(" | {}", rule(r * 8 + c))).collect::<String>());
    (text, (0..rows).map(row).collect())
}

/// A chart that hangs on many numbers comes letter by letter, and all of it is read once more for each of them, also when
/// its last line is not whole yet and nothing of it is shown.
#[test]
fn a_chart_that_comes_letter_by_letter_does_not_stop_the_window() {
    const SLOWER: u128 = if cfg!(debug_assertions) { 10 } else { 1 };
    let mut bad = vec![];
    for (rows, names) in [(5, 5), (20, 10), (39, 30)] {
        let (text, chart) = wide(rows, names);
        let mut sums = Sums::of(&text);
        let took = (0..3).map(|n| {
            let more = format!("{chart}{}", "z".repeat(n));
            let from = std::time::Instant::now();
            assert!(sums.read(45, Kind::Chart, &more, false).is_some());
            from.elapsed().as_millis()
        });
        let took = took.min().unwrap();
        println!("{rows} rows with {names} names in each rule, {} letters: {took} ms for one more letter", chart.len());
        if took > 16 * SLOWER {
            bad.push((rows, names, took));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
