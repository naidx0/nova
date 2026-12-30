//! The screen against a second terminal: xterm.js, which VS Code has. `judge/judge.mjs` wrote down what it made of the
//! same bytes. With `JUDGE_CASES` and `JUDGE_EXPECTED` it reads other files, for cases by chance.
#![allow(clippy::unwrap_used)]

use nova_model::{
    RunId,
    terminal::{Cells, Ink, Size, Style},
};
use nova_terminal::{Screen, Seen};
use std::path::{Path, PathBuf};

fn color(ink: Ink) -> String {
    match ink {
        Ink::Plain => "-".into(),
        Ink::Palette(n) => n.to_string(),
        Ink::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

/// The same words as `dump` in `judge.mjs`.
fn row(cells: &Cells) -> String {
    let (mut text, mut used) = (String::new(), 0);
    let mut runs: Vec<(u16, u16, String)> = vec![];
    for letter in cells.letters() {
        let style = letter.look.style;
        let has = |s: Style| style.has(s);
        let under = style.line().is_some();
        let flags: String = [
            (has(Style::BOLD), 'b'),
            (has(Style::DIM), 'd'),
            (has(Style::ITALIC), 'i'),
            (under, 'u'),
            (has(Style::INVERSE), 'r'),
            (has(Style::HIDDEN), 'h'),
            (has(Style::STRIKE), 's'),
        ]
        .iter()
        .filter_map(|(on, name)| on.then_some(*name))
        .collect();
        let or = |s: String| if s.is_empty() { "-".into() } else { s };
        let (fore, back) = (color(letter.look.fore), color(letter.look.back));
        let look = if letter.text == " " {
            let ground = if has(Style::INVERSE) { format!("{fore}r") } else { back };
            format!("{},-,{ground}", or(flags.chars().filter(|c| "us".contains(*c)).collect()))
        } else {
            format!("{},{fore},{back}", or(flags))
        };
        text.push_str(letter.text);
        let end = letter.col + letter.cols;
        let plain = look == "-,-,-";
        if letter.text != " " || !plain {
            used = text.len();
        }
        match runs.last_mut() {
            Some((_, to, same)) if *same == look && *to == letter.col => *to = end,
            _ if !plain => runs.push((letter.col, end, look)),
            _ => {}
        }
    }
    text.truncate(used);
    if !runs.is_empty() {
        let runs: Vec<String> = runs.iter().map(|(from, to, look)| format!("{from}-{to}:{look}")).collect();
        text = format!("{text}\t{}", runs.join(" "));
    }
    text
}

fn plain(words: &str) -> Vec<u8> {
    let (mut out, mut rest) = (vec![], words.chars());
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.extend(c.encode_utf8(&mut [0; 4]).bytes());
            continue;
        }
        out.push(match rest.next().unwrap() {
            'e' => 0x1b,
            'n' => b'\n',
            'r' => b'\r',
            't' => b'\t',
            'b' => 8,
            'x' => u8::from_str_radix(&rest.by_ref().take(2).collect::<String>(), 16).unwrap(),
            other => other as u8,
        });
    }
    out
}

/// `piece`: so many bytes at once.
fn ours(size: Size, bytes: &[u8], piece: usize, all: bool) -> Vec<String> {
    let mut screen = Screen::new(size, RunId::new(), 0);
    bytes.chunks(piece).for_each(|part| screen.take(part));
    let [old, now] = screen.keep();
    let mut rows: Vec<String> = old.iter().filter(|_| all).chain(&now).map(row).collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    // The place counts also where the program hides the cursor.
    screen.take(b"\x1b[?25h");
    let cursor = screen.frame(&mut Seen::default()).unwrap().cursor.unwrap();
    rows.push(format!("@{},{}", cursor.col, cursor.row));
    rows
}

#[test]
fn every_case_looks_as_in_the_other_terminal() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/judge");
    let file = |name, usual| std::env::var_os(name).map_or(folder.join(usual), PathBuf::from);
    let cases = std::fs::read_to_string(file("JUDGE_CASES", "cases.txt")).unwrap();
    let expected = std::fs::read_to_string(file("JUDGE_EXPECTED", "expected.txt")).unwrap();
    let (mut count, mut wrong) = (0, vec![]);
    let cases = cases.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
    let expected = expected.split("= ").skip(1).map(|e| e.lines().collect::<Vec<_>>());
    for (case, expected) in cases.zip(expected) {
        let mut parts = case.splitn(3, ' ');
        let (name, size, words) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
        assert_eq!(name, expected[0], "both files have the same cases");
        if expected[1..] == ["fell over"] {
            continue;
        }
        let (cols, rows) = size.split_once('x').unwrap();
        let size = Size { cols: cols.parse().unwrap(), rows: rows.parse().unwrap() };
        let bytes =
            words.strip_prefix("file:").map_or_else(|| plain(words), |f| std::fs::read(folder.join(f)).unwrap());
        count += 1;
        for piece in [usize::MAX, 1] {
            let ours = ours(size, &bytes, piece, !name.ends_with('*'));
            if ours != expected[1..] {
                wrong.push(format!("{case}\n  ours {ours:#?}\n  xterm {:#?}", &expected[1..]));
                break;
            }
        }
    }
    println!("{count} cases, {} differ", wrong.len());
    assert!(count > 0);
    assert!(wrong.is_empty(), "{} of {count} differ:\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
}
