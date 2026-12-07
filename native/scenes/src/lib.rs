//! nova-scenes: the app's root view on fixture data, its pages, and the scene registry that maps
//! each reference PNG id to a route, theme, chrome and canvas size so `sequence --scene` can render
//! it offscreen.

pub mod chat;
pub mod computers;
mod copy_rules;
pub mod fixtures;
mod nova;
pub mod pages;
pub mod people;
pub mod pictures;
pub mod project;
pub mod real;
#[cfg(any(test, feature = "catalog"))]
pub mod registry;
pub mod seen;
pub mod takeover;

pub use nova::{decode_route, encode_route, folds, launch_appearance, launch_drawn, launch_restoring, launch_route, launch_watch, page_renders, Nova, SceneFlags};
#[cfg(any(test, feature = "catalog"))]
pub use registry::{find, Scene, SCENES};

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
