//! Real engines, windows and devices on a network that exists only here, below QUIC. `nova-play` plays its days on the same.
#![forbid(unsafe_code)]

#[cfg(test)]
mod awake;
mod company;
mod devices;
#[cfg(test)]
mod endings;
mod net;
mod play;
mod window;
