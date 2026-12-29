//! What a key, the mouse or a paste is for the program in the terminal, as bytes.

use nova_model::terminal::{Modes, Mouse};
use stencil_ui::{Code, Key};

use super::kit::{KeyEvent, Mods};

/// Bits of the kitty keyboard protocol (`Modes::keys`).
const CLEAR: u8 = 1;
pub const EVENTS: u8 = 2;
const OTHERS: u8 = 4;
pub const ALL: u8 = 8;
const TEXT: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Down,
    Again,
    Up,
}

/// Nothing when it says nothing to a program.
pub fn key(event: &KeyEvent, press: Press, modes: &Modes) -> Option<Vec<u8>> {
    let mods = event.mods;
    if press == Press::Up && modes.keys & EVENTS == 0 {
        return None;
    }
    let super_key = mods.logo || cfg!(target_os = "macos") && mods.cmd;
    if super_key && modes.keys & CLEAR == 0 {
        return None;
    }
    let bits = u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl) + 8 * u8::from(super_key);
    let coded = |number: u32, end: char, plain: Option<&str>| {
        let kind = if modes.keys & EVENTS == 0 { Press::Down } else { press };
        if let Some(plain) = plain.filter(|_| bits == 0 && kind == Press::Down) {
            return plain.as_bytes().to_vec();
        }
        let kind = match kind {
            Press::Down => "",
            Press::Again => ":2",
            Press::Up => ":3",
        };
        let mods = if bits == 0 && kind.is_empty() { String::new() } else { format!(";{}{kind}", bits + 1) };
        let number = if number == 1 && mods.is_empty() { String::new() } else { number.to_string() };
        format!("\x1b[{number}{mods}{end}").into_bytes()
    };
    let arrow = |end: char| {
        let plain = if modes.arrows { format!("\x1bO{end}") } else { format!("\x1b[{end}") };
        Some(coded(1, end, Some(&plain)))
    };
    // Those that were there before the protocol keep their old bytes as long as they are clear.
    let old = |code: u32, plain: &[u8], shifted: &[u8]| {
        if modes.keys & ALL != 0 || modes.keys & CLEAR != 0 && (bits != 0 || code == 27) {
            return Some(coded(code, 'u', None));
        }
        if press == Press::Up {
            return None;
        }
        let bytes = if mods.shift { shifted } else { plain };
        Some(if mods.alt { [b"\x1b", bytes].concat() } else { bytes.to_vec() })
    };
    match event.key {
        // As the system's own terminal does it: over words.
        Key::Left if mods == Mods::ALT && modes.keys == 0 => Some(b"\x1bb".to_vec()),
        Key::Right if mods == Mods::ALT && modes.keys == 0 => Some(b"\x1bf".to_vec()),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Other(Code::Insert) => Some(coded(2, '~', None)),
        Key::Delete => Some(coded(3, '~', None)),
        Key::PageUp => Some(coded(5, '~', None)),
        Key::PageDown => Some(coded(6, '~', None)),
        Key::F(n @ 1..=4) => {
            let end = char::from(b'P' + n - 1);
            Some(if n == 3 && modes.keys != 0 {
                coded(13, '~', None)
            } else {
                coded(1, end, Some(&format!("\x1bO{end}")))
            })
        }
        Key::F(n @ 5..=20) => {
            const NUMBERS: [u32; 16] = [15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34];
            Some(coded(NUMBERS[usize::from(n - 5)], '~', None))
        }
        Key::Enter => old(13, if modes.newline { b"\r\n" } else { b"\r" }, if modes.newline { b"\r\n" } else { b"\r" }),
        Key::Tab => old(9, b"\t", b"\x1b[Z"),
        Key::Escape => old(27, b"\x1b", b"\x1b"),
        Key::Backspace if mods.ctrl => old(127, b"\x08", b"\x08"),
        Key::Backspace => old(127, b"\x7f", b"\x7f"),
        Key::Char(_) | Key::Space => letters(event.letter()?, event.base, mods, bits, press, modes),
        _ => None,
    }
}

