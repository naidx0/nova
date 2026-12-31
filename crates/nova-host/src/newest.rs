//! Bringing this computer to the newest Nova when its person says so at another one of theirs.

use std::{path::Path, process::Command};

/// The program for this folder of work. `true`: the person pressed it. `false`: it only says how far it is.
pub type Brings = fn(&Path, bool) -> Command;
