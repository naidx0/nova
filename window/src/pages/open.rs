//! The pages that are open in this window, for who asks what they take.

use nova_desk::View;
use nova_model::ThingId;

use super::hits::named;
use super::seen;
use crate::nova::Nova;

pub struct Stands {
    pub thing: ThingId,
    pub name: String,
    /// The session whose agent has it. Nothing: it is the person's own.
    pub by: Option<String>,
    /// Gigabytes, where its program is its own and the system says it.
    pub weighs: Option<f32>,
}

/// The person's own as their tabs stand, and then those of agents. They keep their places while their numbers change.
pub fn open(nova: &Nova) -> Vec<Stands> {
    let web = seen(nova);
    let tabs: Vec<ThingId> = nova
        .desk
        .tabs()
        .into_iter()
        .flat_map(|tab| [tab.main].into_iter().chain(tab.inside))
        .filter_map(View::thing)
        .collect();
    let mut all: Vec<_> = web.open.iter().filter_map(|(thing, page)| Some((*thing, page, page.id?))).collect();
    all.sort_by_cached_key(|(thing, page, _)| {
        (!page.mine, tabs.iter().position(|it| it == thing).unwrap_or(usize::MAX), *thing)
    });
    all.into_iter()
        .map(|(thing, page, id)| {
            let its = nova.desk.thing(thing).filter(|_| !page.mine).and_then(|it| it.from.or(it.with));
            let weighs = web.pages.as_ref().and_then(|pages| pages.weighs(id));
            #[cfg(test)]
            let weighs = weighs.or_else(|| web.weighs.get(&id).copied());
            Stands {
                thing,
                name: named(&page.title, &page.address),
                by: its.map(|it| nova.desk.look(View::Thing(it)).name.to_owned()),
                weighs: weighs.map(|it| (it as f64 / f64::from(1 << 30)) as f32),
            }
        })
        .collect()
}

/// The person closes it, also while its agent has it.
pub fn close(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| {
        d.end_tool(View::Thing(thing));
        if d.needs_page(thing) {
            d.settle(thing, true);
        }
    });
}
