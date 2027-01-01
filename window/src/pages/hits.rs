//! What a new page offers: the sites used most, what runs on this computer and pages that were closed lately, and while
//! one types only what fits. It draws nothing, so both windows have it.

use nova_desk::{Desk, words};
use nova_model::{Kind, Ms, Thing, ThingId};

use super::known::{Known, Visit, bare, rest, site};
use super::names;
use super::ports::Asked;
use crate::setup;

const SITES: usize = 5;
const FITS: usize = 7;
const FEW: usize = 3;

/// One that can be chosen, and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub is: Is,
    pub address: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Is {
    /// What was typed, as an address.
    Typed,
    /// What was typed is looked for.
    Look,
    Known,
    /// What was typed is the name of a well-known site.
    Named,
    Runs,
    Closed(ThingId),
    /// It stands in a tab.
    Open(ThingId),
    /// What is meant stands in a tab already, so Enter goes there.
    There(ThingId),
}

/// In a new tab: what is meant first is open under this very address. Where in it one is, behind `#`, counts only when it was
/// said: it can be another letter. `at`: where an open page is now, which the desk hears only when it has loaded.
pub fn already(all: &mut Vec<Hit>, desk: &Desk, at: impl Fn(&Thing) -> Option<String>) {
    let Some(first) = all.first().filter(|it| it.is != Is::Look) else { return };
    let parts = |address: &str| {
        let (page, place) = address.split_once('#').unwrap_or((address, ""));
        (bare(page).to_owned(), place.to_owned())
    };
    let (page, place) = parts(&first.address);
    let is_meant = |url: &str| {
        let (its, at) = parts(url);
        its == page && (place.is_empty() || at == place)
    };
    let Some(there) = desk.open_pages().find(|t| at(t).is_some_and(|it| is_meant(&it))) else { return };
    let name = if first.is == Is::Typed { named(&there.name, &first.address) } else { first.name.clone() };
    let it = Hit { is: Is::There(there.id), address: first.address.clone(), name };
    all.retain(|hit| hit.is != Is::Open(there.id));
    all[0] = it;
}

pub fn named(title: &str, address: &str) -> String {
    // One that calls itself "/" has said nothing.
    if title.contains(char::is_alphanumeric) { title.trim().into() } else { site(address).into() }
}

#[test]
fn a_page_without_a_name_has_that_of_its_site() {
    let at = "http://localhost:5310/";
    assert_eq!([named(" ", at), named("/", at), named(" Bakery ", at)], ["localhost:5310", "localhost:5310", "Bakery"]);
}

/// Everything there is to choose, in the order in which it stands there. `from`: the page where one types.
pub fn hits(typed: &str, known: &Known, here: &Asked, desk: &Desk, now: Ms, from: Option<ThingId>) -> Vec<Hit> {
    let typed = typed.trim();
    if setup::is_link(typed) {
        return vec![];
    }
    let hit = |is, title: &str, address: &str| Hit { is, address: address.into(), name: named(title, address) };
    let visit = |v: &Visit| hit(Is::Known, &v.title, &v.address);
    let runs = here.all().into_iter().map(|it| hit(Is::Runs, &it.name, &it.address()));
    let closed = desk.closed_pages().filter_map(|t| {
        let Kind::Page { url, .. } = &t.kind else { return None };
        Some(hit(Is::Closed(t.id), &t.name, url))
    });
    if typed.starts_with("tide") {
        return crate::vault::hits().into_iter().map(|(name, who)| hit(Is::Known, name, who)).collect();
    }
    if typed.is_empty() {
        // Under a new page the sites are a row of pictures.
        if from.is_none() {
            return runs.take(FEW).collect();
        }
        let sites = known.sites(now, SITES).into_iter().map(visit);
        return sites.chain(runs.take(FEW)).chain(closed.take(FEW)).collect();
    }
    let low = typed.to_lowercase();
    let has = |hit: &Hit| {
        let all = format!("{} {}", bare(&hit.address), hit.name).to_lowercase();
        low.split_whitespace().all(|part| all.contains(bare(part)))
    };
    let there = desk.open_pages().filter(|t| Some(t.id) != from).filter_map(|t| {
        let Kind::Page { url, .. } = &t.kind else { return None };
        // What was looked for is offered nowhere.
        (!desk.looked_for(url)).then(|| hit(Is::Open(t.id), &t.name, url))
    });
    let open: Vec<_> = there.collect();
    // Under the name that it was found by: its tab hears a new one only a little later.
    let tab_of = |of: &Hit| {
        let there = open.iter().find(|it| bare(&it.address) == bare(&of.address))?;
        Some(Hit { name: if of.is == Is::Typed { there.name.clone() } else { of.name.clone() }, ..there.clone() })
    };
    let mut fits: Vec<_> = known.like(typed, now, FITS).into_iter().map(visit).collect();
    fits.extend(open.iter().filter(|it| has(*it)).cloned());
    fits.extend(runs.filter(has));
    fits.extend(closed.filter(has).take(FEW));
    let mut seen = std::collections::HashSet::new();
    fits.retain(|hit| seen.insert(bare(&hit.address).to_string()));
    let address = words::address(typed).map(|(address, name)| Hit { is: Is::Typed, address, name });
    let look = desk.search(typed).map(|(address, name)| Hit { is: Is::Look, address, name });
    // Half a name that begins a site one knows means that site, as in every browser.
    let half = |hit: &&Hit| address.is_none() && rest(typed, &hit.address).is_some();
    let first = known.meant(typed, now).map(visit).or_else(|| fits.first().filter(half).cloned());
    // So does the whole name of a well-known one, unless it is a word that one also looks for.
    let (word, name) = names::site(typed).into_iter().partition::<Vec<_>, _>(|_| names::is_word(typed));
    let first = first.or_else(|| name.into_iter().next());
    // Where it stands in a tab already one can also go there.
    let beside = first.as_ref().or(address.as_ref()).and_then(tab_of);
    let stands =
        |hit: &Hit| [&first, &address, &beside].into_iter().flatten().any(|a| bare(&a.address) == bare(&hit.address));
    // Nobody has to be led to where they are.
    let own = from.and_then(|it| desk.thing(it)).and_then(|t| match &t.kind {
        Kind::Page { url, .. } => Some(bare(url)),
        _ => None,
    });
    fits.retain(|hit| word.iter().all(|it| bare(&it.address) != bare(&hit.address)));
    fits.splice(0..0, word);
    fits.retain(|hit| !stands(hit) && Some(bare(&hit.address)) != own);
    fits.truncate(FITS);
    let fits = fits.into_iter().map(|hit| tab_of(&hit).unwrap_or(hit));
    let same = first.as_ref().zip(address.as_ref()).is_some_and(|(a, b)| bare(&a.address) == bare(&b.address));
    let address = address.filter(|_| !same);
    first.into_iter().chain(address).chain(beside).chain(look).chain(fits).collect()
}
