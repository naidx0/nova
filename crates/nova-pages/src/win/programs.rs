//! Where a browser is and its own sign.

use std::path::{Path, PathBuf};

use crate::programs::Sign;

pub fn place(_browser: &str) -> Option<PathBuf> {
    None
}

pub fn sign(_program: &Path, _side: u32) -> Option<Sign> {
    None
}
