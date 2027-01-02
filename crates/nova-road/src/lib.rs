//! A checked door at the host and the road a window uses to reach it.
#![forbid(unsafe_code)]

mod dial;
mod exchange;
#[cfg(not(target_arch = "wasm32"))]
mod keys;
#[cfg(not(target_arch = "wasm32"))]
mod removal;
#[cfg(not(target_arch = "wasm32"))]
pub use keys::{Identity, KeyStore, Peer, SystemStore};

/// What each line of Nova is set to. The tests bring such lines to their end in every order.
#[doc(hidden)]
pub use dial::limits;
pub use exchange::Unpaired;
mod stands;
mod wire;
pub use iroh::{EndpointId, RelayMode, RelayUrl};
pub use wire::ALPN;
#[cfg(not(target_arch = "wasm32"))]
mod access;
#[cfg(not(target_arch = "wasm32"))]
mod log;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use access::{DEVICE_CODE, Invitation, Invited, Path, ROOM_CODE};
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Device, Door, Road};
#[cfg(not(target_arch = "wasm32"))]
mod words;
#[cfg(not(target_arch = "wasm32"))]
pub use words::{MANY, NoWords, Words};
#[cfg(not(target_arch = "wasm32"))]
mod control;
#[cfg(not(target_arch = "wasm32"))]
pub use control::{Control, Shown, host, host_by, host_relayed};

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
