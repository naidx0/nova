use super::numbers::{Ask, MEMBERS, Words, record};

/// Sixty rows that the drawing wrote down: every member as a sign, a card, a head, and with a name of its own.
#[test]
fn the_numbers_are_those_of_the_drawing() {
    let all = include_str!("rows.json");
    let mut seen = 0;
    for (name, member) in MEMBERS {
        let mut part = all.split_once(&format!("\"{name}\": {{")).unwrap().1.lines().skip(1);
        let card = Ask {
            wide: 232.0,
            high: 148.0,
            scale: 1.0,
            ground: 0x0b0b0c,
            words: Words::Below(52.0),
            turned: 0.0,
            samples: 3.0,
            own: None,
        };
        for ask in [
            Ask { wide: 96.0, high: 96.0, scale: 2.0, words: Words::Nowhere, ..card },
            Ask { scale: 2.0, turned: 1.0, samples: 2.0, ..card },
            Ask { wide: 764.0, scale: 1.5, words: Words::Beside, ..card },
            Ask { own: Some("labels"), ..card },
            Ask { own: Some("labels \u{1f9f5}"), ..card },
        ] {
            let line = part.next().unwrap();
            let numbers = line.rsplit_once("\": ").unwrap().1.split(|c| "[], ".contains(c)).filter(|it| !it.is_empty());
            let wants: Vec<f32> = numbers.map(|it| it.parse().unwrap()).collect();
            let is = record(member, &ask).concat();
            assert_eq!(is.len(), wants.len());
            for (at, (a, b)) in is.iter().zip(wants).enumerate() {
                assert!((a - b).abs() < 2e-5 * b.abs().max(1.0), "{line}: number {at} is {a} and not {b}");
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 60);
}
