//! This machine's own secrets in the OS credential store, never in a file: the peer chats' machine key (a 32-byte
//! seed, `seq_peer::id::KeyVault` in the app).
//!
//! - **Windows**: Credential Manager, a generic credential `Sequence peer key/<label>` (user name `Sequence`).
//! - **macOS**: the login Keychain, a generic password with service `Sequence peer key` and account `<label>`.
//! - **Linux and the BSDs**: the Secret Service (GNOME Keyring, KWallet, KeePassXC), an item labelled
//!   `Sequence peer key (<label>)` with the attributes `application = sequence`, `service = Sequence peer key`,
//!   `account = <label>`, over an encrypted session. Without a Secret Service running (a headless session, a minimal
//!   desktop) every call fails with [`NO_SECRET_SERVICE`] and the app keeps peer chats off: there is no file fallback.
//!
//! Connector secrets (Settings > Connectors: an MCP server's tokens, API keys and header values) live beside it under
//! their own name, [`CONNECTOR_SERVICE`], one item per connector and key (`Sequence connector/<id>/<key>`), through
//! [`connector_load`], [`connector_store`] and [`connector_delete`]. So does each connector's whole launch spec (its
//! command line or address, as JSON, key [`CONNECTOR_SPEC_KEY`]): nothing decides which part of it is a secret. The
//! app's database keeps only the key names, the command's file name and the address's host.
//!
//! Only items under those names are ever read or written; nothing else in a store is listed, searched or opened
//! (AGENTS.md "Vendor terms": no vendor's credential is touched). A label is one short plain word, so no name built from it can
//! reach another program's item. [`Store`] puts the label rules, the name and the key length above each system's store,
//! so they are tested everywhere with [`MemStore`], and the mapping of each system's errors is plain functions
//! ([`map`]) tested everywhere too.
//!
//! **A debug profile never reaches the OS store.** Every call goes through one switch, [`default_store`]: with
//! [`DEBUG_PROFILE_VAR`] set (scripts/drive.mjs, `verify real`, the app's debug hook, and every seqd such an app starts,
//! which inherit it) the secrets live in the profile's test-only file store ([`ProfileStore`]); a debug run that names
//! no usable profile fails closed; only a normal run uses the OS store ([`backend_for`]). The OS store is private to
//! this crate, and `crates/seq-guards/tests/vault_isolation.rs` fails if any code reaches an OS credential API around
//! the switch. A test build (the `testing` feature) never reaches it either (`src/test_switch.rs`).
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

mod profile;
pub use profile::ProfileStore;
#[cfg(any(test, feature = "testing"))]
pub mod test_switch;

/// Whether this build has the test switch ([`test_switch`]): only a test build. A shipped binary asserts it is off.
pub const TEST_SWITCH: bool = cfg!(any(test, feature = "testing"));

/// The name every item is kept under (the macOS service, the Secret Service attribute, the Windows target's prefix).
pub const SERVICE: &str = "Sequence peer key";
/// The Windows target of a label: this prefix and the label.
pub const TARGET_PREFIX: &str = "Sequence peer key/";
/// The Secret Service attribute that says the item is Sequence's.
pub const APPLICATION: &str = "sequence";
pub const KEY_LEN: usize = 32;
/// The name connector secrets are kept under, and the Windows target's prefix for them.
pub const CONNECTOR_SERVICE: &str = "Sequence connector";
pub const CONNECTOR_PREFIX: &str = "Sequence connector/";
/// The longest secret read back (Windows' own limit for a generic credential's blob, CRED_MAX_CREDENTIAL_BLOB_SIZE).
pub const MAX_SECRET: usize = 2560;
/// The longest secret key name (an environment variable or an HTTP header name).
pub const MAX_KEY_NAME: usize = 64;
pub const MAX_LABEL: usize = 32;
/// How long the Secret Service may wait for the person to unlock the keyring before the call fails (closed).
pub const UNLOCK_WAIT_SECS: u64 = 60;

/// What the app says when Linux has no Secret Service.
pub const NO_SECRET_SERVICE: &str = "no Secret Service is running in this session (GNOME Keyring, KWallet, or \
     KeePassXC with its Secret Service on): peer chats need one to keep this machine's key, and stay off without it \
     (the key is never kept in a file)";

