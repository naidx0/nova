//! At which websites the person is signed in on each of their computers, and since when.
//!
//! Nothing in here signs in to anything, and nobody reads from it who somebody is there: a site by its name, where its form
//! stands and since when. No name, no password and no cookie. Only the person's own computers hear it, and never a guest.

use crate::{Ms, files, origin_of, site_of};
use serde::{Deserialize, Serialize};

/// Nobody has so many. Of more the newest stay.
pub const MOST: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedSite {
    /// What belongs to one owner, see `site_of`.
    pub site: String,
    /// Where one signs in.
    pub address: String,
    /// Not any more, when it is not so.
    pub on: bool,
    /// Since when that is so, by the clock of that computer.
    pub at: Ms,
}

impl SignedSite {
    /// Without what may say who somebody is or let them in: what was asked for, and a name or a word before the house. Nothing
    /// for what is no website, and for one that runs on that very computer: on another one it is not the same.
    pub fn plain(self) -> Option<Self> {
        let Self { address, on, at, .. } = self;
        let site = site_of(&address).filter(|_| files::local(&address).is_none())?;
        let way = files::parts(&address).2.split(['?', '#']).next().unwrap_or_default();
        Some(Self { site, address: format!("{}{way}", origin_of(&address)?), on, at })
    }
}

/// What one computer says of it, all of it each time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    /// By name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<SignedSite>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(address: &str) -> Option<(String, String)> {
        let it = SignedSite { site: "another.example".into(), address: address.into(), on: true, at: 7 };
        it.plain().map(|it| (it.site, it.address))
    }

    #[test]
    fn a_site_says_where_one_signs_in_and_nothing_of_who() {
        for (address, site, left) in [
            ("https://login.shop.example/in", "shop.example", "https://login.shop.example/in"),
            ("https://login.shop.example/in?user=ada&token=x#y", "shop.example", "https://login.shop.example/in"),
            ("https://ada:word@Shop.example/in", "shop.example", "https://shop.example/in"),
            ("https://shop.example?user=ada/x", "shop.example", "https://shop.example"),
            ("http://192.168.1.4:3000/", "192.168.1.4:3000", "http://192.168.1.4:3000/"),
        ] {
            assert_eq!(plain(address), Some((site.into(), left.into())), "{address}");
        }
        for none in
            ["file:///shop/a.html", "about:blank", "shop.example", "http://localhost:3000/", "https://127.0.0.1/", ""]
        {
            assert_eq!(plain(none), None, "{none}");
        }
    }
}
