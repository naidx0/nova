//! This machine's peer key in the OS credential store (`seq_peer::id::KeyVault`), through `seq-vault`: Windows
//! Credential Manager (a generic credential `Sequence peer key/<label>` holding the 32-byte seed), the macOS Keychain
//! (service `Sequence peer key`, account `<label>`), the Secret Service on Linux and the BSDs. In the app never a file
//! (only `seq-node` on a server with no credential store keeps it in a file its user alone can read, [`super::keyfile::FileVault`]), a
//! log or the wire; a throwaway debug profile (`SEQUENCE_DEBUG_PROFILE`) gets its own test key in the profile instead. Only
//! items under that name are read or written; nothing else in the store is listed or opened. Where no store can keep it
//! (a Linux session with no Secret Service running, say), every call fails with the reason and the app keeps peer
//! chats off (the commands say "not connected yet: <why>").
use seq_peer::id::KeyVault;

pub use seq_vault::{valid_label, TARGET_PREFIX};

/// The OS credential store.
pub struct OsVault;

impl KeyVault for OsVault {
    fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String> {
        seq_vault::load(label).map_err(|e| e.to_string())
    }
    fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String> {
        seq_vault::store(label, seed).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_one_plain_word_so_no_target_reaches_another_programs_credentials() {
        assert!(valid_label("machine"));
        assert!(valid_label(seq_peer::id::MACHINE_KEY_LABEL));
        for bad in [
            "",
            "../x",
            "a/b",
            "machine*",
            "Claude Code-credentials",
            &"x".repeat(33),
        ] {
            assert!(!valid_label(bad), "{bad:?}");
            assert_eq!(OsVault.load(bad).unwrap_err(), "not a key label", "{bad:?}");
            assert!(OsVault.store(bad, &[0; 32]).is_err(), "{bad:?}");
        }
    }

    /// The glue never opens a file or a vendor's credential: a scan of this module's own source (a planted line is
    /// found, as the positive control). The stores themselves are scanned in seq-vault
    /// (`the_stores_touch_only_their_own_items`), where the target-building moved.
    #[test]
    fn the_vault_touches_only_its_own_targets() {
        let src = include_str!("vault.rs");
        let body = src.split("#[cfg(test)]").next().unwrap();
        let bad = |s: &str| {
            [
                "std::fs",
                "File::",
                "CredEnumerate",
                ".credentials.json",
                "auth.json",
                "oauth_creds",
            ]
            .into_iter()
            .filter(|b| s.contains(b))
            .count()
        };
        assert_eq!(bad(body), 0);
        assert_eq!(bad("let x = std::fs::read(\"auth.json\");"), 2);
        // Every call goes through seq-vault's label check and naming.
        assert_eq!(body.matches("seq_vault::load(label)").count(), 1);
        assert_eq!(body.matches("seq_vault::store(label, seed)").count(), 1);
    }
}
