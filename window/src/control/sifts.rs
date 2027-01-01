//! What one lets through of the Inbox: the sign with all that there is to choose, what is chosen beside it, and the
//! tick that takes all of it. The engine looks for it and counts (`nova_model::brain::Sift`).

use nova_desk::Desk;
use nova_desk::table::{Column, SPANS, Sifted, Span, TOGETHER};
use nova_model::brain::{Feed, Which};
use stencil_kit::MenuItem;
use stencil_ui::{Document, ExitTransition, NodeId, ui};

use super::{Mine, Only, Page, bar, came, change, table, ways};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, in_groups, press};
use crate::start::Icon;

/// So many names stand in the menu. The others one finds by their letters.
const NAMES: usize = 14;
const BUTTON: &str = "filter-by";
/// Not "Clear": that is the word for letters.
pub const RESET: &str = "Reset filters";

/// One thing that is chosen, or hidden.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum One {
    Who(String),
    Feed(String),
    Since(Span),
    Unread,
    On(nova_model::HostId),
    NotWho(String),
    NotFeed(String),
}

impl One {
    /// It is chosen, or no longer.
    fn turns(&self, it: &mut Sifted) {
        let turns = |all: &mut Vec<String>, one: &str| Sifted::turn(all, one);
        match self {
            Self::Who(name) => turns(&mut it.who, name),
            Self::Feed(key) => turns(&mut it.feeds, key),
            Self::NotWho(name) => turns(&mut it.not_who, name),
            Self::NotFeed(key) => turns(&mut it.not_feeds, key),
            Self::Since(span) => it.since = (it.since != Some(*span)).then_some(*span),
            Self::On(on) => it.on = (it.on != Some(*on)).then_some(*on),
            Self::Unread => it.unread = !it.unread,
        }
    }

    fn says(&self, d: &Desk) -> String {
        match self {
            Self::Who(name) => format!("From {name}"),
            Self::Feed(key) => feed(d, key),
            Self::Since(span) => spans(*span).into(),
            Self::Unread => "Unread".into(),
            Self::On(on) => format!("On {}", computer(d, *on)),
            Self::NotWho(name) => format!("{name} hidden"),
            Self::NotFeed(key) => format!("{} hidden", feed(d, key)),
        }
    }
}

fn feed(d: &Desk, key: &str) -> String {
    d.came().feed(key).map_or(key, |it| &*it.name).to_owned()
}

fn spans(span: Span) -> &'static str {
    SPANS.iter().find(|it| it.0 == span).map_or("", |it| it.1)
}

fn computer(d: &Desk, on: nova_model::HostId) -> String {
    d.came_from().into_iter().find(|it| it.0 == on).map_or_else(|| "a computer that is gone".into(), |it| it.1)
}

/// All that is chosen, in the order in which the menu has it.
fn chosen(it: &Sifted) -> Vec<One> {
    let who = it.who.iter().cloned().map(One::Who);
    let feeds = it.feeds.iter().cloned().map(One::Feed);
    let rest = it.since.map(One::Since).into_iter().chain(it.unread.then_some(One::Unread)).chain(it.on.map(One::On));
    let hidden = it.not_who.iter().cloned().map(One::NotWho).chain(it.not_feeds.iter().cloned().map(One::NotFeed));
    who.chain(feeds).chain(rest).chain(hidden).collect()
}

/// Another one is let through. What was marked can be out of sight now, so nothing is.
pub fn turns(nova: &mut Nova, one: &One) {
    change(nova, |page, d| {
        page.lets_go(d);
        page.shuts();
        d.make_table(|it| one.turns(&mut it.sift));
    });
}

/// Several places at once, where there are more than two, or some are chosen already.
fn sources(nova: &Nova, all: &[&Feed]) -> Vec<MenuItem> {
    let on = &nova.desk.table().sift.feeds;
    if all.len() < 3 && on.is_empty() {
        return vec![];
    }
    let alone = nova.desk.came().look.feed.as_ref();
    let line = |it: &&Feed| {
        let key = it.key.clone();
        let does = press(move |n: &mut Nova| {
            // The one that showed alone is among them.
            if let Some(alone) = n.desk.came().look.feed.clone() {
                came::looks(n, |it| it.worth = false);
                n.act(|d| d.make_table(|it| it.sift.feeds = vec![alone]));
            }
            turns(n, &One::Feed(key.clone()));
        });
        let on = on.contains(&it.key) || alone == Some(&it.key);
        MenuItem::new(it.name.clone()).checked(on).on_click(move |doc| does.now(doc))
    };
    all.iter().map(line).collect()
}

