//! Shortcut labels that follow the platform (orchestrator, Nov 5): "⌘N" on macOS, "Ctrl+N" on
//! Windows and Linux. Every hint the app draws (sidebar, menus, palette, tooltips, kbd caps) goes
//! through [`shortcut`], so one switch moves them all.
//!
//! Specs use GPUI's keystroke syntax: modifiers joined with `-`, then the key ("cmd-n",
//! "cmd-shift-k", "alt-up", "enter"). `cmd` is the primary modifier: Command on macOS, Ctrl
//! elsewhere.

use gpui::SharedString;

/// Draw labels the macOS way (glyphs) or the PC way (words joined with "+"), on the calling thread (`platform`).
pub fn set_mac(on: bool) {
    crate::platform::pin_mac(on);
}

pub fn is_mac() -> bool {
    crate::platform::pinned_mac()
}

/// The label of `spec` for the current platform style.
pub fn shortcut(spec: &str) -> SharedString {
    format(spec, is_mac()).into()
}

/// The label of `spec` in the macOS (`mac`) or PC style. Modifiers keep the spec's order, as the
/// reference draws them ("⌘⇧K").
pub fn format(spec: &str, mac: bool) -> String {
    let parts: Vec<&str> = spec.split('-').filter(|p| !p.is_empty()).collect();
    let Some((key, mods)) = parts.split_last() else {
        return String::new();
    };
    let mut out: Vec<String> = Vec::new();
    for m in mods {
        let lower = m.to_ascii_lowercase();
        let label = match (lower.as_str(), mac) {
            ("cmd" | "secondary", true) => "\u{2318}",
            ("cmd" | "secondary" | "ctrl", false) => "Ctrl",
            ("ctrl", true) => "\u{2303}",
            ("alt" | "option", true) => "\u{2325}",
            ("alt" | "option", false) => "Alt",
            ("shift", true) => "\u{21e7}",
            ("shift", false) => "Shift",
            (other, _) => other,
        };
        out.push(label.to_string());
    }
    out.push(key_label(key, mac));
    if mac {
        out.concat()
    } else {
        out.join("+")
    }
}

fn key_label(key: &str, mac: bool) -> String {
    match (key.to_ascii_lowercase().as_str(), mac) {
        ("up", _) => "\u{2191}".into(),
        ("down", _) => "\u{2193}".into(),
        ("left", _) => "\u{2190}".into(),
        ("right", _) => "\u{2192}".into(),
        ("enter", true) => "\u{21a9}".into(),
        ("enter", false) => "Enter".into(),
        ("escape" | "esc", _) => if mac { "esc".into() } else { "Esc".into() },
        ("backspace", true) => "\u{232b}".into(),
        ("backspace", false) => "Backspace".into(),
        ("space", _) => "Space".into(),
        ("tab", true) => "\u{21e5}".into(),
        ("tab", false) => "Tab".into(),
        (k, _) if k.chars().count() == 1 => k.to_uppercase(),
        (k, _) => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn labels_follow_the_platform() {
        assert_eq!(format("cmd-n", true), "\u{2318}N");
        assert_eq!(format("cmd-n", false), "Ctrl+N");
        assert_eq!(format("cmd-shift-k", true), "\u{2318}\u{21e7}K");
        assert_eq!(format("cmd-shift-k", false), "Ctrl+Shift+K");
        assert_eq!(format("alt-up", true), "\u{2325}\u{2191}");
        assert_eq!(format("alt-up", false), "Alt+\u{2191}");
        assert_eq!(format("cmd-m", false), "Ctrl+M");
        assert_eq!(format("enter", true), "\u{21a9}");
        assert_eq!(format("escape", true), "esc");
        assert_eq!(format("escape", false), "Esc");
        assert_eq!(format("", false), "");
    }
}
