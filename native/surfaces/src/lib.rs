//! nova-surfaces: the coding surfaces' heavy back ends, each behind a cargo feature so the base
//! app stays lean.

#[cfg(feature = "terminal")]
pub mod terminal;

#[cfg(feature = "webview")]
pub mod webview;
