//! One empty, short-lived key store per simulated device.
use nova_road::KeyStore;
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Memory {
    slot: Mutex<Option<Zeroizing<Vec<u8>>>>,
    pub locked: AtomicBool,
}

impl Memory {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }
}

impl KeyStore for Memory {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        if self.locked.load(Ordering::Acquire) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(self.slot.lock().expect("fake store").clone())
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        if self.locked.load(Ordering::Acquire) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        *self.slot.lock().expect("fake store") = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}
