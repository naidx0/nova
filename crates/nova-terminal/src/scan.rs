//! Finds in the output what the emulator passes over but Nova wants to know, without changing the bytes.

/// Longer than any folder or command. A sequence that goes on past this is not held back for.
const LONG: usize = 8 << 10;

/// The row above. From the second row on the screen the emulator does not erase it.
pub const ABOVE: &[u8] = b"\x1b[A\x1b[2K\x1b[B";
/// Sequences, and what is told of them. None is the beginning of another.
const TOLD: [(&[u8], Part); 7] = [
    (b"\x1b[H", Part::Home),
    (b"\x1b[?25h", Part::Shown),
    // A soft reset: plain letters, a cursor, no insert or origin mode, usual keys, no margins.
    (b"\x1b[!p", Part::Missed(b"\x1b[0m\x1b(B\x0f\x1b[?25h\x1b[4l\x1b[?6l\x1b[?1l\x1b>\x1b7\x1b[r\x1b8")),
    // The end of the origin mode goes to the first place, as its beginning does.
    (b"\x1b[?6l", Part::Missed(b"\x1b[H")),
    (b"\x1b[1J", Part::Missed(ABOVE)),
    (b"\x1bc", Part::Cleared),
    (b"\x1b[3J", Part::Cleared),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Bytes(&'a [u8]),
    /// The program cleared the history, with the bytes just before.
    Cleared,
    /// What the emulator leaves out of the bytes just before, in bytes that it understands.
    Missed(&'static [u8]),
    /// The shell says where it is, as an address or a path.
    Folder(&'a [u8]),
    /// The next bytes go to the first place.
    Home,
    /// The bytes just before showed the cursor.
    Shown,
}

/// Cuts the output into parts. What may be the beginning of something waits for the next bytes.
#[derive(Default)]
pub struct Scan {
    held: Vec<u8>,
}

impl Scan {
    pub fn each(&mut self, bytes: &[u8], mut take: impl FnMut(Part)) {
        let joined;
        let all = if self.held.is_empty() {
            bytes
        } else {
            joined = [&std::mem::take(&mut self.held), bytes].concat();
            &joined[..]
        };
        let (mut done, mut at) = (0, 0);
        while let Some(esc) = all[at..].iter().position(|b| *b == 0x1b).map(|i| at + i) {
            let rest = &all[esc..];
            let found = sequence(rest);
            at = esc + 1;
            match found {
                Found::Other => {}
                Found::Early => {
                    self.held = rest.to_vec();
                    if done < esc {
                        take(Part::Bytes(&all[done..esc]));
                    }
                    return;
                }
                Found::Told(size, part) => {
                    at = esc + size;
                    // The first place is told before its bytes, all else after them.
                    let cut = if part == Part::Home { esc } else { at };
                    take(Part::Bytes(&all[done..cut]));
                    take(part);
                    done = cut;
                }
                Found::Folder(from, to, size) => {
                    take(Part::Folder(&rest[from..to]));
                    at = esc + size;
                }
            }
        }
        if done < all.len() {
            take(Part::Bytes(&all[done..]));
        }
    }
}

enum Found {
    Other,
    /// It may still become something.
    Early,
    /// How long it is.
    Told(usize, Part<'static>),
    /// Where the words are, and how long all of it is.
    Folder(usize, usize, usize),
}

fn sequence(rest: &[u8]) -> Found {
    for (whole, part) in &TOLD {
        if rest.starts_with(whole) {
            return Found::Told(whole.len(), *part);
        }
        if whole.starts_with(rest) {
            return Found::Early;
        }
    }
    for start in [&b"\x1b]7;"[..], b"\x1b]9;9;"] {
        if start.starts_with(rest) {
            return Found::Early;
        }
        if let Some(words) = rest.strip_prefix(start) {
            return match words.iter().position(|b| matches!(b, 7 | 0x1b)) {
                Some(end) if words[end] == 7 => Found::Folder(start.len(), start.len() + end, start.len() + end + 1),
                Some(end) if words.get(end + 1) == Some(&b'\\') => {
                    Found::Folder(start.len(), start.len() + end, start.len() + end + 2)
                }
                Some(end) if words.len() == end + 1 => Found::Early,
                None if words.len() < LONG => Found::Early,
                _ => Found::Other,
            };
        }
    }
    Found::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(pieces: &[&[u8]]) -> (Vec<u8>, usize, Vec<String>) {
        let (mut scan, mut bytes, mut cleared, mut folders) = (Scan::default(), vec![], 0, vec![]);
        for piece in pieces {
            scan.each(piece, |part| match part {
                Part::Bytes(b) => bytes.extend_from_slice(b),
                Part::Cleared => cleared += 1,
                Part::Missed(more) => bytes.extend_from_slice(more),
                Part::Folder(f) => folders.push(String::from_utf8_lossy(f).into_owned()),
                Part::Home => bytes.push(b'<'),
                Part::Shown => bytes.push(b'>'),
            });
        }
        (bytes, cleared, folders)
    }

    #[test]
    fn finds_the_same_wherever_the_output_is_cut() {
        let all = b"a\x1b[31mb\x1b[3Jc\x1b]7;file:///tmp\x1b\\d\x1bce\x1b]9;9;C:\\x\x07\x1b[3Kf\x1b]0;t\x07g";
        let whole = cut(&[all]);
        assert_eq!(whole, (all.to_vec(), 2, vec!["file:///tmp".into(), "C:\\x".into()]));
        for at in 0..all.len() {
            assert_eq!(cut(&[&all[..at], &all[at..]]), whole, "cut at {at}");
        }
        let ones: Vec<&[u8]> = all.chunks(1).collect();
        assert_eq!(cut(&ones), whole);
    }

    #[test]
    fn the_first_place_is_told_before_and_the_cursor_after() {
        let all = b"a\x1b[Hb\x1b[2;1H\x1b[?25l\x1b[?25hc\x1b[H";
        for at in 0..all.len() {
            let words = b"a<\x1b[Hb\x1b[2;1H\x1b[?25l\x1b[?25h>c<\x1b[H";
            assert_eq!(cut(&[&all[..at], &all[at..]]).0, words, "cut at {at}");
        }
    }

    #[test]
    fn what_the_emulator_leaves_out_comes_right_after() {
        for (whole, part) in TOLD {
            let Part::Missed(missed) = part else { continue };
            let all = [b"a", whole, b"b"].concat();
            for at in 0..all.len() {
                assert_eq!(cut(&[&all[..at], &all[at..]]).0, [b"a", whole, missed, b"b"].concat());
            }
        }
    }

    #[test]
    fn a_sequence_without_an_end_is_not_held_forever() {
        let mut all = b"\x1b]7;".to_vec();
        all.resize(LONG * 2, b'x');
        assert_eq!(cut(&[&all]).0, all);
    }
}