/// A label is one short plain word, so a name never reaches another program's credentials.
pub fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_LABEL
        && label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Where a label's secret lives, in each store's terms. Built only by [`name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// Windows: the generic credential's target.
    pub target: String,
    /// macOS and the Secret Service: the service, and the account (the label).
    pub service: &'static str,
    pub account: String,
    /// The Secret Service: the item's label, as the keyring app shows it.
    pub display: String,
}

pub fn name(label: &str) -> Result<Name, VaultError> {
    if !valid_label(label) {
        return Err(VaultError::BadLabel);
    }
    Ok(Name {
        target: format!("{TARGET_PREFIX}{label}"),
        service: SERVICE,
        account: label.to_string(),
        display: format!("{SERVICE} ({label})"),
    })
}

/// A connector secret's key name (an environment variable or a header): letters, digits, `-` and `_`.
pub fn valid_key_name(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_NAME
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The one connector item that is no env or header name: how its server starts (`sequence_core::connectors::LAUNCH_KEY`).
/// `@` is in no key name ([`valid_key_name`]), so no secret can be kept under it or be sent as it.
pub const CONNECTOR_SPEC_KEY: &str = "@spec";

/// Where one connector secret lives: connector `id` (a label) and `key` (an env or header name, or
/// [`CONNECTOR_SPEC_KEY`]).
pub fn connector_name(id: &str, key: &str) -> Result<Name, VaultError> {
    if !valid_label(id) || !(valid_key_name(key) || key == CONNECTOR_SPEC_KEY) {
        return Err(VaultError::BadLabel);
    }
    Ok(Name {
        target: format!("{CONNECTOR_PREFIX}{id}/{key}"),
        service: CONNECTOR_SERVICE,
        account: format!("{id}/{key}"),
        display: format!("{CONNECTOR_SERVICE} ({id} {key})"),
    })
}

/// Why the store could not do it. Every one leaves peer chats off (fail closed); the text says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    BadLabel,
    /// No credential store this app can use here (no Secret Service, no keychain for this user, no logon session).
    NoStore(String),
    /// The store is locked and could not ask, or the person did not unlock it.
    Locked(String),
    /// The person or the system refused access.
    Denied(String),
    /// What is stored under the name is not a 32-byte key.
    NotAKey,
    /// The store answered something else.
    Failed(String),
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultError::BadLabel => f.write_str("not a key label"),
            VaultError::NotAKey => f.write_str("the stored peer key is not a key"),
            VaultError::NoStore(w)
            | VaultError::Locked(w)
            | VaultError::Denied(w)
            | VaultError::Failed(w) => f.write_str(w),
        }
    }
}

impl std::error::Error for VaultError {}

/// One store: get and put one secret by its name.
pub trait Store {
    fn get(&self, name: &Name) -> Result<Option<Vec<u8>>, VaultError>;
    fn put(&self, name: &Name, secret: &[u8]) -> Result<(), VaultError>;
    /// Remove the item under `name`; no item there is not an error.
    fn delete(&self, name: &Name) -> Result<(), VaultError>;
}

/// Marks a throwaway debug profile (an absolute folder). Set, no secret is read from, written to or deleted from the OS
/// credential store: they live in `<profile>/test-only-vault` ([`ProfileStore`]).
pub const DEBUG_PROFILE_VAR: &str = "SEQUENCE_DEBUG_PROFILE";
/// The debug hook's port. Set without a profile, every call fails closed (it never falls back to the OS store).
pub const DEBUG_PORT_VAR: &str = "SEQUENCE_DEBUG_PORT";
/// The test-only store's folder inside a debug profile.
pub const PROFILE_DIR: &str = profile::DIR;

/// Where this process keeps secrets ([`backend_for`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    /// The OS credential store: a normal run of the app or seqd.
    Os,
    /// A debug profile's test-only file store, in this folder.
    Profile(PathBuf),
    /// A debug run that names no usable profile: every call fails with this reason.
    Refused(String),
}

/// The backend for the two debug variables' values (pure, so every rule is tested without the environment). Either one
/// present, even empty, makes this a debug run, which never reaches the OS store: an absolute profile folder gets its
/// test-only store, anything else is refused. `SEQUENCE_DATA` is not a signal: it is also how a person runs a second
/// copy of the app, whose secrets belong in the OS store.
pub fn backend_for(profile: Option<&OsStr>, port: Option<&OsStr>) -> Backend {
    match (profile.map(Path::new), port) {
        (Some(p), _) if p.is_absolute() => Backend::Profile(p.join(PROFILE_DIR)),
        (Some(p), _) => Backend::Refused(format!(
            "{DEBUG_PROFILE_VAR} ({}) is not an absolute folder: a debug run keeps no secret in the OS credential store",
            p.display()
        )),
        (None, Some(_)) => Backend::Refused(format!(
            "{DEBUG_PORT_VAR} is set without {DEBUG_PROFILE_VAR}: a debug run keeps no secret in the OS credential store"
        )),
        (None, None) => Backend::Os,
    }
}

/// This process's backend, from its environment (read on every call: the app's debug hook sets the profile first).
pub fn backend() -> Backend {
    let b = backend_for(
        std::env::var_os(DEBUG_PROFILE_VAR).as_deref(),
        std::env::var_os(DEBUG_PORT_VAR).as_deref(),
    );
    #[cfg(any(test, feature = "testing"))]
    let b = test_switch::choose(
        b,
        std::env::var_os(test_switch::OS_KEYRING_VAR).as_deref(),
        test_switch::profile,
    );
    b
}

/// The isolation switch. `os` is the OS store in [`default_store`] (its only construction); a test puts a recording
/// store there to prove that a debug profile never reaches it.
struct Switch<O> {
    backend: Backend,
    os: O,
}

impl<O: Store> Switch<O> {
    fn new(backend: Backend, os: O) -> Self {
        Switch { backend, os }
    }

    fn with<T>(
        &self,
        f: impl FnOnce(&dyn Store) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        match &self.backend {
            Backend::Os => f(&self.os),
            Backend::Profile(dir) => f(&ProfileStore::new(dir.clone())),
            Backend::Refused(why) => Err(VaultError::NoStore(why.clone())),
        }
    }
}

impl<O: Store> Store for Switch<O> {
    fn get(&self, name: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        self.with(|s| s.get(name))
    }
    fn put(&self, name: &Name, secret: &[u8]) -> Result<(), VaultError> {
        self.with(|s| s.put(name, secret))
    }
    fn delete(&self, name: &Name) -> Result<(), VaultError> {
        self.with(|s| s.delete(name))
    }
}

/// This process's secret store: the OS credential store for a normal run, the profile's test-only store under a debug
/// profile ([`backend`]). Every caller outside this crate that keeps a real secret takes its store from here.
pub fn default_store() -> Box<dyn Store + Send + Sync> {
    Box::new(Switch::new(backend(), OsStore))
}

/// A connector's secret, if one is kept (text: a token, a key, a header value).
pub fn connector_load_from(
    store: &dyn Store,
    id: &str,
    key: &str,
) -> Result<Option<String>, VaultError> {
    let n = connector_name(id, key)?;
    match store.get(&n)? {
        None => Ok(None),
        Some(v) => String::from_utf8(v)
            .map(Some)
            .map_err(|_| VaultError::Failed("the stored connector secret is not text".into())),
    }
}

/// Keep a connector's secret (replacing what was there): 1 to [`MAX_SECRET`] bytes.
pub fn connector_store_in(
    store: &dyn Store,
    id: &str,
    key: &str,
    secret: &str,
) -> Result<(), VaultError> {
    let n = connector_name(id, key)?;
    if secret.is_empty() || secret.len() > MAX_SECRET {
        return Err(VaultError::Failed(format!(
            "a connector secret is 1 to {MAX_SECRET} bytes"
        )));
    }
    store.put(&n, secret.as_bytes())
}

pub fn connector_delete_in(store: &dyn Store, id: &str, key: &str) -> Result<(), VaultError> {
    store.delete(&connector_name(id, key)?)
}

/// This process's store ([`default_store`]: the OS credential store, or a debug profile's test-only store).
pub fn connector_load(id: &str, key: &str) -> Result<Option<String>, VaultError> {
    connector_load_from(&*default_store(), id, key)
}
pub fn connector_store(id: &str, key: &str, secret: &str) -> Result<(), VaultError> {
    connector_store_in(&*default_store(), id, key, secret)
}
pub fn connector_delete(id: &str, key: &str) -> Result<(), VaultError> {
    connector_delete_in(&*default_store(), id, key)
}

/// The key under `label`, if there is one.
pub fn load_from(store: &dyn Store, label: &str) -> Result<Option<[u8; KEY_LEN]>, VaultError> {
    let n = name(label)?;
    match store.get(&n)? {
        None => Ok(None),
        Some(v) if v.len() == KEY_LEN => {
            let mut k = [0u8; KEY_LEN];
            k.copy_from_slice(&v);
            Ok(Some(k))
        }
        Some(_) => Err(VaultError::NotAKey),
    }
}

/// Keep `seed` under `label` (replacing what was there).
pub fn store_in(store: &dyn Store, label: &str, seed: &[u8; KEY_LEN]) -> Result<(), VaultError> {
    let n = name(label)?;
    store.put(&n, seed)
}

/// This process's store ([`default_store`]: the OS credential store, or a debug profile's test-only store).
pub fn load(label: &str) -> Result<Option<[u8; KEY_LEN]>, VaultError> {
    load_from(&*default_store(), label)
}

pub fn store(label: &str, seed: &[u8; KEY_LEN]) -> Result<(), VaultError> {
    store_in(&*default_store(), label, seed)
}

/// A store in memory, for tests: it records every name it was asked for.
#[derive(Default)]
pub struct MemStore {
    items: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<Name>>,
}

impl MemStore {
    /// Every name a call reached the store with.
    pub fn asked(&self) -> Vec<Name> {
        self.asked.lock().map(|a| a.clone()).unwrap_or_default()
    }

    /// Put raw bytes under a name (a test's broken or foreign item).
    pub fn plant(&self, name: &Name, bytes: &[u8]) {
        if let Ok(mut m) = self.items.lock() {
            m.insert(name.target.clone(), bytes.to_vec());
        }
    }
}

impl Store for MemStore {
    fn get(&self, name: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        self.asked
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .push(name.clone());
        Ok(self
            .items
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .get(&name.target)
            .cloned())
    }

    fn put(&self, name: &Name, secret: &[u8]) -> Result<(), VaultError> {
        self.asked
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .push(name.clone());
        self.items
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .insert(name.target.clone(), secret.to_vec());
        Ok(())
    }

    fn delete(&self, name: &Name) -> Result<(), VaultError> {
        self.asked
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .push(name.clone());
        self.items
            .lock()
            .map_err(|_| VaultError::Failed("poisoned".into()))?
            .remove(&name.target);
        Ok(())
    }
}

/// Each system's errors in the app's words. Plain functions over codes and names, so every one is tested on every
/// system; `Ok(None)` from a `*_get` mapping means "no item under that name".
pub mod map {
    use super::{VaultError, NO_SECRET_SERVICE};

    /// Windows: an HRESULT from CredReadW or CredWriteW.
    pub fn win32(hresult: u32, writing: bool) -> Result<Option<Vec<u8>>, VaultError> {
        match hresult {
            // ERROR_NOT_FOUND
            0x8007_0490 if !writing => Ok(None),
            // ERROR_NO_SUCH_LOGON_SESSION: a service account or a session without a profile.
            0x8007_0520 => Err(VaultError::NoStore(
                "Windows Credential Manager is not available in this session".into(),
            )),
            // ERROR_ACCESS_DENIED
            0x8007_0005 => Err(VaultError::Denied(
                "Windows Credential Manager refused access".into(),
            )),
            _ if writing => Err(VaultError::Failed(format!(
                "the credential store did not keep the key (0x{hresult:08x})"
            ))),
            _ => Err(VaultError::Failed(format!(
                "the credential store did not answer (0x{hresult:08x})"
            ))),
        }
    }

    /// macOS: an `OSStatus` from the Keychain.
    pub fn os_status(code: i32) -> Result<Option<Vec<u8>>, VaultError> {
        match code {
            // errSecItemNotFound
            -25300 => Ok(None),
            // errSecInteractionNotAllowed: locked, and it may not ask now.
            -25308 => Err(VaultError::Locked(
                "the login keychain is locked and cannot ask now: unlock it, then open peer chats again".into(),
            )),
            // errSecUserCanceled
            -128 => Err(VaultError::Denied(
                "access to the keychain was declined".into(),
            )),
            // errSecAuthFailed
            -25293 => Err(VaultError::Denied(
                "the keychain did not accept the password".into(),
            )),
            // errSecNotAvailable, errSecNoSuchKeychain, errSecMissingEntitlement
            -25291 | -25294 | -34018 => Err(VaultError::NoStore(
                "no keychain is available for this user".into(),
            )),
            c => Err(VaultError::Failed(format!(
                "the keychain did not answer (OSStatus {c})"
            ))),
        }
    }

    /// The Secret Service: a D-Bus error by its name.
    pub fn dbus(name: Option<&str>, message: Option<&str>) -> VaultError {
        let name = name.unwrap_or_default();
        let gone = [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.NoServer",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.DBus.Error.FileNotFound",
            "org.freedesktop.DBus.Error.NotSupported",
            "org.freedesktop.DBus.Error.Disconnected",
            "org.freedesktop.DBus.Error.UnknownObject",
            "org.freedesktop.DBus.Error.UnknownMethod",
        ];
        if gone.contains(&name) || name.starts_with("org.freedesktop.DBus.Error.Spawn.") {
            return VaultError::NoStore(NO_SECRET_SERVICE.into());
        }
        match name {
            "org.freedesktop.Secret.Error.IsLocked" => VaultError::Locked(LOCKED.into()),
            "org.freedesktop.DBus.Error.AccessDenied" => {
                VaultError::Denied("the keyring refused access".into())
            }
            _ => VaultError::Failed(format!(
                "the keyring did not answer ({name}: {})",
                message.unwrap_or_default()
            )),
        }
    }

    /// The person did not unlock the keyring (or it may not ask).
    pub const LOCKED: &str =
        "the keyring is locked and was not unlocked: unlock it, then open peer chats again";
}

/// This machine's credential store. Private: reached only through the switch ([`default_store`]).
struct OsStore;

#[cfg(windows)]
mod os {
    use super::{map, Name, VaultError, MAX_SECRET};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn get(n: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        let target = wide(&n.target);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `target` is a NUL-terminated UTF-16 string that outlives the call; `cred` receives a buffer the
        // system allocates, read below and released with CredFree.
        let read =
            unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut cred) };
        if let Err(e) = read {
            return map::win32(e.code().0 as u32, false);
        }
        // SAFETY: CredReadW succeeded, so `cred` points at a CREDENTIALW whose blob holds CredentialBlobSize bytes.
        let bytes = unsafe {
            let c = &*cred;
            let n = c.CredentialBlobSize as usize;
            let out = if n <= MAX_SECRET && !c.CredentialBlob.is_null() {
                std::slice::from_raw_parts(c.CredentialBlob, n).to_vec()
            } else {
                vec![]
            };
            CredFree(cred as *const _);
            out
        };
        Ok(Some(bytes))
    }

    pub fn put(n: &Name, secret: &[u8]) -> Result<(), VaultError> {
        let mut target = wide(&n.target);
        let mut user = wide("Sequence");
        let mut blob = secret.to_vec();
        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: every pointer in `cred` points at a live local buffer for the duration of the call.
        let r = unsafe { CredWriteW(&cred, 0) };
        blob.fill(0);
        r.map_err(|e| match map::win32(e.code().0 as u32, true) {
            Err(v) => v,
            Ok(_) => VaultError::Failed("the credential store did not keep the key".into()),
        })
    }

    pub fn delete(n: &Name) -> Result<(), VaultError> {
        let target = wide(&n.target);
        // SAFETY: `target` is a NUL-terminated UTF-16 string that outlives the call.
        match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(e) => map::win32(e.code().0 as u32, false).map(|_| ()),
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::{map, Name, VaultError};
    use security_framework::passwords::{
        delete_generic_password, generic_password, set_generic_password, PasswordOptions,
    };

    pub fn get(n: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        match generic_password(PasswordOptions::new_generic_password(n.service, &n.account)) {
            Ok(v) => Ok(Some(v)),
            Err(e) => map::os_status(e.code()),
        }
    }

    pub fn put(n: &Name, secret: &[u8]) -> Result<(), VaultError> {
        set_generic_password(n.service, &n.account, secret).map_err(|e| {
            match map::os_status(e.code()) {
                Err(v) => v,
                Ok(_) => VaultError::Failed("the keychain did not keep the key".into()),
            }
        })
    }

    pub fn delete(n: &Name) -> Result<(), VaultError> {
        match delete_generic_password(n.service, &n.account) {
            Ok(()) => Ok(()),
            Err(e) => map::os_status(e.code()).map(|_| ()),
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
mod os {
    use super::{map, Name, VaultError, APPLICATION, NO_SECRET_SERVICE, UNLOCK_WAIT_SECS};
    use dbus_secret_service::{EncryptionType, Error, SecretService};
    use std::collections::HashMap;

    fn err(e: Error) -> VaultError {
        match e {
            Error::Dbus(d) => map::dbus(d.name(), d.message()),
            Error::Unavailable => VaultError::NoStore(NO_SECRET_SERVICE.into()),
            Error::Locked | Error::Prompt => VaultError::Locked(map::LOCKED.into()),
            Error::NoResult => VaultError::NoStore(
                "the keyring has no default collection to keep the key in".into(),
            ),
            other => VaultError::Failed(format!("the keyring did not answer: {other}")),
        }
    }

    fn connect() -> Result<SecretService, VaultError> {
        SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, UNLOCK_WAIT_SECS)
            .map_err(err)
    }

    /// The attributes that name Sequence's item: searched with exactly these, never more widely.
    fn attributes(n: &Name) -> HashMap<&str, &str> {
        HashMap::from([
            ("application", APPLICATION),
            ("service", n.service),
            ("account", n.account.as_str()),
        ])
    }

    /// The one item under `n`, unlocked, if there is one (searched with exactly Sequence's attributes).
    fn find<'a>(
        ss: &'a SecretService,
        n: &Name,
    ) -> Result<Option<dbus_secret_service::Item<'a>>, VaultError> {
        let mut found = ss.search_items(attributes(n)).map_err(err)?;
        if found.unlocked.len() + found.locked.len() > 1 {
            return Err(VaultError::Failed(format!(
                "the keyring holds more than one \"{}\": remove the extra ones",
                n.display
            )));
        }
        let item = match (found.unlocked.pop(), found.locked.pop()) {
            (Some(i), _) => i,
            (None, Some(i)) => {
                i.unlock().map_err(err)?;
                i
            }
            (None, None) => return Ok(None),
        };
        Ok(Some(item))
    }

    pub fn get(n: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        let ss = connect()?;
        match find(&ss, n)? {
            Some(item) => item.get_secret().map(Some).map_err(err),
            None => Ok(None),
        }
    }

    pub fn delete(n: &Name) -> Result<(), VaultError> {
        let ss = connect()?;
        match find(&ss, n)? {
            Some(item) => item.delete().map_err(err),
            None => Ok(()),
        }
    }

    pub fn put(n: &Name, secret: &[u8]) -> Result<(), VaultError> {
        let ss = connect()?;
        let c = ss.get_default_collection().map_err(err)?;
        c.ensure_unlocked().map_err(err)?;
        c.create_item(
            &n.display,
            attributes(n),
            secret,
            true,
            "application/octet-stream",
        )
        .map(|_| ())
        .map_err(err)
    }
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
mod os {
    use super::{Name, VaultError};

    pub fn get(_: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        Err(VaultError::NoStore(
            "this system has no credential store Sequence can use".into(),
        ))
    }

    pub fn put(_: &Name, _: &[u8]) -> Result<(), VaultError> {
        Err(VaultError::NoStore(
            "this system has no credential store Sequence can use".into(),
        ))
    }

    pub fn delete(_: &Name) -> Result<(), VaultError> {
        Err(VaultError::NoStore(
            "this system has no credential store Sequence can use".into(),
        ))
    }
}

impl Store for OsStore {
    fn get(&self, name: &Name) -> Result<Option<Vec<u8>>, VaultError> {
        os::get(name)
    }
    fn put(&self, name: &Name, secret: &[u8]) -> Result<(), VaultError> {
        os::put(name, secret)
    }
    fn delete(&self, name: &Name) -> Result<(), VaultError> {
        os::delete(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAD: [&str; 8] = [
        "",
        "../x",
        "a/b",
        "machine*",
        "Claude Code-credentials",
        "a b",
        "\u{0}",
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ];

    #[test]
    fn labels_are_one_plain_word_and_a_bad_one_never_reaches_the_store() {
        assert!(valid_label("machine") && valid_label("peer-key_2"));
        let m = MemStore::default();
        for bad in BAD {
            assert!(!valid_label(bad), "{bad:?}");
            assert_eq!(name(bad), Err(VaultError::BadLabel));
            assert_eq!(load_from(&m, bad), Err(VaultError::BadLabel));
            assert_eq!(store_in(&m, bad, &[1; 32]), Err(VaultError::BadLabel));
            // The real store refuses it the same way, before any system call.
            assert_eq!(load(bad), Err(VaultError::BadLabel));
        }
        assert!(m.asked().is_empty(), "no call reached the store");
    }

    #[test]
    fn a_label_names_one_item_in_every_store() {
        let n = name("machine").unwrap();
        assert_eq!(n.target, "Sequence peer key/machine");
        assert_eq!((n.service, n.account.as_str()), (SERVICE, "machine"));
        assert_eq!(n.display, "Sequence peer key (machine)");
    }

    #[test]
    fn a_key_round_trips_and_anything_else_under_its_name_is_not_a_key() {
        let m = MemStore::default();
        assert_eq!(load_from(&m, "machine"), Ok(None));
        store_in(&m, "machine", &[7; 32]).unwrap();
        assert_eq!(load_from(&m, "machine"), Ok(Some([7; 32])));
        let n = name("machine").unwrap();
        for len in [0, 31, 33, 64] {
            m.plant(&n, &vec![1; len]);
            assert_eq!(load_from(&m, "machine"), Err(VaultError::NotAKey), "{len}");
        }
        assert!(m.asked().iter().all(|a| *a == n));
    }

    #[test]
    fn windows_errors_say_why() {
        assert_eq!(map::win32(0x8007_0490, false), Ok(None));
        assert!(matches!(
            map::win32(0x8007_0490, true),
            Err(VaultError::Failed(_))
        ));
        assert!(matches!(
            map::win32(0x8007_0520, false),
            Err(VaultError::NoStore(_))
        ));
        assert!(matches!(
            map::win32(0x8007_0005, true),
            Err(VaultError::Denied(_))
        ));
        let Err(VaultError::Failed(w)) = map::win32(0x8000_4005, false) else {
            panic!("not a failure")
        };
        assert!(w.contains("0x80004005"), "{w}");
    }

    #[test]
    fn keychain_errors_say_why() {
        assert_eq!(map::os_status(-25300), Ok(None));
        assert!(matches!(map::os_status(-25308), Err(VaultError::Locked(_))));
        assert!(matches!(map::os_status(-128), Err(VaultError::Denied(_))));
        assert!(matches!(map::os_status(-25293), Err(VaultError::Denied(_))));
        for c in [-25291, -25294, -34018] {
            assert!(
                matches!(map::os_status(c), Err(VaultError::NoStore(_))),
                "{c}"
            );
        }
        let Err(VaultError::Failed(w)) = map::os_status(-50) else {
            panic!("not a failure")
        };
        assert!(w.contains("-50"));
    }

    #[test]
    fn a_connector_secret_round_trips_under_its_own_name_and_is_deleted() {
        let m = MemStore::default();
        let n = connector_name("c-github", "GITHUB_TOKEN").unwrap();
        assert_eq!(n.target, "Sequence connector/c-github/GITHUB_TOKEN");
        assert_eq!(
            (n.service, n.account.as_str()),
            (CONNECTOR_SERVICE, "c-github/GITHUB_TOKEN")
        );
        assert_eq!(
            connector_load_from(&m, "c-github", "GITHUB_TOKEN"),
            Ok(None)
        );
        let long = "t".repeat(400);
        connector_store_in(&m, "c-github", "GITHUB_TOKEN", &long).unwrap();
        assert_eq!(
            connector_load_from(&m, "c-github", "GITHUB_TOKEN"),
            Ok(Some(long))
        );
        connector_delete_in(&m, "c-github", "GITHUB_TOKEN").unwrap();
        assert_eq!(
            connector_load_from(&m, "c-github", "GITHUB_TOKEN"),
            Ok(None)
        );
        // Deleting again is not an error; empty and oversized secrets are refused before the store.
        connector_delete_in(&m, "c-github", "GITHUB_TOKEN").unwrap();
        let before = m.asked().len();
        assert!(connector_store_in(&m, "c-github", "K", "").is_err());
        assert!(connector_store_in(&m, "c-github", "K", &"x".repeat(MAX_SECRET + 1)).is_err());
        assert_eq!(m.asked().len(), before);
        // A bad id or key never reaches the store.
        for (id, key) in [
            ("../x", "K"),
            ("c", "a b"),
            ("c", ""),
            ("c", "K/../x"),
            ("", "K"),
        ] {
            assert_eq!(
                connector_name(id, key),
                Err(VaultError::BadLabel),
                "{id} {key}"
            );
            assert_eq!(connector_load_from(&m, id, key), Err(VaultError::BadLabel));
            assert_eq!(connector_delete_in(&m, id, key), Err(VaultError::BadLabel));
        }
        assert_eq!(m.asked().len(), before);
        // Peer keys and connector secrets never share a name.
        assert_ne!(name("c-github").unwrap().target, n.target);
    }

    /// No Secret Service running, in each way D-Bus says it: the app says exactly that and stays off.
    #[test]
    fn secret_service_errors_say_why_and_a_missing_service_is_named() {
        for gone in [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.NoServer",
            "org.freedesktop.DBus.Error.FileNotFound",
            "org.freedesktop.DBus.Error.NotSupported",
            "org.freedesktop.DBus.Error.Spawn.ExecFailed",
        ] {
            assert_eq!(
                map::dbus(Some(gone), Some("x")),
                VaultError::NoStore(NO_SECRET_SERVICE.into()),
                "{gone}"
            );
        }
        assert!(VaultError::NoStore(NO_SECRET_SERVICE.into())
            .to_string()
            .contains("no Secret Service is running"));
        assert_eq!(
            map::dbus(Some("org.freedesktop.Secret.Error.IsLocked"), None),
            VaultError::Locked(map::LOCKED.into())
        );
        assert!(matches!(
            map::dbus(Some("org.freedesktop.DBus.Error.AccessDenied"), None),
            VaultError::Denied(_)
        ));
        let VaultError::Failed(w) = map::dbus(Some("org.example.Odd"), Some("why")) else {
            panic!("not a failure")
        };
        assert!(w.contains("org.example.Odd") && w.contains("why"));
        assert!(matches!(map::dbus(None, None), VaultError::Failed(_)));
    }

    /// Every store's code touches only Sequence's own item: a scan of this file's code (a planted line is found, the
    /// positive control).
    #[test]
    fn the_stores_touch_only_their_own_items() {
        let src = include_str!("lib.rs");
        let body = src.split("#[cfg(test)]").next().unwrap();
        let bad = |s: &str| {
            [
                "std::fs",
                "File::",
                "CredEnumerate",
                "get_all_items",
                "get_all_collections",
                "SecItemCopyMatching",
                "find-generic-password",
                ".credentials.json",
                "auth.json",
                "oauth_creds",
                "Claude Code",
            ]
            .into_iter()
            .filter(|b| s.contains(b))
            .count()
        };
        assert_eq!(bad(body), 0);
        assert_eq!(
            bad("let x = std::fs::read(\"auth.json\"); c.get_all_items()"),
            3
        );
        // One place builds a name, and the Secret Service is searched with exactly Sequence's attributes.
        assert_eq!(body.matches("{TARGET_PREFIX}{label}").count(), 1);
        assert_eq!(body.matches("{CONNECTOR_PREFIX}{id}/{key}").count(), 1);
        assert_eq!(body.matches(".search_items(").count(), 1);
        assert_eq!(body.matches(".search_items(attributes(n))").count(), 1);
    }

    /// An empty folder for one test.
    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-vault-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_debug_profile_is_the_signal_and_a_normal_run_keeps_the_os_store() {
        let abs = std::env::temp_dir().join("seq-profile");
        let s = |v: &'static str| Some(OsStr::new(v));
        assert_eq!(backend_for(None, None), Backend::Os);
        for port in [None, s("9333")] {
            assert_eq!(
                backend_for(Some(abs.as_os_str()), port),
                Backend::Profile(abs.join(PROFILE_DIR))
            );
        }
        // A debug run that names no absolute folder never falls back to the OS store.
        for (profile, port) in [
            (s("relative"), None),
            (s(""), None),
            (s(""), s("9333")),
            (None, s("9333")),
            (None, s("")),
        ] {
            assert!(
                matches!(backend_for(profile, port), Backend::Refused(_)),
                "{profile:?} {port:?}"
            );
        }
    }

    /// The seam: the OS store's place in the switch holds a recording store. Under a debug profile, saving, reading and
    /// deleting a connector secret and the peer key never reach it; the items are files in the profile.
    #[test]
    fn under_a_debug_profile_no_call_reaches_the_os_store() {
        let profile = tmp("profile");
        let s = Switch::new(
            backend_for(Some(profile.as_os_str()), None),
            MemStore::default(),
        );
        connector_store_in(&s, "c-github", "GITHUB_TOKEN", "test-token").unwrap();
        assert_eq!(
            connector_load_from(&s, "c-github", "GITHUB_TOKEN"),
            Ok(Some("test-token".into()))
        );
        store_in(&s, "machine", &[9; 32]).unwrap();
        assert_eq!(load_from(&s, "machine"), Ok(Some([9; 32])));
        let files = ProfileStore::new(profile.join(PROFILE_DIR));
        let n = connector_name("c-github", "GITHUB_TOKEN").unwrap();
        assert_eq!(std::fs::read(files.file(&n)).unwrap(), b"test-token");
        assert!(files.file(&name("machine").unwrap()).is_file());
        connector_delete_in(&s, "c-github", "GITHUB_TOKEN").unwrap();
        assert_eq!(
            connector_load_from(&s, "c-github", "GITHUB_TOKEN"),
            Ok(None)
        );
        assert!(!files.file(&n).exists());
        assert!(
            s.os.asked().is_empty(),
            "the OS store was asked for {:?}",
            s.os.asked()
        );
        let _ = std::fs::remove_dir_all(&profile);
    }

    #[test]
    fn without_the_signal_every_call_goes_to_the_os_store() {
        let s = Switch::new(backend_for(None, None), MemStore::default());
        connector_store_in(&s, "c-github", "GITHUB_TOKEN", "t").unwrap();
        assert_eq!(
            connector_load_from(&s, "c-github", "GITHUB_TOKEN"),
            Ok(Some("t".into()))
        );
        connector_delete_in(&s, "c-github", "GITHUB_TOKEN").unwrap();
        store_in(&s, "machine", &[1; 32]).unwrap();
        assert_eq!(s.os.asked().len(), 4);
    }

    #[test]
    fn a_debug_run_without_a_usable_profile_fails_closed() {
        for b in [
            backend_for(Some(OsStr::new("relative")), None),
            backend_for(None, Some(OsStr::new("9333"))),
        ] {
            let s = Switch::new(b, MemStore::default());
            assert!(matches!(
                connector_store_in(&s, "c", "K", "v"),
                Err(VaultError::NoStore(_))
            ));
            assert!(matches!(
                connector_load_from(&s, "c", "K"),
                Err(VaultError::NoStore(_))
            ));
            assert!(matches!(
                connector_delete_in(&s, "c", "K"),
                Err(VaultError::NoStore(_))
            ));
            assert!(matches!(
                store_in(&s, "machine", &[1; 32]),
                Err(VaultError::NoStore(_))
            ));
            assert!(s.os.asked().is_empty());
        }
    }

    #[test]
    fn the_profile_store_keeps_one_file_per_item_inside_its_folder() {
        let dir = tmp("names").join(PROFILE_DIR);
        let p = ProfileStore::new(&dir);
        let n = connector_name("c-github", "GITHUB_TOKEN").unwrap();
        assert_eq!(
            p.file(&n),
            dir.join("Sequence%20connector%2Fc-github%2FGITHUB_TOKEN.secret")
        );
        assert_eq!(
            p.file(&name("machine").unwrap()),
            dir.join("Sequence%20peer%20key%2Fmachine.secret")
        );
        // A hand-built name (its fields are public) stays in the folder too, and two names never share a file.
        let hand = |t: &str| Name {
            target: t.into(),
            service: SERVICE,
            account: String::new(),
            display: String::new(),
        };
        for t in ["../../x", "..\\..\\x", "C:\\x", "/x", "x.secret", "%2F"] {
            let f = p.file(&hand(t));
            assert_eq!(f.parent(), Some(dir.as_path()), "{t}");
        }
        assert_ne!(p.file(&hand("a b")), p.file(&hand("a_b")));
        assert_ne!(p.file(&hand("/")), p.file(&hand("%2F")));
    }

    #[test]
    fn the_profile_store_round_trips_deletes_and_refuses_an_oversized_item() {
        let dir = tmp("files").join(PROFILE_DIR);
        let p = ProfileStore::new(&dir);
        let n = connector_name("endpoint-1", "PROXY_KEY").unwrap();
        assert_eq!(p.get(&n), Ok(None));
        p.delete(&n).unwrap();
        p.put(&n, b"one").unwrap();
        p.put(&n, b"two").unwrap();
        assert_eq!(p.get(&n), Ok(Some(b"two".to_vec())));
        let readme = std::fs::read_to_string(dir.join(profile::README)).unwrap();
        assert!(readme.contains("Test-only") && readme.contains("SEQUENCE_DEBUG_PROFILE"));
        // The item and the readme only: the file written beside the item was moved over it.
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                profile::README,
                "Sequence%20connector%2Fendpoint-1%2FPROXY_KEY.secret"
            ]
        );
        p.delete(&n).unwrap();
        assert_eq!(p.get(&n), Ok(None));
        assert!(matches!(
            p.put(&n, &[1u8; MAX_SECRET + 1]),
            Err(VaultError::Failed(_))
        ));
        std::fs::write(p.file(&n), [1u8; MAX_SECRET + 1]).unwrap();
        assert!(matches!(p.get(&n), Err(VaultError::Failed(_))));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn the_profile_store_is_owner_only_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("mode").join(PROFILE_DIR);
        let p = ProfileStore::new(&dir);
        let n = name("machine").unwrap();
        p.put(&n, &[1; 32]).unwrap();
        let mode = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(dir.as_path()), 0o700);
        assert_eq!(mode(p.file(&n).as_path()), 0o600);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    /// Two threads of one process writing the same item: each write has its own temporary file, so every write lands
    /// whole and none fails because the other moved or cut its file (one store per test process makes this common).
    #[test]
    fn threads_writing_one_item_never_share_a_temporary_file() {
        let root =
            std::env::temp_dir().join(format!("seq-vault-profile-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = std::sync::Arc::new(ProfileStore::new(root.join(profile::DIR)));
        let n = connector_name("race-test", "TOKEN").unwrap();
        let values: Vec<Vec<u8>> = (0..8u8).map(|t| vec![b'a' + t; 2048]).collect();
        let threads: Vec<_> = values
            .iter()
            .cloned()
            .map(|v| {
                let (store, n) = (store.clone(), n.clone());
                std::thread::spawn(move || (0..200).try_for_each(|_| store.put(&n, &v)))
            })
            .collect();
        for t in threads {
            t.join().unwrap().expect("every write lands");
        }
        let got = store.get(&n).unwrap().unwrap();
        assert!(values.contains(&got), "a whole value, not a mix");
        let left: Vec<_> = std::fs::read_dir(root.join(profile::DIR))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(left.is_empty(), "no temporary file left: {left:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The test-only store opens only the files it names: it never lists a folder, reads a home or a vendor's file, or
    /// reaches the OS store (a scan of its source; a planted line is found, the positive control).
    #[test]
    fn the_profile_store_touches_only_its_own_files() {
        let src = include_str!("profile.rs");
        let bad = |s: &str| {
            [
                "read_dir",
                "glob",
                ".credentials.json",
                "auth.json",
                "oauth_creds",
                "Claude Code",
                "HOME",
                "APPDATA",
                "OsStore",
            ]
            .into_iter()
            .filter(|b| s.contains(b))
            .count()
        };
        assert_eq!(bad(src), 0);
        assert_eq!(bad("std::fs::read_dir(home.join(\"auth.json\"))"), 2);
        // Every path it opens is an item's file or its readme, both in its own folder.
        assert_eq!(src.matches("self.dir.join(").count(), 2);
    }
}