/// Everything comes through again.
pub fn clears(nova: &mut Nova) {
    change(nova, |page, d| {
        page.lets_go(d);
        d.make_table(|it| it.sift = Sifted::default());
    });
}

pub fn button(doc: &mut Document, at: NodeId) -> NodeId {
    bar::drop_down(doc, at, BUTTON, "Filter", None, menu)
}

/// The same where there is only room for its sign. Something is taken away by it: it says so.
pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let on = !nova.desk.table().sift.is_empty();
    ui!(retain doc, at => <button id={BUTTON} class="icon" class:on={on} title="Filter" aria-label="Filter" aria-haspopup="menu" on:click={press(menu)}><i:{Icon::Filter}/></button>)
}

fn line(name: String, on: bool, many: u32, one: One) -> MenuItem {
    let does = press(move |n: &mut Nova| turns(n, &one));
    MenuItem::new(name).checked(on).sub(many.to_string()).on_click(move |doc| does.now(doc))
}

/// The menu that waited for its numbers, if nobody went elsewhere meanwhile.
pub fn opens(nova: &mut Nova) {
    let page = &nova.see::<Mine>().0;
    if page.borrow().wants_filters && nova.desk.is_counted() {
        page.borrow_mut().wants_filters = false;
        if nova.desk.came().look.which == Which::Done {
            menu(nova);
        }
    }
}

fn menu(nova: &mut Nova) {
    if !nova.desk.is_counted() {
        nova.see::<Mine>().0.borrow_mut().wants_filters = true;
        return nova.act(Desk::count_came);
    }
    let page = nova.see::<Mine>().0.borrow();
    let (parts, lets) = (ways::items(nova, &page), page.only != Some(Only::Works));
    drop(page);
    let (now, lets) = (nova.desk.table().together, if lets { items(nova) } else { vec![] });
    let group = |(it, name)| choice(name, it == now, move |n: &mut Nova| n.act(|d| d.make_table(|t| t.together = it)));
    let stands = vec![
        MenuItem::submenu("Group by", TOGETHER.map(group).into()),
        MenuItem::submenu("Sort by", table::sorting(nova)),
    ];
    let all = in_groups([parts, lets, stands].map(|it| it.into_iter().map(Some).collect()));
    nova.menu(Under::Node(BUTTON.into()), "Filter", all);
}

/// Everything that there is to choose from.
fn items(nova: &Nova) -> Vec<MenuItem> {
    let (d, sift) = (&nova.desk, nova.desk.table().sift.clone());
    let sifts = d.came().stream().and_then(|it| it.sifts.clone()).unwrap_or_default();
    // What is chosen stands there also when nothing of it is left, so that it can be taken away.
    let with = |all: &[(String, u32)], on: &[String]| {
        let gone = on.iter().filter(|it| !all.iter().any(|one| one.0 == **it)).map(|it| (it.clone(), 0));
        gone.chain(all.iter().cloned()).collect::<Vec<_>>()
    };
    let from = with(&sifts.who, &sift.who).into_iter().take(NAMES.max(sift.who.len()));
    let from: Vec<_> = from.map(|(it, n)| line(it.clone(), sift.who.contains(&it), n, One::Who(it))).collect();
    let when = SPANS.iter().zip(sifts.days.iter().copied());
    let when = when.filter(|(it, n)| *n > 0 || sift.since == Some(it.0));
    let when: Vec<_> = when.map(|(it, n)| line(it.1.into(), sift.since == Some(it.0), n, One::Since(it.0))).collect();
    let on = d.came_from();
    let on = if on.len() > 1 || sift.on.is_some() { on } else { vec![] };
    let on: Vec<_> = on.into_iter().map(|(it, name, n)| line(name, sift.on == Some(it), n, One::On(it))).collect();
    let many = |all: &[(String, u32)], it: &str| all.iter().find(|one| one.0 == it).map_or(0, |one| one.1);
    let people =
        sift.not_who.iter().map(|it| line(it.clone(), true, many(&sifts.not_who, it), One::NotWho(it.clone())));
    let not =
        sift.not_feeds.iter().map(|it| line(feed(d, it), true, many(&sifts.not_feeds, it), One::NotFeed(it.clone())));
    let hidden: Vec<_> = people.chain(not).collect();
    let places = sources(nova, &ways::sources(nova));
    let whom = table::called(d, Column::From);
    let mut all: Vec<_> = [(whom, from), ("Source", places), ("When", when), ("Computer", on), ("Hidden", hidden)]
        .into_iter()
        .filter(|it| !it.1.is_empty())
        .map(|(name, all)| MenuItem::submenu(name, all))
        .collect();
    if sifts.unread > 0 || sift.unread {
        all.push(line("Unread".into(), sift.unread, sifts.unread, One::Unread));
    }
    all
}

