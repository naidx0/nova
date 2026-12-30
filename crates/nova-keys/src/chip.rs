//! A key that never leaves the chip of this Mac. Not in the keychain: that one ties an entry to the very build that wrote
//! it, unless Apple signed for the program, and after each update it would ask for the password of this Mac.

use std::ptr::null_mut;

use objc2_core_foundation::*;
use objc2_security::*;
use zeroize::Zeroizing;

/// What a key answers comes from this point, always the same one. Whoever had made it could answer too, without the chip.
/// Nobody did: its first half is what SHA-256 says of `WORDS`, and this is the second.
const WORDS: &[u8] = b"nova.sites.v1: what is kept of this person, 1";
const REST: [u8; 32] = [
    0x22, 0x40, 0x1f, 0x23, 0x7a, 0x6e, 0x27, 0x1b, 0x21, 0xad, 0x2b, 0x69, 0x52, 0x4c, 0x1e, 0x91, 0x8b, 0x5c, 0xb0,
    0xde, 0xb2, 0x85, 0xd4, 0x6d, 0x3b, 0xeb, 0x60, 0x1e, 0xad, 0x1b, 0x4d, 0x34,
];

pub(crate) fn all(of: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (names, what): (Vec<_>, Vec<_>) = of.iter().copied().unzip();
    CFDictionary::from_slices(&names, &what)
}

/// The system has no name for it: what a key in the chip is loaded from.
fn blob() -> CFRetained<CFString> {
    CFString::from_static_str("toid")
}

/// A key in it. One works always, another only after its person was there, with Touch ID or the password of this Mac.
pub struct Chip(CFRetained<SecKey>);

impl Chip {
    /// A new one, as what it is loaded from: of no use to another chip. `person`: it works only for its person. Asks nobody.
    pub fn makes(person: bool) -> Option<Vec<u8>> {
        let mut how = SecAccessControlCreateFlags::PrivateKeyUsage;
        how.set(SecAccessControlCreateFlags::UserPresence, person);
        // SAFETY: names of the system's, and what it wants for each.
        unsafe {
            let when = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
            let access = SecAccessControl::with_flags(None, when, how, null_mut())?;
            let its = all(&[(kSecAttrIsPermanent, kCFBooleanFalse?), (kSecAttrAccessControl, &access)]);
            let key = all(&[
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrKeySizeInBits, &CFNumber::new_i32(256)),
                (kSecAttrTokenID, kSecAttrTokenIDSecureEnclave),
                (kSecPrivateKeyAttrs, &its),
            ]);
            let key = SecKey::new_random_key(key.as_opaque(), null_mut())?;
            let its = CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(key.attributes()?);
            its.get(&blob())?.downcast_ref::<CFData>().map(CFData::to_vec)
        }
    }

    /// `person`: an `LAContext`, for one that wants its person. Without it the system may bring up a window of its own.
    pub fn load(from: &[u8], person: Option<&CFType>) -> Option<Self> {
        // SAFETY: as above; every object of the system's can stand in its lists.
        unsafe {
            let (blob, from) = (blob(), CFData::from_bytes(from));
            let mut how: Vec<(&CFString, &CFType)> = vec![
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrKeyClass, kSecAttrKeyClassPrivate),
                (kSecAttrTokenID, kSecAttrTokenIDSecureEnclave),
                (&blob, &from),
            ];
            how.extend(person.map(|person| (kSecUseAuthenticationContext, person)));
            SecKey::with_data(&CFData::from_bytes(&[]), all(&how).as_opaque(), null_mut()).map(Self)
        }
    }

    /// The same each time, and only this chip can say it. Nothing when its person closed the window or was not known.
    pub fn says(&self) -> Option<Zeroizing<Vec<u8>>> {
        let point = [&[4], &*<sha2::Sha256 as sha2::Digest>::digest(WORDS), &REST[..]].concat();
        // SAFETY: as above.
        unsafe {
            let how =
                all(&[(kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom), (kSecAttrKeyClass, kSecAttrKeyClassPublic)]);
            let point = SecKey::with_data(&CFData::from_bytes(&point), how.as_opaque(), null_mut())?;
            let way = kSecKeyAlgorithmECDHKeyExchangeStandard;
            let said = self.0.key_exchange_result(way, &point, all(&[]).as_opaque(), null_mut())?;
            Some(Zeroizing::new(said.to_vec()))
        }
    }
}

/// With keys that the chip makes for this test alone. Nobody is asked anything.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_key_in_the_chip_says_the_same_each_time_and_another_says_something_else() {
        let (one, two) = (Chip::makes(false).unwrap(), Chip::makes(false).unwrap());
        let says = |of: &[u8]| Chip::load(of, None).unwrap().says().unwrap();
        assert_eq!(says(&one).len(), 32);
        assert_eq!(says(&one), says(&one));
        assert_ne!(says(&one), says(&two));
        assert!(Chip::load(&[7; 300], None).is_none());
    }
}
