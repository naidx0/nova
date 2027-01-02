//! Windows Hello: a key in this computer that signs only after its person showed a face, a finger or the PIN. The
//! questions stand in a window of the system. Nothing here is called by a test: it would come up in front of somebody.

use std::sync::mpsc::channel;
use std::time::Duration;

use windows::Security::Credentials::{
    KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult, KeyCredentialStatus,
};
use windows::Security::Cryptography::Core::{
    AsymmetricAlgorithmNames, AsymmetricKeyAlgorithmProvider, CryptographicEngine,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::IBuffer;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use windows::core::{Array, HSTRING, PCWSTR, Result, h, w};
use zeroize::Zeroizing;

use crate::Hello;

const NAME: &HSTRING = h!("Nova: kept passwords");
/// Always the same, for what it signs is the key.
const WORDS: &[u8] = b"nova.sites.v1: what is kept of this person";

/// So long it has to say something that it knows without its person. After that nobody waits for it any more.
const SAYS: Duration = Duration::from_secs(5);

/// None: it did not say.
fn there() -> Option<bool> {
    within(SAYS, || KeyCredentialManager::IsSupportedAsync().and_then(|it| it.join()).ok())
}

fn within<T: Send + 'static>(long: Duration, does: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (says, hears) = channel();
    std::thread::spawn(move || _ = says.send(does()));
    hears.recv_timeout(long).ok().flatten()
}

/// Whether this computer has one that the person set up. None: it did not say. Asks nobody. `then` is called on another thread.
pub fn hello_there(then: impl FnOnce(Option<bool>) + Send + 'static) {
    std::thread::spawn(move || then(there()));
}

/// Whether the key that signs is still there: it goes when Hello is set up anew. Asks nobody. None: it did not say, also because
/// there is no Hello now, which says nothing of what comes back with it. `then` is called on another thread.
pub fn hello_holds(then: impl FnOnce(Option<bool>) + Send + 'static) {
    std::thread::spawn(move || {
        then(has_key(there(), || {
            within(SAYS, || holds(KeyCredentialManager::OpenAsync(NAME).and_then(|it| it.join()?.Status())))
        }));
    });
}

fn has_key(there: Option<bool>, holds: impl FnOnce() -> Option<bool>) -> Option<bool> {
    there.filter(|it| *it).and_then(|_| holds())
}

fn holds(key: Result<KeyCredentialStatus>) -> Option<bool> {
    match key {
        Ok(KeyCredentialStatus::Success) => Some(true),
        Ok(KeyCredentialStatus::NotFound) => Some(false),
        _ => None,
    }
}

/// Asks the person. The first time it makes the key as well, and Windows asks twice. `then` is called on another thread.
pub fn hello_signs(then: impl FnOnce(Hello) + Send + 'static) {
    std::thread::spawn(move || {
        then(Hello::of(there(), || {
            std::thread::spawn(comes_in_front);
            signs().ok()
        }));
    });
}

/// Whether these words can be signed with this key in one way only. Then it is the same the next time, and what is sealed
/// with it opens again. The other padding of RSA leaves room for chance, and Microsoft's own page names that one for Hello.
fn is_always_the_same(public: &IBuffer, words: &IBuffer, signed: &IBuffer) -> Result<bool> {
    let way = AsymmetricKeyAlgorithmProvider::OpenAlgorithm(&AsymmetricAlgorithmNames::RsaSignPkcs1Sha256()?)?;
    CryptographicEngine::VerifySignature(&way.ImportDefaultPublicKeyBlob(public)?, words, signed)
}

/// The key goes, and asks nobody. What it sealed cannot be opened any more.
pub fn hello_goes() {
    if there() == Some(true) {
        _ = KeyCredentialManager::DeleteAsync(NAME).and_then(|it| it.join());
    }
}

