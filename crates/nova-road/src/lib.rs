//! A checked door at the host and the road a window uses to reach it.
#![forbid(unsafe_code)]

mod dial;
mod exchange;
#[cfg(not(target_arch = "wasm32"))]
mod keys;
#[cfg(not(target_arch = "wasm32"))]
mod removal;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub use keys::SystemStore;
#[cfg(not(target_arch = "wasm32"))]
pub use keys::{Identity, KeyStore, Peer};

mod wire;
pub use iroh::{EndpointId, RelayMode};
pub use wire::ALPN;
#[cfg(not(target_arch = "wasm32"))]
mod access;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use access::{DEVICE_CODE, Invitation, Path, ROOM_CODE};
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Device, Door, Road};
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
mod control;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub use control::{Control, host, host_by};

#[cfg(any(test, target_arch = "wasm32"))]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::Browser;
#[cfg(target_arch = "wasm32")]
mod dispatch;
#[cfg(target_arch = "wasm32")]
mod tab;
#[cfg(target_arch = "wasm32")]
mod worker;
