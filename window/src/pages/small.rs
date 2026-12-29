//! A picture of a page that nobody has open, for the card that names it. The engine draws it unseen, with none of the
//! person's sign-ins, and closes it at once.

use nova_pages::{News as Says, PageId};
use stencil_image::{Limits, PremulBitmap};

use super::{AGENTS, start, web};
use crate::nova::Nova;

/// More at once would be felt.
const MOST: usize = 2;

pub type Then = Box<dyn FnOnce(&mut Nova, Option<PremulBitmap>)>;

/// Those that wait until one of them is made.
#[derive(Default)]
struct Waits(std::collections::VecDeque<(String, Then)>);

/// A page that is not there by then has no picture, and keeps no other one waiting.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(12);

/// Nothing where there is no engine.
pub fn small(nova: &mut Nova, address: &str, then: impl FnOnce(&mut Nova, Option<PremulBitmap>) + 'static) {
    if web(nova).small.len() >= MOST {
        return nova.my::<Waits>().0.push_back((address.into(), Box::new(then)));
    }
    let pages = if start(nova) { web(nova).pages.clone() } else { None };
    let Some(pages) = pages else { return then(nova, None) };
    let id = pages.open(AGENTS, address);
    web(nova).small.insert(id, Box::new(then));
    let post = nova.post();
    _ = std::thread::spawn(move || {
        std::thread::sleep(LONGEST);
        post.send(move |n| ends(n, id, None));
    });
}

/// What the engine says of a page that is no thing.
pub fn hear(nova: &mut Nova, id: PageId, says: &Says) {
    let Some(pages) = web(nova).pages.clone().filter(|_| web(nova).small.contains_key(&id)) else { return };
    match says {
        Says::Loaded { ok: true } => {
            let post = nova.post();
            pages.still(id, move |bytes| post.send(move |n| ends(n, id, bytes)));
        }
        Says::Loaded { ok: false } | Says::Failed(_) | Says::Asks(_) => ends(nova, id, None),
        _ => {}
    }
}

fn ends(nova: &mut Nova, id: PageId, bytes: Option<Vec<u8>>) {
    let web = web(nova);
    let Some(then) = web.small.remove(&id) else { return };
    web.close(id);
    // From a screen with fine dots it is twice as wide as the page.
    then(nova, bytes.and_then(|bytes| Limits::EMBEDDED.decode_premul(&bytes)).map(|it| no_wider(it, 2_000)));
    if let Some((address, then)) = nova.my::<Waits>().0.pop_front() {
        small(nova, &address, then);
    }
}

pub fn no_wider(mut dots: PremulBitmap, than: u32) -> PremulBitmap {
    while dots.width > than {
        dots = stencil_image::halve(&dots);
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of five pages under one answer only two ever had a picture.
    #[test]
    fn a_page_waits_for_its_small_picture_while_others_are_made() {
        let mut s = crate::tests::Screen::new();
        let nova = &mut s.window.nova;
        let came = std::rc::Rc::new(std::cell::Cell::new(false));
        for id in [901, 902] {
            web(nova).small.insert(PageId(id), Box::new(|_, _| ()));
        }
        let told = came.clone();
        small(nova, "file:///shop/third.html", move |_, _| told.set(true));
        assert!(!came.get(), "it was given up");
        ends(nova, PageId(901), None);
        assert!(came.get(), "its turn came");
        assert_eq!((web(nova).small.len(), nova.my::<Waits>().0.len()), (1, 0));
    }
}