fn signs() -> Result<Hello> {
    let mut key: KeyCredentialRetrievalResult = KeyCredentialManager::OpenAsync(NAME)?.join()?;
    if key.Status()? == KeyCredentialStatus::NotFound {
        key = KeyCredentialManager::RequestCreateAsync(NAME, KeyCredentialCreationOption::FailIfExists)?.join()?;
    }
    if key.Status()? != KeyCredentialStatus::Success {
        return Ok(Hello::Closed);
    }
    let words = CryptographicBuffer::CreateFromByteArray(WORDS)?;
    let key = key.Credential()?;
    let signed = key.RequestSignAsync(&words)?.join()?;
    if signed.Status()? != KeyCredentialStatus::Success {
        return Ok(Hello::Closed);
    }
    let signed = signed.Result()?;
    if !is_always_the_same(&key.RetrievePublicKeyWithDefaultBlobType()?, &words, &signed).unwrap_or(false) {
        return Ok(Hello::Unfit);
    }
    let mut bytes = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&signed, &mut bytes)?;
    let kept = Zeroizing::new(bytes.to_vec());
    bytes.fill(0);
    Ok(Hello::Signed(kept))
}

/// For a program that is not from the store Windows opens its question behind the window that asked.
fn comes_in_front() {
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        // SAFETY: only looks for a window and brings it to the front.
        unsafe {
            if let Ok(window) = FindWindowW(w!("Credential Dialog Xaml Host"), PCWSTR::null()) {
                let _ = SetForegroundWindow(window);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_a_key_that_windows_says_is_gone_is_gone() {
        assert_eq!(holds(Ok(KeyCredentialStatus::Success)), Some(true));
        assert_eq!(holds(Ok(KeyCredentialStatus::NotFound)), Some(false));
        for it in [KeyCredentialStatus::UnknownError, KeyCredentialStatus::SecurityDeviceLocked] {
            assert_eq!(holds(Ok(it)), None);
        }
        assert_eq!(holds(Err(windows::core::Error::from_hresult(windows::core::HRESULT(-1)))), None);
    }

    #[test]
    fn without_a_hello_nobody_says_that_the_key_is_gone() {
        for there in [None, Some(false)] {
            assert_eq!(has_key(there, || panic!("nobody can say it")), None);
        }
        assert_eq!([true, false].map(|it| has_key(Some(true), || Some(it))), [Some(true), Some(false)]);
    }

    #[test]
    fn nobody_waits_for_a_system_that_says_nothing() {
        let began = std::time::Instant::now();
        let never = || {
            std::thread::sleep(Duration::from_secs(60));
            Some(true)
        };
        assert_eq!(within(Duration::from_millis(100), never), None);
        assert!(began.elapsed() < Duration::from_secs(30));
        assert_eq!(within(SAYS, || Some(7)), Some(7));
    }

    /// With keys that Windows makes for this test alone. Nobody is asked anything. With the other padding Windows signs
    /// alike twice too when it is asked this way, but nothing in the signature says that it always will.
    #[test]
    fn only_what_can_be_signed_in_one_way_seals() {
        let names = [AsymmetricAlgorithmNames::RsaSignPkcs1Sha256(), AsymmetricAlgorithmNames::RsaSignPssSha256()];
        for (name, one_way) in names.into_iter().zip([true, false]) {
            let key =
                AsymmetricKeyAlgorithmProvider::OpenAlgorithm(&name.unwrap()).unwrap().CreateKeyPair(2048).unwrap();
            let words = CryptographicBuffer::CreateFromByteArray(WORDS).unwrap();
            let sign = || CryptographicEngine::Sign(&key, &words).unwrap();
            let (one, two) = (sign(), sign());
            assert!(!one_way || CryptographicBuffer::Compare(&one, &two).unwrap());
            let public = key.ExportDefaultPublicKeyBlobType().unwrap();
            assert_eq!(is_always_the_same(&public, &words, &one).unwrap(), one_way);
            let other = CryptographicBuffer::CreateFromByteArray(b"other words").unwrap();
            assert!(!is_always_the_same(&public, &other, &one).unwrap());
        }
    }
}
