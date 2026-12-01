//! Your own face. A person sets their own picture (a photo from disk cropped to the disc, or a colour from the twelve
//! with their initials), and it shows wherever their initials disc did: the sidebar's foot, a message's author column,
//! a header's face stack, a menu row, a member list.
//!
//! Those places draw a person from their initials and fill alone, so your fill carries a mark that says the disc is
//! yours ([`own`]): the bit above the 24 colour bits, which `gpui::rgb` never reads. [`super::paint::person_disc`] and
//! `controls::avatar` draw your face as it is now on a disc so marked, and only on it: your picture ([`photo_for`]) or
//! the colour you picked ([`drawn`]), however long ago the fill was read. Nobody else ever wears your photo. Anything
//! that reads a fill as a colour takes [`colour`] first.

/// The mark [`own`] sets on a fill, above its 0xRRGGBB colour.
const OWN: u32 = 1 << 24;

/// `fill` marked as yours: the same colour, drawn as your own face.
pub fn own(fill: u32) -> u32 {
    fill | OWN
}

/// Whether `fill` is your own face's ([`own`]).
pub fn is_own(fill: u32) -> bool {
    fill & OWN != 0
}

/// The colour a fill draws, without [`own`]'s mark.
pub fn colour(fill: u32) -> u32 {
    fill & 0x00ff_ffff
}

thread_local! {
    static PHOTO: std::cell::RefCell<Option<gpui::ImageSource>> = const { std::cell::RefCell::new(None) };
    static COLOUR: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Your picture, already cropped square, or `None` for your initials disc. The app sets it as it starts and whenever you
/// choose or clear it; windows redraw after.
pub fn set_own_photo(photo: Option<gpui::ImageSource>) {
    PHOTO.with(|p| *p.borrow_mut() = photo);
}

/// Your picture, when you set one ([`set_own_photo`]).
pub fn own_photo() -> Option<gpui::ImageSource> {
    PHOTO.with(|p| p.borrow().clone())
}

/// The colour you picked for your disc, or `None` for the one your fill was given. A disc marked yours draws it however
/// long ago its fill was read (a header's face stack built before the pick).
pub fn set_own_colour(fill: Option<u32>) {
    COLOUR.with(|c| c.set(fill.map(colour)));
}

/// The colour a disc handed `fill` draws: the colour you picked on a disc marked yours, else the fill's own.
pub fn drawn(fill: u32) -> u32 {
    match is_own(fill) {
        true => COLOUR.with(std::cell::Cell::get).unwrap_or(colour(fill)),
        false => fill,
    }
}

/// What a disc handed `fill` shows in place of its initials: your picture, on a disc marked yours.
pub fn photo_for(fill: u32) -> Option<gpui::ImageSource> {
    is_own(fill).then(own_photo).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test photo: what an avatar draws is decided by the slot holding one, so any source does.
    fn photo() -> gpui::ImageSource {
        std::path::PathBuf::from("photo.png").into()
    }

    /// Clears your face when the test ends, pass or panic, so a later test on this thread starts with none.
    struct Cleared;
    impl Drop for Cleared {
        fn drop(&mut self) {
            set_own_photo(None);
            set_own_colour(None);
        }
    }

    /// Your fill keeps its colour under the mark: it draws the same, counts as a person's colour, and its initials
    /// take the Pilots' dark eye ink. Another person's fill is never yours.
    #[test]
    fn your_fill_keeps_its_colour_and_is_marked_yours() {
        let sky = crate::marks::person_fill("me", &[]);
        let mine = own(sky);
        assert_ne!(mine, sky, "your fill carries the mark");
        assert!(is_own(mine) && !is_own(sky), "only your fill reads as yours");
        assert_eq!(colour(mine), sky, "the mark leaves the colour alone");
        assert_eq!(gpui::rgb(mine), gpui::rgb(sky), "it draws the same colour");
        assert!(crate::marks::is_person_colour(mine), "it is still a person's colour");
        assert_eq!(crate::marks::initials_ink(mine), crate::marks::initials_ink(sky), "with the same dark initials");
        assert_eq!(own(mine), mine, "marking twice is marking once");
    }

    /// Your photo draws on your own disc and only there: another person's disc keeps their initials while it is set,
    /// and clearing it brings your initials back.
    #[test]
    fn your_photo_draws_on_your_disc_and_nobody_elses() {
        use crate::controls::{avatar, AvatarFace};
        let _cleared = Cleared;
        let (sky, pink) = (crate::marks::person_fill("me", &[]), crate::marks::person_fill("Priya Shah", &["me"]));
        set_own_photo(Some(photo()));
        assert!(own_photo().is_some(), "the slot keeps it");
        assert_eq!(avatar("JL", 28., own(sky)).face(), AvatarFace::Photo, "your disc draws your photo");
        assert!(matches!(avatar("PS", 28., pink).face(), AvatarFace::Initials { .. }), "control: another person keeps their initials");
        assert!(matches!(avatar("JL", 28., sky).face(), AvatarFace::Initials { .. }), "control: the same colour unmarked is not you");
        set_own_photo(None);
        assert_eq!(avatar("JL", 28., own(sky)).face(), AvatarFace::Initials { fill: sky, ink: crate::marks::initials_ink(sky) }, "cleared: your initials on your colour");
    }

    /// A colour you pick draws on every disc marked yours, whatever fill it was handed (a header read before the pick
    /// keeps the old one), and on nobody else's.
    #[test]
    fn a_colour_you_pick_draws_on_every_disc_marked_yours() {
        use crate::controls::{avatar, AvatarFace};
        let _cleared = Cleared;
        let (sky, pink) = (crate::marks::person_fill("me", &[]), crate::marks::person_fill("Priya Shah", &["me"]));
        let initials = |fill: u32| AvatarFace::Initials { fill, ink: crate::marks::initials_ink(fill) };
        set_own_colour(Some(pink));
        assert_eq!(drawn(own(sky)), pink, "your disc handed sky before the pick draws pink");
        assert_eq!(avatar("JL", 28., own(sky)).face(), initials(pink), "with dark initials on it");
        assert_eq!(drawn(sky), sky, "control: another person's sky stays sky");
        assert_eq!(avatar("PS", 28., sky).face(), initials(sky));
        set_own_colour(None);
        assert_eq!(drawn(own(sky)), sky, "no pick: the colour your fill was given");
    }
}
