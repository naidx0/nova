use super::{evenly, paths, ratio, steps};

/// Every number of a path, in the order in which they stand there.
fn numbers(path: &str) -> Vec<f64> {
    path.split(|c: char| c != '.' && c != '-' && !c.is_ascii_digit()).filter_map(|it| it.parse().ok()).collect()
}

/// How high the curve is at so many places between each two samples, by the formula of its curves.
fn heights(line: &str) -> Vec<Vec<f64>> {
    let mut all = vec![];
    for run in line.split('M').skip(1) {
        let (first, rest) = run.split_once('C').unwrap();
        let mut from = numbers(first)[1];
        for curve in rest.split('C') {
            let it = numbers(curve);
            let [a, b, to] = [it[1], it[3], it[5]];
            let at = |t: f64| {
                let u = 1.0 - t;
                u * u * u * from + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * to
            };
            all.push((0..=20).map(|n| at(f64::from(n) / 20.0)).collect());
            from = to;
        }
    }
    all
}

#[test]
fn a_curve_never_shows_more_or_less_than_the_two_values_it_joins() {
    let mut luck = 7u64;
    for _ in 0..200 {
        let values: Vec<_> = (0..30)
            .map(|_| {
                luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                Some(((luck >> 33) % 1000 + 1) as f64)
            })
            .collect();
        let line = paths(&evenly(30), &values, 1000.0, None).0;
        let all = heights(&line);
        assert_eq!(all.len(), 29);
        for (n, curve) in all.iter().enumerate() {
            let [a, b] = [n, n + 1].map(|n| 100.0 - values[n].unwrap() / 10.0);
            let (low, high) = (a.min(b) - 0.02, a.max(b) + 0.02);
            assert!(curve.iter().all(|y| (low..=high).contains(y)), "{n}: {curve:?} between {low} and {high}");
        }
    }
}

/// Two curves that each go their own way between the same days crossed, and one provider had more than all together.
#[test]
fn a_part_is_nowhere_drawn_higher_than_the_whole() {
    let mut luck = 3u64;
    let mut any = |most: u64| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) % most
    };
    for _ in 0..200 {
        let whole: Vec<_> = (0..30).map(|_| Some((any(1000) + 1) as f64)).collect();
        let part: Vec<_> = whole.iter().map(|it| it.map(|it| any(it as u64 + 1).max(1) as f64)).collect();
        let [all, some] = [(&whole, None), (&part, Some(&whole[..]))]
            .map(|(it, whole)| heights(&paths(&evenly(30), it, 1000.0, whole).0));
        for (n, (all, some)) in all.iter().zip(&some).enumerate() {
            assert!(all.iter().zip(some).all(|(all, some)| some >= &(all - 0.02)), "{n}: {some:?} over {all:?}");
            let [a, b] = [n, n + 1].map(|n| 100.0 - part[n].unwrap() / 10.0);
            let (low, high) = (a.min(b) - 0.02, a.max(b) + 0.02);
            assert!(some.iter().all(|y| (low..=high).contains(y)), "{n}: {some:?} between {low} and {high}");
        }
    }
}

#[test]
fn where_nothing_was_there_is_no_line_and_where_nothing_is_known_a_gap() {
    let of = |values: &[Option<f64>]| paths(&evenly(values.len()), values, 10.0, None);
    assert_eq!(of(&[Some(0.0); 7]), Default::default());
    // One day with something among empty ones: it goes up and comes down, and the rest is bare.
    let zero = Some(0.0);
    let (line, ground) = of(&[zero, zero, zero, Some(5.0), zero, zero, zero]);
    assert_eq!((line.matches('M').count(), line.matches('C').count()), (1, 2), "{line}");
    assert!(line.starts_with("M333.33 100.00") && line.ends_with("666.67 100.00"), "{line}");
    assert!(ground.ends_with('Z') && ground.matches('Z').count() == 1);
    let (line, ground) = of(&[Some(4.0), Some(4.0), None, Some(4.0), Some(6.0)]);
    assert_eq!((line.matches('M').count(), ground.matches('Z').count()), (2, 2), "{line}");
    // One alone is still seen.
    assert_eq!(of(&[None, Some(5.0), None]).0, "M500.00 50.00h0.01");
    assert_eq!(of(&[]), Default::default());
}

#[test]
fn the_grid_has_round_steps_and_holds_the_largest() {
    for (peak, says) in [
        (0, vec![1]),
        (3, vec![1, 2, 3]),
        (210, vec![60, 120, 180, 240]),
        (48, vec![20, 40, 60]),
        (690_000, vec![200_000, 400_000, 600_000, 800_000]),
    ] {
        assert_eq!(steps(peak), says, "{peak}");
    }
    for peak in (1..5000).step_by(7) {
        let all = steps(peak);
        assert!(
            all.len() <= 4 && *all.last().unwrap() >= peak && *all.last().unwrap() < peak * 2 + 4,
            "{peak}: {all:?}"
        );
    }
}

#[test]
fn one_drawing_takes_the_place_of_another_without_flying_about() {
    assert_eq!((ratio(1.0, 90.0), ratio(90.0, 1.0), ratio(0.0, 5.0)), (0.125, 8.0, 1.0));
}
