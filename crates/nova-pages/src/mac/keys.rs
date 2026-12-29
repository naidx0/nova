//! What a key of a Mac is by the number that Windows has for it, which is how chords cross to the window.

use objc2_app_kit::{NSEvent, NSEventModifierFlags};

use crate::Chord;

/// Keys that write nothing, by their place on the keyboard.
const PLACES: [(u16, u32, char); 24] = [
    (0x24, 0x0d, '\r'),
    (0x30, 0x09, '\t'),
    (0x31, 0x20, ' '),
    (0x33, 0x08, '\u{7f}'),
    (0x35, 0x1b, '\u{1b}'),
    (0x7b, 0x25, '\u{f702}'),
    (0x7e, 0x26, '\u{f700}'),
    (0x7c, 0x27, '\u{f703}'),
    (0x7d, 0x28, '\u{f701}'),
    (0x74, 0x21, '\u{f72c}'),
    (0x79, 0x22, '\u{f72d}'),
    (0x73, 0x24, '\u{f729}'),
    (0x77, 0x23, '\u{f72b}'),
    (0x75, 0x2e, '\u{f728}'),
    (0x7a, 0x70, '\u{f704}'),
    (0x78, 0x71, '\u{f705}'),
    (0x63, 0x72, '\u{f706}'),
    (0x76, 0x73, '\u{f707}'),
    (0x60, 0x74, '\u{f708}'),
    (0x61, 0x75, '\u{f709}'),
    (0x62, 0x76, '\u{f70a}'),
    (0x64, 0x77, '\u{f70b}'),
    (0x65, 0x78, '\u{f70c}'),
    (0x6d, 0x79, '\u{f70d}'),
];

/// The place of a key that writes nothing, and what the system writes for it all the same.
pub fn place(key: u32) -> Option<(u16, char)> {
    PLACES.iter().find(|(_, windows, _)| *windows == key).map(|&(mac, _, writes)| (mac, writes))
}

/// Where a letter stands on the keyboard of the United States, which is how sites that ask for places know it.
pub fn letter_place(letter: char) -> u16 {
    const ALL: &str = "asdfhgzxcv\u{a7}bqweryt123465=97-80]ou[ip\rlj'k;\\,/nm.";
    ALL.chars().position(|c| c == letter.to_ascii_lowercase()).map_or(0x0a, |n| n as u16)
}

/// The command key does on a Mac what Ctrl does elsewhere. Ctrl itself is the window's only with a key that writes
/// nothing, as in Ctrl+Tab: with a letter it moves the caret in a page.
pub fn chord(event: &NSEvent) -> Option<Chord> {
    let held = event.modifierFlags();
    let has = |flag| held.contains(flag);
    let code = event.keyCode();
    let place = PLACES.iter().find(|(mac, _, _)| *mac == code).map(|(_, key, _)| *key);
    let key = place.or_else(|| {
        // The letter that stands on the key, whatever Option would make of it.
        let letters = event.charactersByApplyingModifiers(NSEventModifierFlags::empty())?.to_string();
        let mut letters = letters.chars();
        letter(letters.next().filter(|_| letters.next().is_none())?)
    })?;
    Some(Chord {
        key,
        ctrl: has(NSEventModifierFlags::Command) || (place.is_some() && has(NSEventModifierFlags::Control)),
        shift: has(NSEventModifierFlags::Shift),
        alt: has(NSEventModifierFlags::Option),
    })
}

fn letter(letter: char) -> Option<u32> {
    Some(match letter.to_ascii_uppercase() {
        c @ ('A'..='Z' | '0'..='9') => c.into(),
        '=' | '+' => 0xbb,
        '-' => 0xbd,
        ',' => 0xbc,
        _ => return None,
    })
}
