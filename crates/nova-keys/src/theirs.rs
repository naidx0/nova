//! The one entry of another browser that opens what it keeps for its person. Only the person's own press leads here. The
//! system asks them in its own window; Nova never asks for the password of the Mac.

use zeroize::Zeroizing;

use crate::older;

/// Why there is no key. Each of them is the end of that press: nothing asks a second time by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// The person said no.
    Denied,
    /// The keychain is locked, or the system may not ask now.
    Shut,
    /// This browser keeps no key here.
    Missing,
    /// The system has another reason, by its number.
    Other(i32),
}

/// `asks`: the system may ask the person. It waits for their answer, so never where the window draws.
pub fn opens_theirs(name: &str, of: &str, asks: bool) -> Result<Zeroizing<Vec<u8>>, No> {
    older::says(name, of, asks).map_err(|why| means(why, asks))
}

fn means(why: i32, asked: bool) -> No {
    match why {
        older::NOTHING => No::Missing,
        // One is the button, the other a window that was closed. The system says the first one too when it may not ask.
        -25293 | -128 if asked => No::Denied,
        -25293 | older::QUIET => No::Shut,
        why => No::Other(why),
    }
}

#[test]
fn a_no_of_the_person_is_none_of_the_others() {
    let all = [-25293, -128, -25308, -25300, -50].map(|why| means(why, true));
    assert_eq!(all, [No::Denied, No::Denied, No::Shut, No::Missing, No::Other(-50)]);
    assert_eq!(means(-25293, false), No::Shut, "nobody was asked");
}
