//! One private record for the running host (or one window profile).
use iroh::{EndpointId, SecretKey};
#[cfg(not(target_os = "ios"))]
use nova_keys::{Keys, SystemKeys};
use nova_model::ThingId;
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
use zeroize::Zeroizing;

const LIMIT: usize = 2400; // Fits one Windows generic credential.
const FORMAT: u8 = 3;

#[derive(Default)]
pub(crate) struct Temporary(std::sync::Mutex<Option<Zeroizing<Vec<u8>>>>);
impl KeyStore for Temporary {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().map_err(crate::wire::gone)?.clone())
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock().map_err(crate::wire::gone)? = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

/// Replace the record as a whole. A locked or unavailable store must return an error.
pub trait KeyStore: Send + Sync + 'static {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>>;
    fn replace(&self, bytes: &[u8]) -> io::Result<()>;
}

#[cfg(not(target_os = "ios"))]
/// A profile in the store of the system, below the name `of`.
pub struct SystemStore(SystemKeys, String);

#[cfg(not(target_os = "ios"))]
impl SystemStore {
    pub fn new(of: &str, profile: &str, folder: &std::path::Path) -> io::Result<Self> {
        if profile.is_empty()
            || profile.len() > 80
            || !profile.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self(SystemKeys::new(of, folder), profile.into()))
    }

    /// The person wants it, so the system may ask them for one that `read` calls `OLDER`. Without it there is a new one.
    pub fn asks(&self) -> io::Result<()> {
        self.0.asks(&self.1).map_err(io::Error::other)
    }
}

#[cfg(not(target_os = "ios"))]
impl KeyStore for SystemStore {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        self.0.read(&self.1).map_err(io::Error::other)
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        self.0.write(&self.1, bytes).map_err(io::Error::other)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Peer {
    pub id: EndpointId,
    /// This window may reach our host.
    pub incoming: bool,
    /// We have paired to that host.
    pub outgoing: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    format: u8,
    pub key: SecretKey,
    pub peers: Vec<Peer>,
    // The host proved its identity. No grant until it also confirms this window.
    pub pending: Vec<EndpointId>,
    // A guest never has a full incoming grant, even if this list is lost.
    pub guests: Vec<(EndpointId, ThingId)>,
}

impl Record {
    pub(crate) fn forget(&mut self, gone: impl Fn(EndpointId) -> bool) {
        self.peers.retain(|p| !gone(p.id));
        self.pending.retain(|p| !gone(*p));
        self.guests.retain(|(peer, _)| !gone(*peer));
    }

    pub(crate) fn save(&self, store: &dyn KeyStore) -> io::Result<()> {
        // No reallocations can leave a second copy of the private key.
        let mut slot = Zeroizing::new([0u8; LIMIT]);
        // Reserve both direction flags before asking the host to commit.
        let room = LIMIT.saturating_sub(self.pending.len() * 2);
        let bytes =
            postcard::to_slice(self, &mut slot[..room]).map_err(|_| io::Error::other("The device list is full."))?;
        store.replace(bytes)
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "Nova could not read its devices.");
        if bytes.len() > LIMIT {
            return Err(bad());
        }
        let (record, rest) = if matches!(bytes.first(), Some(1 | 2)) {
            let ((version, key, peers), rest) =
                postcard::take_from_bytes::<(u8, SecretKey, Vec<Peer>)>(bytes).map_err(|_| bad())?;
            let (pending, rest) =
                if version == 2 { postcard::take_from_bytes(rest).map_err(|_| bad())? } else { (vec![], rest) };
            (Self { format: FORMAT, key, peers, pending, guests: vec![] }, rest)
        } else {
            postcard::take_from_bytes::<Self>(bytes).map_err(|_| bad())?
        };
        let peers: Vec<_> = record.peers.iter().map(|p| p.id).collect();
        let guests: Vec<_> = record.guests.iter().map(|(id, _)| *id).collect();
        // Nobody stands in a list twice, and we stand in none.
        let me = record.key.public();
        let sound = |all: &[EndpointId]| all.iter().enumerate().all(|(i, id)| *id != me && !all[..i].contains(id));
        if !rest.is_empty()
            || record.format != FORMAT
            || ![&peers, &record.pending, &guests].into_iter().all(|all| sound(all))
            || record.peers.iter().any(|p| !p.incoming && !p.outgoing || p.incoming && guests.contains(&p.id))
        {
            return Err(bad());
        }
        Ok(record)
    }
}

/// Open once per profile. Do this before binding the endpoint, off the drawing thread.
pub struct Identity {
    pub(crate) record: Record,
    pub(crate) store: Arc<dyn KeyStore>,
    pub(crate) removed: Option<std::path::PathBuf>,
}

