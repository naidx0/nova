//! nova-kit: the Pilots design system in GPUI.
//!
//! Tokens (`theme`), type (`typeface`), spacing and units (`units`), motion (`motion`), icons and
//! pilot marks (`icons`), the optical centring helper (`center`) and the controls from
//! `docs/redesign/COMPONENTS.md` (`controls`). Every number is copied from `docs/redesign/TOKENS.md`
//! or measured on the reference PNGs; a value nobody measured is marked TODO.

pub mod assets;
pub mod catalog;
pub mod center;
pub mod controls;
pub mod frame_cache;
pub mod glass;
pub mod icons;
pub mod keys;
pub mod logos;
pub mod markdown;
pub mod marks;
pub mod motion;
pub mod overlays;
pub mod platform;
pub mod project_tile;
pub mod scroll;
pub mod selectable;
pub mod sky;
pub mod theme;
pub mod typeface;
pub mod units;

pub use assets::Assets;
pub use center::{centered, snap};
pub use icons::{icon, mark, Mark};
pub use keys::shortcut;
pub use icons::{live_mark, MarkState};
pub use theme::{ActiveTheme, Mode, Theme};
pub use typeface::{label, mono, Role};
pub use units::{u, zoom};

use gpui::App;

/// Registers the embedded fonts and installs the light theme. Call once at startup.
pub fn init(cx: &mut App) {
    typeface::register(cx);
    theme::init(cx);
    controls::text_area::bind_keys(cx);
    controls::composer::bind_keys(cx);
    selectable::bind_keys(cx);
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(
    b: &[u8],
) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(
    s: &str,
) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