/// What shows alone and what is chosen, each with its way out.
pub fn chips(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let all = chosen(&nova.desk.table().sift);
    // When nothing fits, the way out stands under the sentence that says so.
    let (many, some) = (all.len(), table::lines(&nova.desk, page).many() > 0);
    let apart = ways::apart(nova, page);
    ui!(retain doc, at => <div>if many > 0 || apart.is_some() {
        <div class="sifts" role="group" aria-label="Filters">
            for (name, only, which) in apart, key = name {
                <button class="act sift" data-does="whole" title="Back to the whole Inbox" aria-label={format!("{name}, back to the whole Inbox")} exit={ExitTransition::class("bye")}
                    on:click={press(move |n| came::part(n, only, which))}><span class="fades">{name}</span><i:{Icon::X12}/></button>
            }
            for one in all.iter(), key = one.clone() {
                <button class="act sift" data-does="unsift" title="Take this filter away" aria-label={format!("{}, take this filter away", one.says(&nova.desk))} exit={ExitTransition::class("bye")}
                    on:click={{ let one = one.clone(); press(move |n| turns(n, &one)) }}><span class="fades">{one.says(&nova.desk)}</span><i:{Icon::X12}/></button>
            }
            if many > 1 && some { <button id="reset-filters" class="act bare sift-clear" on:click={press(clears)}>{RESET}</button> }
        </div>
    }</div>)
}

/// "Nothing from Ada Byron in Linear."
pub fn nothing(d: &Desk) -> Option<String> {
    let it = &d.table().sift;
    if it.is_empty() {
        return None;
    }
    let any = |all: Vec<String>| match &all[..] {
        [] => String::new(),
        [one] => one.clone(),
        [some @ .., last] => format!("{} or {last}", some.join(", ")),
    };
    let mut says = if it.unread { "Nothing unread".to_owned() } else { "Nothing".to_owned() };
    let mut add = |word: &str, what: String| {
        if !what.is_empty() {
            says += &format!(" {word} {what}");
        }
    };
    add("from", any(it.who.clone()));
    add("in", any(it.feeds.iter().map(|key| feed(d, key)).collect()));
    add("on", it.on.map(|on| computer(d, on)).unwrap_or_default());
    says += &match it.since {
        Some(Span::Today) => " today".to_owned(),
        Some(span) => format!(" in the {}", spans(span).to_lowercase()),
        None => String::new(),
    };
    // Only what is hidden is left.
    if says == "Nothing" {
        says += " but what is hidden";
    }
    Some(says + ".")
}

/// Takes all that the filters let through, or lets go of it. Those that are not here yet are asked for first.
pub fn takes_all(nova: &mut Nova) {
    change(nova, |page, d| {
        if page.has_taken() || page.wants_all {
            page.wants_all = false;
            return page.lets_go(d);
        }
        page.wants_all = true;
        if d.came().stream().is_some_and(|it| it.more) {
            d.look_for(|it| it.count = nova_desk::came::MOST);
        }
        page.takes_wanted(d);
    });
}

impl Page {
    /// All of them are here now, so they are taken.
    pub fn takes_wanted(&mut self, d: &Desk) {
        let came = d.came();
        if !self.wants_all || came.stream().is_some_and(|it| it.more) && came.many() < came.look.count as usize {
            return;
        }
        self.wants_all = false;
        table::takes_every(self, d);
    }
}

/// The tick over all others: whole when all are taken, half when some are.
pub fn tick(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (taken, all) = (page.many_taken(), table::lines(&nova.desk, page).many());
    let more = nova.desk.came().stream().is_some_and(|it| it.more);
    let whole = taken > 0 && taken >= all && !more;
    let says = if taken > 0 { "Let go of all, Escape" } else { "Choose all" };
    ui!(retain doc, at => <button id="take-all" class="icon mail-box" class:some={taken > 0 && !whole} class:whole={whole} disabled={all == 0 && taken == 0} role="checkbox" aria-checked={if whole { "true" } else if taken > 0 { "mixed" } else { "false" }} aria-busy={page.wants_all.to_string()} title={says} aria-label={says} on:click={press(takes_all)}>
        if taken > 0 && !whole { <i class="half"></i> } else { <i:{Icon::Check12}/> }
    </button>)
}
