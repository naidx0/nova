//! Where Nova keeps what is secret, one place for all of it: the key store of the system, on a Mac a file that only its
//! chip opens, and the same on a Linux without a key store, readable for this user alone. Beside it the seal for what even
//! other programs of the same person are not to read.

#[cfg(target_os = "macos")]
mod chip;
#[cfg(target_os = "macos")]
mod file;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod older;
mod seal;
#[cfg(windows)]
mod store;
#[cfg(target_os = "macos")]
mod theirs;

#[cfg(target_os = "macos")]
pub use chip::Chip;
#[cfg(target_os = "macos")]
pub use file::SystemKeys;
#[cfg(target_os = "linux")]
pub use linux::{Lies, SystemKeys, Went};
pub use seal::{Key, Lock, by_chance, unwraps, wraps};
#[cfg(windows)]
pub use store::SystemKeys;
#[cfg(target_os = "macos")]
pub use theirs::{No, opens_theirs};
use zeroize::Zeroizing;

/// Where they lie, as a person finds it there. A Mac has a file of Nova's for it, and not its keychain.
#[cfg(target_os = "macos")]
mod says {
    pub const PLACE: &str = "a file only this Mac can read";
    pub const NO_ANSWER: &str = "Nova couldn't open the file with its saved passwords.";
    pub const NO_ROOM: &str = "Nova couldn't save it on this Mac.";
}
#[cfg(windows)]
mod says {
    pub const PLACE: &str = "Windows Credential Manager";
    pub const NO_ANSWER: &str = "Windows Credential Manager isn't responding.";
    pub const NO_ROOM: &str = "Windows Credential Manager couldn't save it.";
}
#[cfg(not(any(target_os = "macos", windows)))]
mod says {
    pub const PLACE: &str = "this computer's credential store";
    pub const NO_ANSWER: &str = "This computer's credential store isn't responding.";
    pub const NO_ROOM: &str = "This computer's credential store couldn't save it.";
}
pub use says::{NO_ANSWER, NO_ROOM, PLACE};
/// Only on Linux: there nobody may be signed in who could open it.
pub const SHUT: &str = "This computer's credential store is locked.";
/// The system would ask the person for it after each update of Nova, so Nova does not ask for it at all.
pub const OLDER: &str =
    "An older version of Nova saved this in your Mac's keychain, which will ask you once before opening it.";

/// Where secrets lie. An error is one sentence for the person and holds nothing of them.
pub trait Keys: Send + Sync {
    /// So many bytes fit into one entry.
    fn room(&self) -> usize {
        usize::MAX
    }
    fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String>;
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String>;
    /// All of them at once, where that is one file and not many. Gives those that had no room, by their place in `all`: the
    /// others are there. An error: none is.
    fn write_all(&self, all: &[(String, Zeroizing<Vec<u8>>)]) -> Result<Vec<usize>, String> {
        let (mut lost, mut first) = (vec![], None);
        for (n, (of, bytes)) in all.iter().enumerate() {
            if let Err(why) = self.write(of, bytes) {
                lost.push(n);
                first.get_or_insert(why);
            }
        }
        first.filter(|_| lost.len() == all.len()).map_or(Ok(lost), Err)
    }
    /// Also right when it is not there.
    fn remove(&self, of: &str) -> Result<(), String>;
}
