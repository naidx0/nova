//! What a window has is what the screen shows, whatever it missed.
#![allow(clippy::unwrap_used)]

use nova_model::{
    RunId,
    terminal::{Size, Spot, TerminalDown, TerminalUp},
};
use nova_terminal::{Copy, ROWS, Screen, Seen};

const SIZE: Size = Size { cols: 20, rows: 6 };

fn rows(screen: &mut Screen) -> Vec<String> {
    let mut all = Copy::new(SIZE, true, uuid::Uuid::nil());
    all.hear(TerminalDown::Frame(Box::new(screen.frame(&mut Seen::default()).unwrap())));
    shown(&all)
}

fn shown(copy: &Copy) -> Vec<String> {
    let now = copy.now.as_ref().unwrap();
    let rows = now.top..now.top + u64::from(now.size.rows);
    rows.map(|n| copy.row(n).map_or("missing".into(), |r| r.row.text.to_string())).collect()
}

/// By chance, but the same each time.
fn luck(seed: &mut u64, below: u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed % below
}

#[test]
fn a_window_that_sees_only_some_of_the_frames_has_the_whole_screen_and_asks_for_the_rest() {
    for seed in 1..60 {
        let mut chance = seed * 7919;
        let mut screen = Screen::new(SIZE, RunId::new(), 0);
        let (mut copy, mut seen) = (Copy::new(SIZE, true, uuid::Uuid::nil()), Seen::default());
        for i in 0..200 {
            let words = match luck(&mut chance, 9) {
                0 => "\x1b[2J\x1b[H".into(),
                1 => format!("\x1b[{};{}H", luck(&mut chance, 7), luck(&mut chance, 20)),
                2 => format!("\x1b[{}L", luck(&mut chance, 4)),
                3 => "\x1b[2;4r\x1b[4;1H\n\x1b[r".into(),
                4 => "a line that is longer than the screen is wide\r\n".into(),
                5 => "\n".repeat(luck(&mut chance, 15) as usize),
                _ => format!("row {i}\r\n"),
            };
            screen.take(words.as_bytes());
            if luck(&mut chance, 5) == 0 {
                let size = Size { cols: 10 + luck(&mut chance, 20) as u16, rows: 3 + luck(&mut chance, 6) as u16 };
                screen.resize(size);
            }
            if luck(&mut chance, 3) == 0
                && let Some(frame) = screen.frame(&mut seen)
            {
                copy.hear(TerminalDown::Frame(Box::new(frame)));
                assert_eq!(shown(&copy), rows(&mut screen), "seed {seed}, step {i}");
                if luck(&mut chance, 2) == 0 {
                    whole(&mut copy, &screen, seed);
                }
            }
        }
        if let Some(frame) = screen.frame(&mut seen) {
            copy.hear(TerminalDown::Frame(Box::new(frame)));
        }
        whole(&mut copy, &screen, seed);
    }
}

/// Asks for the history that is not there. Then all of it is as it is in the host.
fn whole(copy: &mut Copy, screen: &Screen, seed: u64) {
    let (first, top, era) = copy.now.as_ref().map(|now| (now.first, now.top, now.era)).unwrap();
    while let Some(TerminalUp::Past { from, count }) = copy.want(first..top) {
        copy.hear(TerminalDown::Past { asked: from, era, rows: screen.past(from, count as usize) });
    }
    for line in screen.past(Spot::Row { era, n: first }, ROWS) {
        assert_eq!(**copy.row(line.n).unwrap(), line, "seed {seed}");
    }
}

#[test]
fn history_ends_at_its_limit_and_costs_little() {
    let mut screen = Screen::new(Size { cols: 120, rows: 40 }, RunId::new(), 0);
    let row = "words of a row\r\n";
    screen.take(row.repeat(ROWS + 5_000).as_bytes());
    let frame = screen.frame(&mut Seen::default()).unwrap();
    assert_eq!(frame.top - frame.first, ROWS as u64);
}

/// Most lines are passed over without a look at each letter. That must not hide one.
#[test]
fn words_are_found_wherever_they_stand() {
    let mut screen = Screen::new(SIZE, RunId::new(), 0);
    let lines = [
        "one Two three",
        "a line that is longer than the screen",
        "a re\u{301}sume\u{301} of it",
        "Äpfel und Birnen",
        "two and two",
        "",
        "",
        "",
        "",
        "the last Two",
    ];
    screen.take(lines.join("\r\n").as_bytes());
    let find = |words: &str| screen.find(words, 3);
    // On the screen, then in the history, each with its row and its columns.
    assert_eq!(find("two"), (vec![(10, 9, 12), (5, 8, 11), (5, 0, 3)], true), "the newest first, and one more");
    assert_eq!(find("Two"), (vec![(10, 9, 12), (0, 4, 7)], false), "a capital letter counts once it is typed");
    assert_eq!(find("TWO"), (vec![], false));
    assert_eq!(find("longer than the"), (vec![(1, 15, 20)], false), "over the end of a row");
    assert_eq!(find("resume"), (vec![(3, 2, 8)], false), "a letter made of two");
    assert_eq!(find("äpfel"), (vec![(4, 0, 5)], false));
}

/// A server that says something all day filled the window with a hundred thousand rows, which only the engine needs.
#[test]
fn who_follows_the_end_keeps_as_many_rows_as_who_reads_further_up() {
    let mut screen = Screen::new(SIZE, RunId::new(), 0);
    let (mut copy, mut seen) = (Copy::new(SIZE, true, uuid::Uuid::nil()), Seen::default());
    let has = |copy: &Copy| {
        let now = copy.now.as_ref().unwrap();
        (now.first..now.top).filter(|n| copy.row(*n).is_some()).count()
    };
    for n in 0..5_000 {
        screen.take(format!("GET /orders/{n} 200\r\nand it took {n} ms\r\n").as_bytes());
        copy.hear(TerminalDown::Frame(Box::new(screen.frame(&mut seen).unwrap())));
        copy.trim(copy.now.as_ref().unwrap().top);
    }
    assert!((5_000..=6_000).contains(&has(&copy)), "{}", has(&copy));
    assert_eq!(shown(&copy), rows(&mut screen));
    // Whoever goes up asks for what went.
    assert!(copy.row(100).is_none());
    let Some(TerminalUp::Past { from, count }) = copy.want(100..106) else { panic!("nothing is asked") };
    let era = copy.now.as_ref().unwrap().era;
    copy.hear(TerminalDown::Past { asked: from, era, rows: screen.past(from, count as usize) });
    assert_eq!(copy.row(100).unwrap().row.text, "GET /orders/50 200".into());

    // Nobody looks at it: what they come back to stays, and that is all.
    let top = copy.now.as_ref().unwrap().top;
    copy.rests(100);
    assert_eq!(
        (has(&copy), copy.row(100).is_some(), copy.row(105).is_some()),
        (7, true, true),
        "six rows and the one that is half in sight"
    );
    assert_eq!(shown(&copy), rows(&mut screen));
    copy.rests(top);
    assert_eq!(has(&copy), 0);
    assert_eq!(shown(&copy), rows(&mut screen));
}
