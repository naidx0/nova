//! Touch ID, or the password of this Mac: a key in its chip that works only after its person was there. The system asks in
//! a window of its own, so no test lets it come so far.

use std::ptr::null_mut;
use std::sync::Arc;
use std::time::Duration;

use nova_keys::{Chip, Keys};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CFType;
use objc2_foundation::{NSError, NSString};
use zeroize::Zeroizing;

use crate::Hello;

/// Beside the sites lies what the key that wants its person is loaded from. No site has such a name.
const OF: &str = "chip";
/// The system says "Nova is trying to" before it.
const WHY: &str = "open the passwords that you keep";

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// The system's word for its person being asked. `asks`: whether a window may come up for it.
fn person(asks: bool) -> Retained<AnyObject> {
    // SAFETY: a new object, and what it has a name for since macOS 10.13.
    unsafe {
        let person: Retained<AnyObject> = msg_send![class!(LAContext), new];
        let _: () = msg_send![&*person, setInteractionNotAllowed: !asks];
        let _: () = msg_send![&*person, setLocalizedReason: &*NSString::from_str(WHY)];
        person
    }
}

fn there() -> bool {
    /// By a finger, a watch or the password.
    const ANY: isize = 2;
    // SAFETY: a live object; nobody wants to know why not.
    unsafe { msg_send![&*person(false), canEvaluatePolicy: ANY, error: null_mut::<*mut NSError>()] }
}

/// Whether this Mac can ask its person. Asks nobody. `then` is called on another thread.
pub fn hello_there(then: impl FnOnce(Option<bool>) + Send + 'static) {
    std::thread::spawn(move || then(Some(there())));
}

/// Asks the person. `then` is called on another thread.
pub fn hello_signs(keys: Arc<dyn Keys>, then: impl FnOnce(Hello) + Send + 'static) {
    std::thread::spawn(move || {
        let kept = ours(&*keys);
        // One that can ask and has no key for it: something is wrong with the key, and the person said nothing.
        let there = if kept.is_none() && there() { None } else { Some(kept.is_some()) };
        then(Hello::of(there, || load(&kept?, true)?.says().map(Hello::Signed)));
    });
}

/// Whether the key that signs is still there and of use to this Mac. Asks nobody. None: it cannot be read, or the chip does
/// nothing at all now. `then` is called on another thread.
pub fn hello_holds(keys: Arc<dyn Keys>, then: impl FnOnce(Option<bool>) + Send + 'static) {
    std::thread::spawn(move || {
        then(match keys.read(OF) {
            Ok(Some(kept)) if is_ours(&kept) => Some(true),
            Ok(Some(_)) if !does_its_work() => None,
            Ok(_) => Some(false),
            Err(_) => None,
        });
    });
}

fn load(from: &[u8], asks: bool) -> Option<Chip> {
    let person = person(asks);
    // SAFETY: every object of the system's can stand in its lists, and this one lives until the key is there.
    Chip::load(from, Some(unsafe { &*Retained::as_ptr(&person).cast::<CFType>() }))
}

/// It works here, and not without its person.
fn is_ours(kept: &[u8]) -> bool {
    // Once can be chance: then the chip only had something else to do.
    (0..TRIES).any(|n| {
        std::thread::sleep(AGAIN * n);
        load(kept, false).is_some_and(|key| key.says().is_none())
    })
}

const TRIES: u32 = 3;
const AGAIN: Duration = Duration::from_millis(150);

/// The chip makes a key that wants its person, and loads it.
fn does_its_work() -> bool {
    Chip::makes(true).is_some_and(|it| load(&it, false).is_some())
}

/// The key that lies there, or a new one where this chip has no use for that, as on another Mac. It is never written over: it
/// stays beside the new one. One that does its work without its person was put there by somebody else.
fn ours(keys: &dyn Keys) -> Option<Zeroizing<Vec<u8>>> {
    let kept = keys.read(OF).ok()?;
    if let Some(kept) = kept.as_ref().filter(|it| is_ours(it)) {
        return Some(kept.clone());
    }
    let new = Zeroizing::new(Chip::makes(true)?);
    // A chip that loads none at all now says nothing of the one that lies there.
    load(&new, false)?;
    if let Some(kept) = kept {
        keys.write(&beside(keys)?, &kept).ok()?;
    }
    keys.write(OF, &new).ok().map(|()| new)
}

/// The next free place beside it.
fn beside(keys: &dyn Keys) -> Option<String> {
    for n in 2.. {
        let of = format!("{OF} {n}");
        if keys.read(&of).ok()?.is_none() {
            return Some(of);
        }
    }
    None
}

/// With keys that the chip makes for this test alone. Nobody is asked anything.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use nova_keys::SystemKeys;

    use super::*;

    #[test]
    fn only_a_key_that_wants_its_person_is_ours() {
        let data = tempfile::tempdir().unwrap();
        let keys = SystemKeys::new("nova.sites.v1", data.path());
        let first = ours(&keys).unwrap();
        assert!(load(&first, false).unwrap().says().is_none(), "nobody was there");
        assert_eq!(ours(&keys).unwrap(), first, "it stays");
        // Another program put one there that it can use itself, or something else happened to it.
        for (n, other) in [Chip::makes(false).unwrap(), vec![7; 300], vec![]].into_iter().enumerate() {
            keys.write(OF, &other).unwrap();
            let new = ours(&keys).unwrap();
            assert!(*new != other && load(&new, false).unwrap().says().is_none());
            assert_eq!(ours(&keys).unwrap(), new);
            assert_eq!(*keys.read(&format!("{OF} {}", n + 2)).unwrap().unwrap(), other, "it was written over");
        }
    }
}
