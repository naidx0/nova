//! What an older Nova kept in the keychain of this Mac. The only place that talks to it, once for each file of ours, and it
//! never makes the system ask by itself: an entry there is tied to the very build that wrote it.

use std::ptr::{NonNull, null};
use std::sync::{Mutex, PoisonError};

use objc2_core_foundation::*;
use objc2_security::*;
use zeroize::Zeroizing;

use crate::chip::all;

/// What the system says when there is nothing.
pub const NOTHING: i32 = -25300;
/// And when it would have to ask, and may not.
pub const QUIET: i32 = -25308;

/// Asks the system for what lies below a name, whole or one entry of it.
fn finds(name: &str, of: Option<&str>, what: &CFString) -> Result<CFRetained<CFType>, i32> {
    let (name, of) = (CFString::from_str(name), of.map(CFString::from_str));
    let mut found: *const CFType = null();
    // SAFETY: names of the system's, and what it wants for each. What it hands over is ours.
    unsafe {
        let mut query: Vec<(&CFString, &CFType)> = vec![
            (kSecClass, kSecClassGenericPassword),
            (kSecAttrService, &name),
            (kSecMatchLimit, if of.is_some() { kSecMatchLimitOne } else { kSecMatchLimitAll }),
            (what, kCFBooleanTrue.ok_or(0)?),
        ];
        query.extend(of.as_deref().map(|of| (kSecAttrAccount, of as &CFType)));
        match SecItemCopyMatching(all(&query).as_opaque(), &mut found) {
            0 => NonNull::new(found.cast_mut()).map(|it| CFRetained::from_raw(it)).ok_or(NOTHING),
            why => Err(why),
        }
    }
}

/// Whether the system may ask its person meanwhile, which counts for the whole program. Nobody waits for their answer: as long
/// as a question stands open, whoever may not ask hears a no at once. The window draws where some of them are.
#[expect(deprecated, reason = "nothing else keeps the older kind of keychain quiet")]
fn quiet<T>(asks: bool, does: impl FnOnce() -> Result<T, i32>) -> Result<T, i32> {
    static OPEN: Mutex<usize> = Mutex::new(0);
    let open = || OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut now = open();
    if asks {
        *now += 1;
        drop(now);
        let it = does();
        *open() -= 1;
        return it;
    }
    if *now > 0 {
        return Err(QUIET);
    }
    // SAFETY: a plain switch.
    unsafe { SecKeychain::set_user_interaction_allowed(false) };
    let it = does();
    // SAFETY: as above.
    unsafe { SecKeychain::set_user_interaction_allowed(true) };
    it
}

/// One entry. `asks`: the person pressed for it, and the system may ask them.
pub fn one(name: &str, of: &str, asks: bool) -> Option<Zeroizing<Vec<u8>>> {
    says(name, of, asks).ok()
}

/// The same, with the system's own word for a no.
pub fn says(name: &str, of: &str, asks: bool) -> Result<Zeroizing<Vec<u8>>, i32> {
    // SAFETY: the name of a kind of answer.
    let found = quiet(asks, || finds(name, Some(of), unsafe { kSecReturnData }))?;
    found.downcast_ref::<CFData>().map(|bytes| Zeroizing::new(bytes.to_vec())).ok_or(NOTHING)
}

/// The names of all entries. Nobody has to be asked for those.
pub fn names(name: &str) -> Option<Vec<String>> {
    // SAFETY: as above.
    let found = match quiet(false, || finds(name, None, unsafe { kSecReturnAttributes })) {
        Err(NOTHING) => return Some(vec![]),
        found => found.ok()?,
    };
    // SAFETY: a list of what the system knows of each, as it was asked for.
    let found = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(found) };
    let of = |it: CFRetained<CFDictionary<CFString, CFType>>| {
        // SAFETY: a name of the system's.
        it.get(unsafe { kSecAttrAccount })?.downcast_ref::<CFString>().map(ToString::to_string)
    };
    Some(found.iter().filter_map(of).collect())
}

pub fn forget(name: &str, of: &str) {
    let (name, of) = (CFString::from_str(name), CFString::from_str(of));
    // SAFETY: as above.
    unsafe {
        let one = all(&[(kSecClass, kSecClassGenericPassword), (kSecAttrService, &name), (kSecAttrAccount, &of)]);
        _ = quiet(false, || match SecItemDelete(one.as_opaque()) {
            0 => Ok(()),
            why => Err(why),
        });
    }
}

/// The window waits for the second one, and the person for nobody.
#[test]
fn while_the_system_asks_whoever_may_not_ask_hears_a_no_at_once() {
    use std::sync::mpsc::channel;

    let ((asks, asked), (answers, answered)) = (channel(), channel());
    let one = std::thread::spawn(move || {
        quiet(true, || {
            asks.send(()).expect("the test waits");
            answered.recv().expect("an answer");
            Ok("yes")
        })
    });
    asked.recv().expect("the question");
    assert_eq!(quiet(false, || Ok("reached")), Err(QUIET));
    answers.send(()).expect("it waits");
    assert_eq!(one.join().expect("its end"), Ok("yes"));
    assert_eq!(quiet(false, || Ok("reached")), Ok("reached"), "and then it goes on as before");
}
