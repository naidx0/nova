//! Peer chats in the app (docs/PEER-CHATS-PLAN.md slices 6 and 7): persistence, the glue on top of `seq-peer`, the
//! network behind a trait, and the Tauri commands and events (`commands.rs`). The glue is always built and holds no
//! network code; the iroh transport is the `peers` cargo feature (`iroh_net.rs`). Without it the commands answer
//! "not connected yet" and the UI says so.
pub mod blob_store;
pub mod commands;
pub mod connect;
pub mod corpus;
pub mod devices;
pub mod env;
pub mod git;
pub mod github_friend;
pub mod github_link;
pub mod host;
mod host_move;
mod jobs;
pub mod keyfile;
mod leave;
pub mod machine;
pub mod mailbox;
pub mod mailbox_net;
pub mod net;
mod ops;
pub mod runner;
pub mod sanitize;
pub mod session;
pub mod session_bench;
pub mod store;
pub mod sync;
mod teams;
pub mod thread_files;
pub mod vault;
pub mod views;
pub mod watch;
pub mod ws_invites;
pub mod ws_net;

#[cfg(feature = "peers")]
pub mod iroh_net;
#[cfg(any(test, all(debug_assertions, feature = "local-relay-ca")))]
pub mod relay_root;

pub use machine::{Machine, PeersSettings, RedeemTicket, Redeemed, RelaysSetting, RunRequest};
pub use ops::{NOT_CONNECTED, RELAY_WAIT};
/// The risk notice a person accepts before peer chats start (shown verbatim; the consent is bound to it).
pub use seq_peer::consent::RISK_NOTICE;
/// The remote-read wire types the commands and the Devices card speak (617).
pub use seq_peer::id::KeyId;
pub use seq_peer::read::{ReadReply, ReadScope, ReadWant};

// Check under the same store lock that reads the handoff or binds the room.
fn check_shareable(store: &sequence_core::Store, thread: i64) -> crate::R<()> {
    if store.imported_key(thread).map_err(crate::e)?.is_some() {
        return Err("Imported threads stay on this computer".into());
    }
    Ok(())
}

// Project imports belong to the authenticated desktop and cannot be forwarded by any peer.
fn check_remote_method(method: &str) -> crate::R<()> {
    if method.starts_with("history.") {
        return Err("Project history is local to this computer".into());
    }
    Ok(())
}

/// Helpers for tests (the app itself never uses them): a key vault in memory, never on disk.
pub mod testing {
    use seq_peer::id::KeyVault;
    use sequence_core::sync::Mutex;
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct MemVault(Mutex<HashMap<String, [u8; 32]>>);

    impl KeyVault for MemVault {
        fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String> {
            Ok(self
                .0
                .lock()
                .map_err(|e| e.to_string())?
                .get(label)
                .copied())
        }
        fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String> {
            self.0
                .lock()
                .map_err(|e| e.to_string())?
                .insert(label.into(), *seed);
            Ok(())
        }
    }
}

#[cfg(test)]
mod session_contract {
    #[test]
    fn expired_people_are_absent() {
        assert!(super::session::present(100, 101));
        assert!(!super::session::present(100, 10100));
    }
}
