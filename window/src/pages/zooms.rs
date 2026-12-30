//! How large the person has each site. It is so in every tab of it, and the next time too.

use std::collections::BTreeMap;

use nova_model::ThingId;

use super::known::site;
use super::{page, seen, web};
use crate::nova::Nova;

const PIECE: &str = "zooms";

#[derive(Default)]
pub struct Zooms(BTreeMap<String, f64>);

impl Zooms {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let all = kept.iter().find(|(name, _)| name == PIECE);
        Self(all.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default())
    }

    pub fn of(&self, address: &str) -> f64 {
        self.0.get(site(address)).copied().unwrap_or(1.0)
    }
}

/// The page is at a site now, which may be another one than before.
pub fn arrives(nova: &mut Nova, thing: ThingId) {
    let web = seen(nova);
    let Some(page) = page(nova, thing).filter(|it| it.mine) else { return };
    let to = web.zooms.of(&page.address);
    if (page.zoom - to).abs() > 0.001 {
        web.with(thing, |pages, id| pages.zoom(id, to));
        #[cfg(test)]
        super::web(nova).did(thing, format_args!("zoom {to}"));
    }
}

/// The person made it larger or smaller.
pub fn chosen(nova: &mut Nova, thing: ThingId) {
    let Some(page) = page(nova, thing).filter(|it| it.mine && it.address.starts_with("http")) else { return };
    let (name, zoom) = (site(&page.address).to_owned(), page.zoom);
    if (seen(nova).zooms.of(&page.address) - zoom).abs() < 0.001 {
        return;
    }
    let all = &mut web(nova).zooms.0;
    if (zoom - 1.0).abs() < 0.001 {
        all.remove(&name)
    } else {
        all.insert(name.clone(), zoom)
    };
    let bytes = serde_json::to_vec(all).ok();
    nova.keep(PIECE, bytes);
    let same: Vec<_> =
        seen(nova).open.iter().filter(|(at, it)| **at != thing && site(&it.address) == name).map(|it| *it.0).collect();
    same.into_iter().for_each(|it| arrives(nova, it));
}

#[test]
fn a_site_keeps_its_size_over_a_restart_under_each_of_its_names() {
    let kept = Zooms(BTreeMap::from([("small.example".to_owned(), 1.5)]));
    let again = Zooms::read(&[(PIECE.into(), serde_json::to_vec(&kept.0).unwrap())]);
    assert_eq!(again.of("https://www.small.example/page"), 1.5);
    assert_eq!((again.of("https://other.example/"), Zooms::read(&[]).of("x")), (1.0, 1.0));
}