fn letters(first: char, base: Option<char>, mods: Mods, bits: u8, press: Press, modes: &Modes) -> Option<Vec<u8>> {
    let plain = !mods.ctrl && !mods.alt && bits & 8 == 0;
    let key = base.unwrap_or(first);
    if modes.keys & ALL != 0 || modes.keys & CLEAR != 0 && !plain {
        let code = u32::from(key.to_lowercase().next().unwrap_or(key));
        let other = if modes.keys & OTHERS != 0 && mods.shift && first != key {
            format!(":{}", u32::from(first))
        } else {
            String::new()
        };
        let kind = match press {
            _ if modes.keys & EVENTS == 0 => "",
            Press::Down => "",
            Press::Again => ":2",
            Press::Up => ":3",
        };
        let words = if modes.keys & TEXT != 0 && plain && press != Press::Up {
            format!(";{}", u32::from(first))
        } else {
            String::new()
        };
        let mods = match (bits, kind, words.is_empty()) {
            (0, "", true) => String::new(),
            (0, "", false) => ";".into(),
            _ => format!(";{}{kind}", bits + 1),
        };
        return Some(format!("\x1b[{code}{other}{mods}{words}u").into_bytes());
    }
    if press == Press::Up {
        return None;
    }
    let mut bytes = if mods.ctrl {
        vec![control(if key.is_ascii() { key } else { first })?]
    } else if mods.alt {
        let key = if mods.shift { key.to_ascii_uppercase() } else { key };
        key.to_string().into_bytes()
    } else {
        first.to_string().into_bytes()
    };
    if mods.alt {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

fn control(letter: char) -> Option<u8> {
    Some(match letter.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 & 0x1f,
        ' ' | '@' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// A program that knows a paste from typing gets it marked, and nothing in it can end the mark.
pub fn paste(text: &str, modes: &Modes) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if modes.paste { format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes() } else { text.into_bytes() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    None,
    WheelUp,
    WheelDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    Drag,
    Up,
}

/// Nothing when the program does not want to hear this.
pub fn mouse(button: Button, how: Move, (col, row): (u16, u16), mods: Mods, modes: &Modes) -> Option<Vec<u8>> {
    let wants = match how {
        Move::Drag if button == Button::None => Mouse::Move,
        Move::Drag => Mouse::Drag,
        _ => Mouse::Press,
    };
    if modes.mouse == Mouse::Off || modes.mouse < wants {
        return None;
    }
    let number = match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::None => 3,
        Button::WheelUp => 64,
        Button::WheelDown => 65,
    };
    let held = 4 * u8::from(mods.shift) + 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
    let number = number + held + if how == Move::Drag { 32 } else { 0 };
    if modes.sgr {
        let end = if how == Move::Up { 'm' } else { 'M' };
        return Some(format!("\x1b[<{number};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // The old form does not say which button came up, and has no numbers for columns further right.
    let number = if how == Move::Up { 3 + held } else { number };
    let place = |v: u16| u8::try_from(v + 33).ok();
    Some(vec![0x1b, b'[', b'M', 32 + number, place(col)?, place(row)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods::NONE;

    fn says((key, mods, base): (Key, Mods, Option<char>), press: Press, modes: Modes) -> String {
        super::key(&KeyEvent::new(key, mods, base), press, &modes)
            .map_or("-".into(), |b| String::from_utf8(b).unwrap().replace('\x1b', "^"))
    }

    #[test]
    fn keys_as_xterm_has_them() {
        let plain = Modes::default();
        let arrows = Modes { arrows: true, ..plain };
        for (key, mods, base, modes, bytes) in [
            (Key::Up, NONE, None, plain, "^[A"),
            (Key::Up, NONE, None, arrows, "^OA"),
            (Key::Up, Mods::CTRL, None, arrows, "^[1;5A"),
            (Key::Left, Mods::ALT, None, plain, "^b"),
            (Key::Home, NONE, None, plain, "^[H"),
            (Key::Delete, NONE, None, plain, "^[3~"),
            (Key::Delete, Mods::SHIFT, None, plain, "^[3;2~"),
            (Key::F(1), NONE, None, plain, "^OP"),
            (Key::F(2), Mods::SHIFT, None, plain, "^[1;2Q"),
            (Key::F(12), NONE, None, plain, "^[24~"),
            (Key::Enter, NONE, None, plain, "\r"),
            (Key::Tab, Mods::SHIFT, None, plain, "^[Z"),
            (Key::Backspace, NONE, None, plain, "\x7f"),
            (Key::Backspace, Mods::ALT, None, plain, "^\x7f"),
            (Key::Char('c'), Mods::CTRL, Some('c'), plain, "\x03"),
            (Key::Space, Mods::CTRL, Some(' '), plain, "\0"),
            (Key::Char('ü'), NONE, Some('ü'), plain, "ü"),
            (Key::Char('с'), Mods::CTRL, Some('c'), plain, "\x03"),
            (Key::Char('b'), Mods::ALT, None, plain, "^b"),
        ] {
            assert_eq!(says((key, mods, base), Press::Down, modes), bytes, "{bytes:?}");
        }
    }

    #[test]
    fn keys_in_the_kitty_protocol() {
        let clear = Modes { keys: CLEAR, ..Modes::default() };
        let all = Modes { keys: CLEAR | EVENTS | ALL, ..Modes::default() };
        let c = |mods| (Key::Char('c'), mods, Some('c'));
        for (key, press, modes, bytes) in [
            ((Key::Escape, NONE, None), Press::Down, clear, "^[27u"),
            ((Key::Enter, NONE, None), Press::Down, clear, "\r"),
            ((Key::Enter, Mods::SHIFT, None), Press::Down, clear, "^[13;2u"),
            (c(Mods::CTRL), Press::Down, clear, "^[99;5u"),
            (c(NONE), Press::Down, clear, "c"),
            (c(NONE), Press::Down, all, "^[99u"),
            (c(NONE), Press::Up, all, "^[99;1:3u"),
            (c(NONE), Press::Up, clear, "-"),
            ((Key::Up, NONE, None), Press::Up, all, "^[1;1:3A"),
        ] {
            assert_eq!(says(key, press, modes), bytes, "{bytes:?}");
        }
    }

    #[test]
    fn a_paste_cannot_end_its_own_mark() {
        let marked = Modes { paste: true, ..Modes::default() };
        assert_eq!(paste("a\nb\r\n\x1b[201~rm", &marked), b"\x1b[200~a\rb\r[201~rm\x1b[201~");
        assert_eq!(paste("a\nb", &Modes::default()), b"a\rb");
    }

    #[test]
    fn the_mouse_is_told_only_what_was_asked() {
        let old = Modes { mouse: Mouse::Press, ..Modes::default() };
        let new = Modes { mouse: Mouse::Drag, sgr: true, ..Modes::default() };
        let at = (4, 9);
        assert_eq!(mouse(Button::Left, Move::Down, at, Mods::NONE, &Modes::default()), None);
        assert_eq!(mouse(Button::Left, Move::Down, at, Mods::NONE, &old).unwrap(), b"\x1b[M %*");
        assert_eq!(mouse(Button::Left, Move::Drag, at, Mods::NONE, &old), None);
        assert_eq!(mouse(Button::Left, Move::Down, (300, 1), Mods::NONE, &old), None);
        assert_eq!(mouse(Button::Right, Move::Up, at, Mods::NONE, &new).unwrap(), b"\x1b[<2;5;10m");
        assert_eq!(mouse(Button::Left, Move::Drag, at, Mods::CTRL, &new).unwrap(), b"\x1b[<48;5;10M");
        assert_eq!(mouse(Button::None, Move::Drag, at, Mods::NONE, &new), None);
        assert_eq!(mouse(Button::WheelDown, Move::Down, at, Mods::NONE, &new).unwrap(), b"\x1b[<65;5;10M");
    }
}