impl Identity {
    pub fn open(store: Arc<dyn KeyStore>) -> io::Result<Self> {
        let record = match store.read()? {
            None => {
                let record = Record {
                    format: FORMAT,
                    key: SecretKey::generate(),
                    peers: vec![],
                    pending: vec![],
                    guests: vec![],
                };
                record.save(store.as_ref())?;
                record
            }
            Some(bytes) => Record::decode(&bytes)?,
        };
        Ok(Self { store, record, removed: None })
    }

    /// Computers granted to this identity, before its endpoint binds.
    pub fn outgoing(&self) -> impl Iterator<Item = EndpointId> + '_ {
        self.record.peers.iter().filter(|peer| peer.outgoing).map(|peer| peer.id)
    }

    pub fn id(&self) -> EndpointId {
        self.record.key.public()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    #[derive(Default)]
    struct Fake {
        bytes: Mutex<Option<Zeroizing<Vec<u8>>>>,
        locked: AtomicBool,
    }

    impl KeyStore for Fake {
        fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
            if self.locked.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(self.bytes.lock().expect("store").clone())
        }
        fn replace(&self, secret: &[u8]) -> io::Result<()> {
            *self.bytes.lock().expect("store") = Some(Zeroizing::new(secret.to_vec()));
            Ok(())
        }
    }

    #[test]
    fn identity_survives_restart_and_a_locked_store_is_never_replaced() {
        let store = Arc::new(Fake::default());
        let first = Identity::open(store.clone()).expect("new profile").id();
        store.locked.store(true, Ordering::Relaxed);
        assert!(Identity::open(store.clone()).is_err());
        store.locked.store(false, Ordering::Relaxed);
        assert!(Identity::open(store.clone()).expect("old profile").id() == first);
        store.bytes.lock().expect("store").as_mut().expect("entry").push(1);
        assert!(Identity::open(store).is_err());
    }

    #[test]
    fn unknown_formats_and_ambiguous_grants_are_refused() {
        let store = Arc::new(Fake::default());
        let mut record = Identity::open(store.clone()).expect("new profile").record;
        let id = SecretKey::generate().public();
        let peer = Peer { id, incoming: true, outgoing: false };
        record.peers.push(peer.clone());
        record.save(store.as_ref()).expect("write grant");
        assert!(Identity::open(store.clone()).expect("read grant").record.peers == [peer.clone()]);
        record.peers.push(peer);
        record.save(store.as_ref()).expect("plant duplicate");
        assert!(Identity::open(store.clone()).is_err());
        record.peers.clear();
        record.format += 1;
        record.save(store.as_ref()).expect("plant future version");
        assert!(Identity::open(store).is_err());
    }

    #[test]
    fn a_previous_profile_keeps_its_key_and_grants_but_no_pending_invites() {
        let key = SecretKey::generate();
        let id = key.public();
        let peer = Peer { id: SecretKey::generate().public(), incoming: false, outgoing: true };
        let mut slot = Zeroizing::new([0u8; LIMIT]);
        let bytes = postcard::to_slice(&(1u8, key, vec![peer.clone()]), &mut slot[..]).expect("previous format");
        let mut record = Record::decode(bytes).expect("read previous profile");
        assert!(record.key.public() == id && record.peers == [peer] && record.pending.is_empty());
        record.pending.push(id);
        let store = Arc::new(Fake::default());
        record.save(store.as_ref()).expect("plant an invitation to ourselves");
        assert!(Identity::open(store).is_err());
    }

    #[test]
    fn a_thread_grant_is_distinct_from_full_access_and_a_pending_call() {
        let key = SecretKey::generate();
        let host = key.public();
        let member = Peer { id: SecretKey::generate().public(), incoming: true, outgoing: false };
        let waiting = SecretKey::generate().public();
        let guest = SecretKey::generate().public();
        let thread = nova_model::ThingId::new();
        let mut slot = Zeroizing::new([0u8; LIMIT]);
        let pending = [waiting];
        let prior = (2u8, &key, std::slice::from_ref(&member), pending.as_slice());
        let bytes = postcard::to_slice(&prior, &mut slot[..]).expect("old format");
        let prior = Record::decode(bytes).expect("read an existing device");
        assert!(prior.key.public() == host && prior.peers == [member.clone()] && prior.pending == [waiting]);
        let current = |guests: &[(EndpointId, nova_model::ThingId)]| {
            let mut slot = Zeroizing::new([0u8; LIMIT]);
            let record = (3u8, &key, std::slice::from_ref(&member), pending.as_slice(), guests);
            Record::decode(postcard::to_slice(&record, &mut slot[..]).expect("guest format"))
        };
        let read = current(&[(guest, thread)]).expect("one guest");
        assert!(read.peers == [member.clone()] && read.pending == [waiting]);
        assert!(current(&[(host, thread)]).is_err());
        assert!(current(&[(member.id, thread)]).is_err());
        assert!(current(&[(guest, thread), (guest, nova_model::ThingId::new())]).is_err());
    }
}
