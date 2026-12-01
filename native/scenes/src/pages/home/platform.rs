//! Platform words, the signed-in person, clock times, shortcut caps and the empty-workspace switch
//! for the Home, Factory, Automations and Settings pages: thin calls into `nova_kit::platform`
//! (one source for the app), plus the two helpers only these pages need.

use std::sync::LazyLock;

use gpui::SharedString;
pub use nova_kit::platform::{ago, biometric, clock, duration, key_store, stamp, this_device, Day};

/// macOS words and glyphs, or the PC ones (follows the chrome the app runs with).
pub fn is_mac() -> bool {
    nova_kit::keys::is_mac()
}

/// "this Mac" / "this PC" inside a sentence: the kit's device word.
pub fn this_device_lower() -> String {
    format!("this {}", nova_kit::platform::computer())
}

/// The signed-in person: the OS display name and its initials.
pub fn me() -> (SharedString, SharedString) {
    let m = nova_kit::platform::me();
    (m.name.into(), m.initials.into())
}

/// Key caps for a shortcut spec ("cmd-shift-k"): the macOS glyphs one per cap, or the PC words
/// ("Ctrl", "Shift", "K").
pub fn caps(spec: &str) -> Vec<SharedString> {
    caps_on(spec, is_mac())
}

/// [`caps`] for a given platform: the kit's caps.
pub fn caps_on(spec: &str, mac: bool) -> Vec<SharedString> {
    nova_kit::platform::shortcut_caps_on(spec, mac)
}

/// The sample workspace is shown, or nothing is connected yet (`SEQUENCE_EMPTY=1`). Real data
/// replaces the fixtures in the wiring wave; every page draws its empty state from an empty source.
pub fn empty_workspace() -> bool {
    static EMPTY: LazyLock<bool> = LazyLock::new(|| std::env::var("SEQUENCE_EMPTY").is_ok_and(|v| v == "1"));
    *EMPTY
}

/// Words sample content must not use: our own product and plans, money actions, a real identity.
#[cfg(test)]
pub const BANNED: &[&str] = &[
    "pricing", "Pricing", "seat", "Seat", "Nova", "nova", "Naid", "naid", "Stripe", "Figma", "billing", "Billing", "invoice", "Invoice",
    "Mac mini 2", "Sam Doe", concat!("ma", "x@"), "devuser", "Act freely", "Act, then tell me",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_follow_the_platform() {
        assert_eq!(caps_on("cmd-shift-k", false), vec![SharedString::from("Ctrl"), "Shift".into(), "K".into()]);
        assert_eq!(caps_on("alt-space", false), vec![SharedString::from("Alt"), "Space".into()]);
        assert_eq!(caps_on("shift-enter", false), vec![SharedString::from("Shift"), "Enter".into()]);
        assert_eq!(caps_on("cmd-shift-k", true), vec![SharedString::from("\u{2318}"), "\u{21e7}".into(), "K".into()]);
        assert_eq!(caps_on("alt-space", true), vec![SharedString::from("\u{2325}"), "Space".into()]);
        assert_eq!(caps_on("ctrl-`", true)[0], SharedString::from("\u{2303}"));
    }

    #[test]
    fn the_device_word_is_the_kits() {
        assert_eq!(this_device_lower(), this_device().replacen("This", "this", 1));
    }
}
