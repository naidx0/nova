//! A picture of a page that nobody has open, for the card that names it. The engine draws it unseen, with none of the
//! person's sign-ins, and closes it at once.

use nova_pages::{News as Says, PageId};
use stencil_image::{Limits, PremulBitmap};

use super::{AGENTS, start, web};
use crate::nova::{Nova, Post};

/// More at once would be felt.
const MOST: usize = 2;

pub type Then = Box<dyn FnOnce(&mut Nova, Option<PremulBitmap>)>;

/// Those that wait until one of them is made.
#[derive(Default)]
struct Waits(std::collections::VecDeque<(String, Then)>);

/// A page that is not there by then has no picture, and keeps no other one waiting.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(12);

/// Whether an engine could draw one. It is asked before a place is made for its picture.
pub fn can(nova: &Nova) -> bool {
    let web = super::seen(nova);
    #[cfg(test)]
    if !web.small.is_empty() {
        return true;
    }
    web.pages.is_some() || nova.window.is_some() && web.trouble.is_none()
}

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
            pages.still(id, move |bytes| came(post, id, bytes));
        }
        Says::Loaded { ok: false } | Says::Failed(_) | Says::Asks(_) => ends(nova, id, None),
        _ => {}
    }
}

fn came(post: Post, id: PageId, bytes: Option<Vec<u8>>) {
    std::thread::spawn(move || {
        // From a screen with fine dots it is twice as wide as the page.
        let dots = bytes.and_then(|bytes| unpacked(&bytes)).map(|it| no_wider(it, 2_000));
        post.send(move |n| ends(n, id, dots));
    });
}

/// The picture of a whole page takes 10 to 70 ms, so never on the thread of the window.
pub fn unpacked(bytes: &[u8]) -> Option<PremulBitmap> {
    #[cfg(test)]
    UNPACKED.set(UNPACKED.get() + 1);
    Limits::EMBEDDED.decode_premul(bytes)
}

#[cfg(test)]
thread_local! {
    /// How many were unpacked on this thread.
    pub static UNPACKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn ends(nova: &mut Nova, id: PageId, dots: Option<PremulBitmap>) {
    let web = web(nova);
    let Some(then) = web.small.remove(&id) else { return };
    web.close(id);
    then(nova, dots);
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

/// As if so many were being made that every other one waits.
#[cfg(test)]
pub fn fills(nova: &mut Nova) {
    for id in [901, 902] {
        web(nova).small.insert(PageId(id), Box::new(|_, _| ()));
    }
}

/// The next one that waits looks like that.
#[cfg(test)]
pub fn shows(nova: &mut Nova, dots: PremulBitmap) {
    let (_, then) = nova.my::<Waits>().0.pop_front().unwrap();
    then(nova, Some(dots));
}

/// The next one that waits comes to nothing.
#[cfg(test)]
pub fn fails(nova: &mut Nova) {
    let (_, then) = nova.my::<Waits>().0.pop_front().unwrap();
    then(nova, None);
}

#[cfg(test)]
pub fn waits(nova: &Nova) -> usize {
    nova.see::<Waits>().0.len()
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
        fills(nova);
        let told = came.clone();
        small(nova, "file:///shop/third.html", move |_, _| told.set(true));
        assert!(!came.get(), "it was given up");
        ends(nova, PageId(901), None);
        assert!(came.get(), "its turn came");
        assert_eq!((web(nova).small.len(), nova.my::<Waits>().0.len()), (1, 0));
    }

    #[test]
    fn the_picture_of_a_page_is_unpacked_elsewhere() {
        let mut s = crate::tests::Screen::new();
        let (dot, mut bytes) = (stencil_ui::color::Rgba8([40, 40, 40, 255]), vec![]);
        stencil_image::encode_png(2_560, 1_600, &vec![dot; 2_560 * 1_600], &mut bytes).unwrap();
        let wide = std::rc::Rc::new(std::cell::Cell::new(0));
        let told = wide.clone();
        let then = move |_: &mut Nova, it: Option<PremulBitmap>| told.set(it.map_or(1, |it| it.width));
        web(&mut s.window.nova).small.insert(PageId(901), Box::new(then));
        came(s.window.nova.post(), PageId(901), Some(bytes));
        s.until("its picture", |_| wide.get() > 0);
        assert_eq!((wide.get(), UNPACKED.get()), (1_280, 0), "the window waits for none");
    }
}
