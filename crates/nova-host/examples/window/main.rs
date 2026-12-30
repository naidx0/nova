//! By hand: a real agent works in a window that is lent to it, in the real host.
//!
//!     python tools/real.py -- <target>/debug/examples/window.exe <a program's window by its name> <what to do in it>
//!
//! An empty folder and one short turn. It prints what the agent wrote, what the window answered and how long that took,
//! nothing about the program or its sign-in.
#![allow(clippy::unwrap_used)]

#[cfg(any(windows, target_os = "macos"))]
mod real;
#[cfg(any(windows, target_os = "macos"))]
use real::main;

/// Linux has no such windows. The program is there all the same, or no test of this crate would build without a word more.
#[cfg(not(any(windows, target_os = "macos")))]
fn main() {}
