//! The living picture of a window on a Mac, looked at in the place where it lies. Both windows belong to this program and lie
//! below the desktop, so nobody sees them and the system lets it look without asking anybody.
#![cfg_attr(not(target_os = "macos"), allow(unused, reason = "there is nothing to run elsewhere"))]

#[cfg(target_os = "macos")]
mod live;

fn main() {
    #[cfg(target_os = "macos")]
    live::main();
}
