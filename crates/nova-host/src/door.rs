//! The door for other programs on this computer.

use crate::tools::{marked, plain};

/// Words of another program as an agent gets to read them.
pub fn quoted(name: &str, text: &str) -> String {
    marked("message", &format!("the program {}", plain(name)), text)
}
