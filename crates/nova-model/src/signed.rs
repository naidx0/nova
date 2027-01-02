//! At which websites the person is signed in on each of their computers, and since when. And what they signed out of: one word
//! for one thing on one computer. All computers of the person keep it, so it also comes to one that is off now.
//!
//! Nothing in here signs in to anything, and nobody reads from it who somebody is there: a site by its name, the house of its
//! address and since when. No name, no password and no cookie. Only the person's own computers hear it, and never a guest.

use crate::{HostId, Ms, ServerId, files, origin_of, site_of};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Not,
};

/// Nobody has so many. Of more the newest stay.
pub const MOST: usize = 2_000;
/// So long a window that knows nothing of it may be shut until the name of a site goes at which one is signed out. And so long
/// another computer may be off until it hears nothing any more of what was done.
pub const FORGETS: Ms = 90 * 24 * 60 * 60 * 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedSite {
    /// What belongs to one owner, see `site_of`.
    pub site: String,
    /// Where one signs in, without the way there.
    pub address: String,
    /// Not any more, when it is not so.
    pub on: bool,
    /// Since when that is so, by the clock of that computer.
    pub at: Ms,
}

impl SignedSite {
    /// Only the house: all else in an address may say who somebody is or let them in. Nothing for what is no website, and for
    /// one that runs on that very computer: on another one it is not the same.
    pub fn plain(self) -> Option<Self> {
        let Self { address, on, at, .. } = self;
        let site = site_of(&address).filter(|_| files::local(&address).is_none())?;
        Some(Self { site, address: origin_of(&address)?, on, at })
    }
}

/// What one signs out of, as it is called on the computer that this is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutOf {
    /// Whatever somebody is signed in to there.
    All,
    /// See `SignedSite::site`.
    Site(String),
    /// Its key, too, where one gave it a key in place of signing in.
    Service(ServerId),
    /// An agent, and which of its accounts: see `account_key`.
    Account(String),
    /// One of the plans that an agent works with, which its program is signed out of one at a time: the agent, and the plan by
    /// how its models begin, see `plan_of`.
    Plan(String, String),
    Github,
    /// A newer Nova said it. It is kept and given on for the one that knows it.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// The person signs out of this on that computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignOut {
    pub of: OutOf,
    pub on: HostId,
    /// When they said so, by the clock of that computer. Who signed in there later stays signed in.
    pub at: Ms,
    /// They took it back before it was done.
    #[serde(default, skip_serializing_if = "Not::not")]
    pub stays: bool,
    /// Nobody is signed in there any more, or nobody was.
    #[serde(default, skip_serializing_if = "Not::not")]
    pub done: bool,
}

impl SignOut {
    /// Somebody has still to do it.
    pub fn waits(&self) -> bool {
        !self.done && !self.stays
    }

    /// Nobody has to hear of it any more.
    pub fn is_over(&self, now: Ms) -> bool {
        !self.waits() && now - self.at >= FORGETS
    }

    /// Of two words about the same the one that counts is said later. What was done before it was taken back is done.
    pub fn after(&self, had: &Self) -> bool {
        (self.at, self.done, self.stays) > (had.at, had.done, had.stays)
    }

    /// Of all these the one that counts about each thing on each computer. They stand as they came first.
    pub fn last(all: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let (mut last, mut known): (Vec<Self>, HashMap<_, usize>) = (vec![], HashMap::new());
        for it in all {
            match known.entry((it.on, it.of.clone())) {
                Entry::Occupied(had) if it.after(&last[*had.get()]) => last[*had.get()] = it,
                Entry::Occupied(_) => {}
                Entry::Vacant(new) => {
                    new.insert(last.len());
                    last.push(it);
                }
            }
        }
        last
    }
}

/// What one computer says of it, all of it each time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    /// By name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<SignedSite>,
    /// Also what is for another computer of the person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outs: Vec<SignOut>,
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
            ("https://login.shop.example/in", "shop.example", "https://login.shop.example"),
            ("https://login.shop.example/in?user=ada&token=x#y", "shop.example", "https://login.shop.example"),
            ("https://ada:word@Shop.example/in", "shop.example", "https://shop.example"),
            ("https://shop.example?user=ada/x", "shop.example", "https://shop.example"),
            ("http://192.168.1.4:3000/", "192.168.1.4:3000", "http://192.168.1.4:3000"),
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
