//! A shell on a real pseudo terminal, its screen with the history, and the small difference between two states of it.
//!
//! `pty` starts the program, `screen` is what it drew, `copy` is what a window has of that. Nothing here knows of hosts
//! or connections.
//!
//! The screen is `alacritty_terminal` (Apache-2.0): small, kept up, right about the many old sequences, builds on stable
//! Rust, and it says which rows changed. The other ways: `vt100` knows no wrapping anew and few modes; Tern's own
//! needs nightly; writing one is weeks of old sequences. What it does not do well enough is history: 24 bytes for each
//! cell are 290 MB for 100,000 rows of 120. So rows are taken out of it as they leave the screen and kept as letters
//! (`history`), and `scan` finds the few sequences that it passes over.

mod copy;
mod history;
pub mod pty;
mod redraw;
mod row;
mod scan;
mod screen;

pub use copy::{Copy, Found};
pub use history::ROWS;
pub use row::words;
pub use screen::{Screen, Seen, palette, sane};
