//! Glyphs the overlays need that the kit does not embed yet, drawn on the icon lane's grid (16 x 16,
//! 1.5 stroke, round caps and joins, `currentColor`; docs/redesign/ICONS.md 1). `image`, `shield` and
//! `users` are the icon lane's own files from `redesign/icons`; the rest are stand-ins.
//! Provider marks are `assets/icons/brand-*.svg` (catalog.rs); `glyph` serves the kit's file first, so
//! a stand-in here is only drawn while no embedded icon has its name.

use gpui::{svg, Hsla, Styled, Svg};

use crate::icons;
use crate::units::u;

macro_rules! glyphs {
    ($($name:literal => $body:literal,)*) => {
        /// Stand-in glyph names, for tests.
        pub const NAMES: &[&str] = &[$($name),*];
        fn body(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some($body),)*
                _ => None,
            }
        }
        fn data(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</svg>").as_bytes()),)*
                _ => None,
            }
        }
    };
}

glyphs! {
    "paperclip" => r#"<path d="M13.25 7.25L8.4 12.1A3.25 3.25 0 0 1 3.8 7.5L8.65 2.65A2.1 2.1 0 0 1 11.6 5.6L6.75 10.45A1 1 0 0 1 5.3 9L9.75 4.6"/>"#,
    "screenshot" => r#"<path d="M2.75 5.25L2.75 3.75A1 1 0 0 1 3.75 2.75L5.25 2.75"/><path d="M10.75 2.75L12.25 2.75A1 1 0 0 1 13.25 3.75L13.25 5.25"/><path d="M13.25 10.75L13.25 12.25A1 1 0 0 1 12.25 13.25L10.75 13.25"/><path d="M5.25 13.25L3.75 13.25A1 1 0 0 1 2.75 12.25L2.75 10.75"/><path d="M8 5.75L8 10.25"/><path d="M5.75 8L10.25 8"/>"#,
    "image" => r#"<rect x="1.75" y="2.75" width="12.5" height="11" rx="1.75"/><circle cx="5.75" cy="6.5" r="1.25"/><path d="M2.25 13.25L6.25 9.25L8.5 11.5L10.75 9.5L13.5 12.25"/>"#,
    "shield" => r#"<path d="M8.25 1.75L13.25 3.75L13.25 8C13.25 11 10.95 13.5 8.25 14.25C5.55 13.5 3.25 11 3.25 8L3.25 3.75Z"/>"#,
    "users" => r#"<circle cx="6.25" cy="5.5" r="2.25"/><path d="M2.25 13.25A4 4 0 0 1 10.25 13.25"/><path d="M10.75 3.25A2 2 0 0 1 10.75 7.25"/><path d="M12.25 9.5A3.5 3.5 0 0 1 14.25 13.25"/>"#,
    "arrow-right" => r#"<path d="M2.75 8L13.25 8"/><path d="M9.25 3.75L13.25 8L9.25 12.25"/>"#,
    "refresh" => r#"<path d="M2.75 8A5.25 5.25 0 0 1 12.1 4.75L13.25 5.75"/><path d="M13.25 2.75L13.25 5.75L10.25 5.75"/><path d="M13.25 8A5.25 5.25 0 0 1 3.9 11.25L2.75 10.25"/><path d="M2.75 13.25L2.75 10.25L5.75 10.25"/>"#,
    "star" => r#"<path d="M8 2.25L9.55 6.05L13.7 6.35L10.5 9L11.55 13.05L8 10.85L4.45 13.05L5.5 9L2.3 6.35L6.45 6.05Z"/>"#,
    // TODO(icons): pin and archive have no drawn icon yet; stand-ins for the context menus.
    "pin" => r#"<path d="M9.75 2.25L13.75 6.25"/><path d="M11.75 4.25L8.75 7.25L5.25 6.75L9.25 10.75L8.75 7.25"/><path d="M5.25 6.75L9.25 10.75"/><path d="M7.25 8.75L2.75 13.25"/>"#,
    "archive" => r#"<rect x="1.75" y="2.75" width="12.5" height="3.5" rx="1"/><path d="M2.75 6.25L2.75 12.25A1 1 0 0 0 3.75 13.25L12.25 13.25A1 1 0 0 0 13.25 12.25L13.25 6.25"/><path d="M6.25 9L9.75 9"/>"#,
    "star-filled" => r#"<path fill="currentColor" d="M8 2.25L9.55 6.05L13.7 6.35L10.5 9L11.55 13.05L8 10.85L4.45 13.05L5.5 9L2.3 6.35L6.45 6.05Z"/>"#,
    "qr" => r#"<rect x="2.75" y="2.75" width="4" height="4" rx="0.5"/><rect x="9.25" y="2.75" width="4" height="4" rx="0.5"/><rect x="2.75" y="9.25" width="4" height="4" rx="0.5"/><path d="M9.25 9.25L9.25 10.25"/><path d="M12.25 9.25L13.25 9.25"/><path d="M9.25 13.25L10.75 13.25"/><path d="M13.25 12.25L13.25 13.25"/><path d="M11.25 11.25L11.25 11.75"/>"#,
    "phone" => r#"<rect x="4.25" y="1.75" width="7.5" height="12.5" rx="1.75"/><path d="M7.25 11.75L8.75 11.75"/>"#,
    "mac-mini" => r#"<rect x="1.75" y="5.25" width="12.5" height="4.5" rx="1.5"/><path d="M4.25 12.25L11.75 12.25"/><path d="M11.25 7.5L11.25 7.5"/>"#,
    "laptop" => r#"<rect x="2.75" y="3.25" width="10.5" height="7.5" rx="1.25"/><path d="M1.25 13.25L14.75 13.25"/>"#,
}

/// A glyph in a `size` box: the kit's own icon when it has one, else the stand-in above, else an
/// empty box (a missing glyph never panics).
pub fn glyph(name: &str, size: f32, color: Hsla) -> Svg {
    if icons::path(name).is_some() {
        return icons::icon(name, size, color);
    }
    let s = svg().flex_none().size(u(size)).text_color(color);
    match data(name) {
        Some(bytes) => s.data(bytes),
        None => s,
    }
}

/// True when `name` resolves to something drawable.
pub fn exists(name: &str) -> bool {
    icons::path(name).is_some() || body(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stand_in_is_a_complete_svg() {
        for n in NAMES {
            let d = std::str::from_utf8(data(n).unwrap()).unwrap();
            assert!(d.starts_with("<svg") && d.ends_with("</svg>"), "{n}");
            assert!(d.contains("currentColor"), "{n} must take the text colour");
            assert!(!d.contains("var("), "{n}: usvg ignores CSS variables");
        }
        assert!(exists("paperclip") && exists("check"), "stand-ins and kit icons both resolve");
        assert!(!exists("no-such-glyph"));
    }
}
