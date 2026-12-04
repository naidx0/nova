//! `seq-node`: run this computer as a linked environment with no window. See `seq_shell::node`.
//!
//! ```text
//! seq-node --work <folder> [--name <this computer's name>] [--relays public|off|<url>,...] [--join <code> | --github]
//!          --accept-notice
//! ```
//! Run it once in a terminal to link (it shows a device code and asks for your yes, or with `--github` signs in to your
//! GitHub account and links to your computers signed in to it), then keep it running as a service.
// A shipped build never has seq-vault's test switch, which keeps secrets in a throwaway store (CONTRIBUTING.md).
#[cfg(not(debug_assertions))]
const _: () = assert!(
    !seq_vault::TEST_SWITCH,
    "a release build linked seq-vault's test switch (`testing`, a dev-dependency feature)"
);
// Nor trusts a run's own relay root (seq-peer's `local-relay-ca`, debug builds only).
#[cfg(not(debug_assertions))]
const _: () = assert!(
    !seq_shell::LOCAL_RELAY_CA,
    "a release build linked seq-peer's `local-relay-ca`"
);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = seq_shell::node::run(&args, |_| {}) {
        eprintln!("seq-node: {e}");
        std::process::exit(2);
    }
}
