//! What is kept is sealed. To seal takes one half of a key, and that half lies beside what it sealed. To open takes the
//! other half, which is made anew out of what Windows Hello signs and is written down nowhere.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use curve25519_dalek::montgomery::MontgomeryPoint;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

const HALF: usize = 32;

/// The half that opens. It lies in one place from the first moment, however often it is handed on, and is overwritten there
/// when it goes.
pub struct Key(Box<Zeroizing<[u8; HALF]>>);

/// The half that seals. Nothing is lost when somebody reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock([u8; HALF]);

fn made(from: &[u8], what: &[&[u8]]) -> Box<Zeroizing<[u8; HALF]>> {
    let mut key = Box::new(Zeroizing::new([0; HALF]));
    let long = Hkdf::<Sha256>::new(None, from).expand_multi_info(what, &mut **key);
    debug_assert!(long.is_ok(), "32 is no length that it refuses");
    key
}

/// Each time another one, so its count can stay at the beginning. `of`: what is sealed for one site opens for no other.
fn seals(shared: MontgomeryPoint, once: &Lock, lock: &Lock) -> Option<Aes256Gcm> {
    // Somebody who writes a wrong half there would know what comes out.
    if shared.0 == [0; HALF] {
        return None;
    }
    let shared = Zeroizing::new(shared.0);
    Aes256Gcm::new_from_slice(&**made(&*shared, &[b"nova.sites.v1 one", &once.0, &lock.0])).ok()
}

impl Key {
    /// Hello signs the same words the same way each time, so this is the same key each time.
    pub fn of(signed: &[u8]) -> Self {
        Self(made(signed, &[b"nova.sites.v1 key"]))
    }

    /// For one time: nobody can make it anew, and it is gone with this.
    pub fn once() -> Option<Self> {
        let mut any = Zeroizing::new([0; HALF]);
        getrandom::fill(&mut *any).ok()?;
        Some(Self::of(&*any))
    }

    pub fn lock(&self) -> Lock {
        Lock(MontgomeryPoint::mul_base_clamped(**self.0).0)
    }

    pub fn open(&self, sealed: &[u8], of: &str) -> Option<Zeroizing<Vec<u8>>> {
        let (once, rest) = sealed.split_first_chunk::<HALF>()?;
        let shared = MontgomeryPoint(*once).mul_clamped(**self.0);
        let with = seals(shared, &Lock(*once), &self.lock())?;
        with.decrypt(&Default::default(), Payload { msg: rest, aad: of.as_bytes() }).ok().map(Zeroizing::new)
    }
}

impl Lock {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn seal(&self, words: &[u8], of: &str) -> Option<Vec<u8>> {
        let mut once = Zeroizing::new([0; HALF]);
        getrandom::fill(&mut *once).ok()?;
        let mine = Lock(MontgomeryPoint::mul_base_clamped(*once).0);
        let with = seals(MontgomeryPoint(self.0).mul_clamped(*once), &mine, self)?;
        let rest = with.encrypt(&Default::default(), Payload { msg: words, aad: of.as_bytes() }).ok()?;
        Some([&mine.0[..], &rest].concat())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// It is overwritten when it goes, and that is of use only where no other place has it still.
    #[test]
    fn a_key_lies_in_one_place_and_nothing_of_it_stays_there() {
        let key = Key::of(b"what Hello signed");
        let at = |key: &Key| std::ptr::from_ref::<[u8; HALF]>(&key.0).cast::<u8>();
        let first = at(&key);
        let place = std::sync::Mutex::new(Some(key));
        assert_eq!(at(place.lock().unwrap().as_ref().unwrap()), first, "it was copied on its way");
        let key = std::mem::ManuallyDrop::new(place.lock().unwrap().take().unwrap());
        // SAFETY: nobody uses the key after this, and its memory is given back by nobody, so it can be read.
        let left = unsafe {
            std::ptr::drop_in_place(std::ptr::from_ref(&*key.0).cast_mut());
            std::slice::from_raw_parts(first, HALF)
        };
        assert_eq!(left, [0; HALF]);
    }

    #[test]
    fn only_the_same_hello_opens_it_and_only_for_that_site() {
        let key = Key::of(b"what Hello signed");
        let sealed = key.lock().seal(b"tiger", "https://a.example ada").unwrap();
        assert_eq!(key.open(&sealed, "https://a.example ada").unwrap().as_slice(), b"tiger");
        assert_eq!(Key::of(b"what Hello signed").open(&sealed, "https://a.example ada").unwrap().as_slice(), b"tiger");
        assert!(Key::of(b"what another signed").open(&sealed, "https://a.example ada").is_none());
        assert!(key.open(&sealed, "https://b.example ada").is_none(), "it was put into another entry");
        let again = key.lock().seal(b"tiger", "https://a.example ada").unwrap();
        assert_ne!(sealed, again, "nobody sees that two are the same");
        for n in 0..sealed.len() {
            let mut other = sealed.clone();
            other[n] ^= 1;
            assert!(key.open(&other, "https://a.example ada").is_none(), "byte {n} was changed");
        }
        for cut in [0, 31, 32, sealed.len() - 1] {
            assert!(key.open(&sealed[..cut], "https://a.example ada").is_none());
        }
        assert!(Lock([0; HALF]).seal(b"tiger", "x").is_none(), "with such a half everybody could open it");
    }
}
