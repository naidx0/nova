//! The address of a page that lies on another computer of the person, and of what lies beside it. The engine of the browser
//! asks Nova for each of them, and Nova fetches it over the line when it is wanted.
//!
//! Every file has a host of its own, made of its name, below one for its folder. So a page shows what lies beside it and
//! reads nothing of it, as when it lies here, and what it saved for itself stays its own.

use uuid::Uuid;

use crate::{HostId, files};

/// WebView2 plays no film from a scheme of our own, and WebKit gives away no `https:`. No name that ends so is ever anybody's.
const FORM: (&str, &str, &str) =
    if cfg!(windows) { ("https://", ".nova-far-", ".invalid") } else { ("nova-far://", ".p", "") };
/// All of them, for the engine of Windows.
pub const ALL: &str = "https://*.nova-far-*.invalid/*";
/// For the one of a Mac.
pub const SCHEME: &str = "nova-far";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Far {
    pub place: Uuid,
    /// From the folder on, with `/`.
    pub name: String,
    /// Where this file has its own host, when that is another one: a page names what lies beside it as if both had the same.
    pub right: Option<String>,
}

/// The same for as long as the folder has this name on this computer.
pub fn place(on: HostId, folder: &str) -> Uuid {
    Uuid::new_v5(&on.0, folder.as_bytes())
}

fn own(name: &str) -> String {
    format!("f{:016x}", Uuid::new_v5(&Uuid::nil(), name.as_bytes()).as_u64_pair().0)
}

fn host(place: Uuid, name: &str) -> String {
    format!("{}{}{}{}{}", FORM.0, own(name), FORM.1, place.simple(), FORM.2)
}

pub fn address(place: Uuid, name: &str) -> String {
    let sign = |it: u8| match it {
        b'/' | b'-' | b'_' | b'.' | b'~' => (it as char).to_string(),
        _ if it.is_ascii_alphanumeric() => (it as char).to_string(),
        _ => format!("%{it:02X}"),
    };
    format!("{}/{}", host(place, name), name.bytes().map(sign).collect::<String>())
}

/// None for every other address.
pub fn of(address: &str) -> Option<Far> {
    let rest = address.strip_prefix(FORM.0)?;
    let (at, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (first, place) = at.strip_suffix(FORM.2)?.split_once(FORM.1)?;
    let hex = |it: &str, long: usize| it.len() == long && it.bytes().all(|c| c.is_ascii_hexdigit());
    if !first.strip_prefix('f').is_some_and(|it| hex(it, 16)) || !hex(place, 32) {
        return None;
    }
    let place = Uuid::try_parse(place).ok()?;
    let name = files::plain(path.split(['?', '#']).next()?.trim_start_matches('/'));
    let right = (first != own(&name)).then(|| host(place, &name) + path);
    Some(Far { place, name, right })
}

pub fn is(address: &str) -> bool {
    of(address).is_some()
}

/// Whether a page may have what is called so: only what lies in its folder or below, and nothing hidden. A `:` leads to
/// another disk or to what hangs on a file on Windows, and a `\` is a `/` there.
pub fn may(name: &str) -> bool {
    let odd = |c: char| c.is_control() || matches!(c, '\\' | ':');
    name.split('/').all(|it| !it.is_empty() && !it.starts_with('.') && !it.contains(odd))
}

/// The path there as it is compared here, whatever system it is of.
pub fn plain(path: &str) -> String {
    let windows = path.starts_with(r"\\") || path.as_bytes().get(1) == Some(&b':');
    if windows { path.replace('\\', "/") } else { path.into() }
}

/// What this is called from that folder on. None: it lies somewhere else, or behind a hidden name, so a link led out.
pub fn below(folder: &str, path: &str) -> Option<String> {
    let path = plain(path);
    path.strip_prefix(folder)?.strip_prefix('/').filter(|it| may(it)).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: HostId = HostId(Uuid::from_u128(7));

    #[test]
    fn a_page_far_away_has_the_same_address_each_time_and_another_one_for_each_computer_and_folder() {
        let one = address(place(HERE, "/w/shop"), "a b/ü#1.html");
        assert_eq!(one, address(place(HERE, "/w/shop"), "a b/ü#1.html"));
        let it = of(&one).expect("ours");
        assert_eq!((it.name.as_str(), it.right, it.place), ("a b/ü#1.html", None, place(HERE, "/w/shop")));
        assert_ne!(place(HERE, "/w/shop"), place(HERE, "/w/shop2"));
        assert_ne!(place(HERE, "/w/shop"), place(HostId(Uuid::from_u128(8)), "/w/shop"));
        assert!(it.name.len() < one.len() && !one.contains("shop"), "a folder is no page's to know: {one}");
    }

    #[test]
    fn what_a_page_names_beside_it_gets_a_host_of_its_own() {
        let at = place(HERE, "/w");
        let (page, picture) = (address(at, "index.html"), address(at, "in/one.png"));
        // As the engine puts it together from the address of the page.
        let named = page.replace("index.html", "in/one.png?v=2");
        assert_eq!(of(&named).expect("ours").right, Some(picture.clone() + "?v=2"));
        assert_eq!(of(&picture).expect("ours").right, None);
        let host = |it: &str| it.split('/').nth(2).expect("a host").to_owned();
        assert_ne!(host(&page), host(&picture));
    }

    #[test]
    fn no_other_address_is_taken_for_one() {
        let it = address(place(HERE, "/w"), "index.html");
        for other in ["https://example.com/", "file:///w/index.html", "about:blank", "nova-far://p/index.html", ""] {
            assert!(!is(other), "{other}");
        }
        assert!(is(&it) && !is(&format!("https://example.com/?{it}")) && !is(&it.replacen('f', "g", 2)));
        assert_eq!((crate::origin_of(&it), crate::site_of(&it)), (None, None), "it is no site that one signs in to");
    }

    #[test]
    fn a_page_far_away_gets_only_what_lies_in_its_folder_and_below() {
        assert!(["index.html", "in/one.png", "a/b/c d.css", "x..y"].into_iter().all(may));
        for out in ["", "/etc/hosts", "../a.png", "in/../../a.png", ".env", "in/.git/config", r"..\a.png", "C:/a.png"] {
            assert!(!may(out), "{out}");
        }
        for out in ["a.txt:hidden", "in//a.png", "in/", "a\0b", "."] {
            assert!(!may(out), "{out}");
        }
        assert_eq!(below("/w/shop", "/w/shop/in/one.png").as_deref(), Some("in/one.png"));
        assert_eq!(below("C:/shop", r"C:\shop\in\one.png").as_deref(), Some("in/one.png"));
        for out in ["/w/shop2/a.png", "/w/a.png", "/w/shop", "/w/shop/.git/config", "/etc/passwd"] {
            assert_eq!(below("/w/shop", out), None, "{out}");
        }
        // Each written as the engine writes it.
        let page = address(place(HERE, "/w"), "index.html");
        for out in ["..%2F..%2Fetc%2Fhosts", "%2e%2e/a", "in%5C..%5C..%5Ca", "%2Eenv", "C%3A/a"] {
            let it = of(&page.replace("index.html", out)).expect("ours");
            assert!(!may(&it.name), "{out} is {}", it.name);
        }
    }
}
