//! The skills as a table, at the right of what one has. A head sorts, typing finds, and only the rows in sight are built.
//! What stands in it says `skills`. One that is pressed opens in the place of the table.

use nova_desk::connected::here;
use nova_desk::{Desk, known, words};
use nova_model::{Ms, WorkspaceId};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, ScrollBlock, Tag, ui};

use super::skills::{self, By, Facts, Fit, One, Row};
use super::{At, Links, Page, connect, links, row, shop, wall};
use crate::clock;
use crate::float::Under;
use crate::marks::listed;
use crate::nova::Nova;
use crate::once::once;
use crate::press::{drawn, hand, item, press, soon, typing};
use crate::start::Icon;

pub const FIND: &str = "find-skills";
const IN: &str = "skills-in";
/// From this room on, for all of the page, there is one for each column. With less than the second one only the last use.
const WIDE: f32 = 920.0;
const SMALL: f32 = 600.0;

/// How much room there is. It is known once it was laid out.
pub fn fits(wide: f32) -> Fit {
    match wide {
        WIDE.. => Fit::Wide,
        SMALL.. => Fit::Middle,
        _ => Fit::Small,
    }
}

/// After it was laid out: other columns when there is other room, and the rows that came in sight.
pub fn fit(doc: &mut Document, area: NodeId, nova: &Nova) {
    let page = nova.see::<Links>().0.borrow();
    let Some(shop) = drawn(doc, ".shop") else { return };
    let now = fits(doc.box_size(shop).w);
    if now != page.skills.fit {
        soon(doc, move |n| links(n, |page, _| page.skills.fit = now));
    }
    let list = doc.query_all_in(area, ".skill-rows").ok().and_then(|all| all.first().copied());
    if let Some(list) = list.filter(|list| doc.items_pending(*list)) {
        bind(doc, list, nova, &page);
    }
}

/// Nobody knows how often one was used that came before that was counted.
const BEFORE: &str = "Not counted before 0.0.12";

/// The columns beside the name. One that would say nothing stays out.
fn columns(d: &Desk, page: &Page) -> Vec<(By, &'static str, &'static str, u16)> {
    let skills = &page.skills;
    let known = skills.says(|it| it.adds.is_some());
    let wide = skills.fit == Fit::Wide;
    let mut all = vec![];
    if wide && skills.differ(d) {
        all.push((By::In, "of-in", "Works in", 92));
    }
    if wide && skills.says(|it| it.here.is_some()) {
        all.push((By::Added, "of-added", "Added", 90));
    }
    if wide && known {
        all.push((By::Used, "of-used", "Used", 60));
    }
    if skills.fit != Fit::Small && known {
        all.push((By::Adds, "of-adds", "Words each session", if wide { 122 } else { 88 }));
    }
    if !wide && known {
        all.push((By::Used, "of-used", "Last used", 76));
    }
    all
}

/// "Yesterday", "Monday", "3 December".
fn day(d: &Desk, at: Ms) -> String {
    words::capital(&words::day_alone(at, d.now(), wall()))
}

/// By nobody since it came, or nobody counted then.
fn none(it: &Facts) -> &'static str {
    if it.never { "Never" } else { BEFORE }
}

fn times(it: &Facts) -> String {
    words::many(it.times as usize, "time", "times")
}

/// The whole of it: when, and which agent.
fn used(d: &Desk, it: &Facts) -> Option<String> {
    let (at, agent) = it.last.as_ref()?;
    let label = |h: usize| Some(d.agents_at(h)?.iter().find(|it| it.name == *agent)?.label.clone());
    let label = here(d).and_then(label).or_else(|| Some(known::label(agent)?.to_owned()));
    let by = label.map(|it| format!(" by {it}")).unwrap_or_default();
    Some(format!("Last used {}{by}", words::used_ago(*at, d.now(), wall())))
}

/// What stands in this column, and what the pointer says there.
fn cell(d: &Desk, fit: Fit, by: By, it: &One) -> (String, String) {
    let facts = &it.facts;
    let known = facts.adds.is_some();
    match by {
        By::In => (skills::works_in(d, it), skills::works_in(d, it)),
        By::Added => (facts.here.map(|at| day(d, at)).unwrap_or_default(), String::new()),
        By::Adds => (facts.adds.map(|n| n.to_string()).unwrap_or_default(), String::new()),
        By::Used if !known => Default::default(),
        By::Used => match (&facts.last, fit) {
            (None, _) if facts.never => (none(facts).into(), String::new()),
            (None, _) => (String::new(), BEFORE.into()),
            (Some(_), Fit::Wide) => (facts.times.to_string(), used(d, facts).unwrap_or_default()),
            (Some((at, _)), _) => (day(d, *at), used(d, facts).unwrap_or_default()),
        },
        By::Name => Default::default(),
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let skills = &page.skills;
    let columns = columns(&nova.desk, page);
    let cols = columns.iter().map(|it| format!(" {}px", it.3)).collect::<String>();
    let heads = [(By::Name, "of-name", "Name")]
        .into_iter()
        .chain(columns.iter().map(|it| (it.0, it.1, it.2)))
        .collect::<Vec<_>>();
    let finds = !skills.find.trim().is_empty();
    ui!(retain doc, at =>
        <div id="open-skills" class="shop-in shop-open skilled" role="group" aria-label="Skills" style={format!("--cols: minmax(0, 1fr){cols}")}>
            <div class="skill-top"><div class="shop-of"><h2>"Skills"</h2>
                <div class="skill-find"><i:search/>
                    <input id={FIND} autocomplete="off" placeholder="Name or what it does" aria-label="Find a skill"
                        on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| finds_these(n, &text))}
                        on:keydown={|doc: &mut Document, ev: &mut Event| {
                            match ev.key {
                                Some(Key::Escape) if !doc.input_value(ev.current).is_empty() => {
                                    doc.set_input_value(ev.current, "");
                                    hand(doc, |n| finds_these(n, ""));
                                }
                                Some(Key::Down | Key::Enter) => {
                                    doc.blur();
                                    hand(doc, |n| goes(n, 0));
                                }
                                _ => return,
                            }
                            ev.prevent();
                        }}/>
                </div>
                <button id="skills-add" class="act" aria-haspopup="menu" on:click={press(adds)}><i:plus/>"Add a skill"</button>
            </div>
            if skills.many() > 0 {
                <div class="skill-heads" role="row">
                    for (by, class, name) in heads.iter().copied(), key = class { <div>{|doc: &mut Document, at| head(doc, at, page, (by, class, name))}</div> }
                </div>
            }</div>
            <div>{|doc: &mut Document, at| list(doc, at, nova, page)}</div>
            if skills.len() == 0 { <p class="connected-when">{if finds { "Nothing is called that" } else { "No skills yet" }}</p> }
            if !finds { <div>{|doc: &mut Document, at| skills::ends(doc, at, &nova.desk, page)}</div> }
        </div>
    )
}

fn head(doc: &mut Document, at: NodeId, page: &Page, (by, class, name): (By, &'static str, &'static str)) -> NodeId {
    let (on, turned) = (page.skills.by == by, page.skills.turned);
    // A name goes up from A, and all else down from the most.
    let up = turned != matches!(by, By::Name | By::In);
    ui!(retain doc, at =>
        <div class={class} role="columnheader" aria-sort={if !on { "none" } else if up { "ascending" } else { "descending" }}>
            <button class="act bare table-sort" class:on={on} class:turned={on && turned} aria-label={format!("Sort by {name}")} on:click={press(move |n| links(n, |page, _| page.skills.sorts(by)))}><span>{name}</span>if on { <i:{Icon::ChevronDown12}/> }</button>
        </div>
    )
}

fn finds_these(nova: &mut Nova, text: &str) {
    links(nova, |page, _| page.skills.find = text.to_owned());
}

/// From a link into the one field, or from a folder.
fn adds(nova: &mut Nova) {
    let all = vec![
        item(Icon::Search, "From a link", connect::begin),
        item(Icon::Folder, "From a folder", connect::plugin_folder),
    ];
    nova.menu(Under::Node("skills-add".into()), "Add a skill", all);
}

fn list(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let list = ui!(retain doc, host => <div class="skill-rows" role="rowgroup"></div>);
    let skills = &page.skills;
    let now = Some((list, skills.stamp()));
    if *skills.drawn.borrow() != now {
        let keys = skills.shown().map(|it| (it.stands_as(), 0));
        doc.sync_items(list, ItemSelection::Widget, once(keys), |i, _| skills.nth(i).map_or(0.0, Row::high));
        doc.set_item_overscan(list, 4);
        skills.drawn.replace(now);
    }
    doc.pin_item(list, page.at.and_then(|at| place(page, at)));
    bind(doc, list, nova, page);
    list
}

fn place(page: &Page, at: At) -> Option<usize> {
    if let At::Skill(key) = at { page.skills.place(key) } else { None }
}

/// Those that came in sight.
pub fn bind(doc: &mut Document, list: NodeId, nova: &Nova, page: &Page) {
    doc.bind_item_rows(list, |doc, i, _, old| {
        let host = old.unwrap_or_else(|| doc.create(Tag::Div));
        if let Some(it) = page.skills.nth(i) {
            match it {
                Row::Here(it) => one(doc, host, &nova.desk, page, it),
                Row::Went(it) => skills::went(doc, host, &nova.desk, page, it),
            };
        }
        host
    });
}

fn one(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, it: &One) -> NodeId {
    let (key, skill, skills) = (it.key(), it.skill(), &page.skills);
    let taken = skills.taken.contains(&key);
    let cells: Vec<_> =
        columns(d, page).into_iter().map(|(by, class, ..)| (class, cell(d, skills.fit, by, it))).collect();
    // Of today it is said how long ago, and that goes on.
    let lately = it.facts.last.as_ref().map(|it| it.0).filter(|at| d.now() - at < 24 * 3_600_000);
    let lately = lately.filter(|_| skills.fit != Fit::Wide);
    // Where there is no column for it, what is unusual stands behind the name.
    let odd = skills::odd(d, it);
    let odd =
        if skills.fit == Fit::Wide && !odd.is_empty() && odd == skills::works_in(d, it) { String::new() } else { odd };
    let of = cells.iter().map(|(class, (says, more))| match *class {
        "of-added" => format!("added {says}"),
        "of-adds" => format!("{says} words in each session"),
        "of-in" if says.is_empty() => "all projects".into(),
        "of-used" if !more.is_empty() => more.clone(),
        "of-used" => format!("used {}", says.to_lowercase()),
        _ => says.clone(),
    });
    let heard = [skill.name.clone(), skill.description.clone(), odd.clone()].into_iter().chain(of).collect::<Vec<_>>();
    let heard = listed(&heard.iter().map(|it| &**it).collect::<Vec<_>>());
    ui!(retain doc, at =>
        <div id={skills::id_of(key)} class="skill" class:here={page.at == Some(At::Skill(key))} class:ticked={taken} role="row">
            <button class="icon mail-box" role="checkbox" aria-checked={taken.to_string()} aria-label={format!("Choose {}", skill.name)} on:click={press(move |n| links(n, |page, _| page.skills.takes(key)))}><i:{Icon::Check12}/></button>
            <i class="skill-sign"><i:{Icon::Skill}/></i>
            <button class="skill-opens" aria-label={heard} on:click={press(move |n| shop::shows(n, At::Skill(key)))}>
                <span class="skill-words"><span class="skill-title"><b class="skill-name fades">{&skill.name}</b>if !odd.is_empty() { <span class="skill-odd">{&odd}</span> }</span><span class="skill-what fades">{&skill.description}</span></span>
                for (class, (says, more)) in cells.iter(), key = *class { <span class={*class} class:fades={*class == "of-in"} title={(!more.is_empty()).then(|| more.clone())}>if let Some(then) = lately.filter(|_| *class == "of-used") { {|doc: &mut Document, at| clock::brief(doc, at, then)} } else { {says} }</span> }
            </button>
        </div>
    )
}

/// What is chosen, with what one can do with all of it.
pub fn taken(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    let skills = &page.skills;
    let many = skills.taken.len();
    let adds: u32 = skills.chosen().filter_map(|it| it.facts.adds).sum();
    let says = format!("{} in each session", words::many(adds as usize, "word", "words"));
    let acts = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at => <div class="centre-ways">
            if adds > 0 { <span class="need-note">{says.clone()}</span> }
            <button id={IN} class="act" data-does={IN} aria-haspopup="menu" on:click={press(switches)}>"Works in"<i:{Icon::ChevronDown12} class="caret"/></button>
            <button class="act main" data-does="skills-away" on:click={press(puts_away)}>"Remove"</button>
        </div>)
    };
    row::chosen(doc, at, many, acts, press(|n| links(n, |page, _| page.skills.taken.clear())))
}

/// In which projects all of them work. One that has a tick has it for each of them.
fn switches(nova: &mut Nova) {
    let all: Vec<(WorkspaceId, String, bool)> = {
        let page = nova.see::<Links>().0.borrow();
        let mut all: Vec<(WorkspaceId, String, bool)> = vec![];
        for (id, name, on) in page.skills.chosen().flat_map(One::places) {
            match all.iter_mut().find(|it| it.0 == id) {
                Some(it) => it.2 &= on,
                None => all.push((id, name.to_owned(), on)),
            }
        }
        all
    };
    let one = |(id, name, on): (WorkspaceId, String, bool)| {
        let does = press(move |n: &mut Nova| {
            links(n, |page, d| {
                let these =
                    page.skills.chosen().filter(|it| it.skill().switchable() && it.places().any(|it| it.0 == id));
                these.for_each(|it| d.switch_skill(id, it.skill().id.clone(), !on));
            });
        });
        MenuItem::new(words::in_project(&name)).checked(on).on_click(move |doc| does.now(doc))
    };
    nova.menu(Under::Node(IN.into()), "Works in", all.into_iter().map(one).collect());
}

fn puts_away(nova: &mut Nova) {
    let stay = links(nova, |page, d| {
        let mut stay = vec![];
        for it in page.skills.chosen() {
            let all = skills::goes(d, it);
            if all.is_empty() {
                stay.push(it.skill().name.clone());
            }
            all.into_iter().for_each(|project| d.remove_skill(project, it.skill()));
        }
        page.skills.taken.clear();
        stay
    });
    // It cannot go, and says why where it is open.
    if !stay.is_empty() {
        nova.tell(format!("{} stays", words::and(stay)));
    }
}

/// To the next one, or to the first when nothing is chosen yet.
pub fn goes(nova: &mut Nova, by: isize) {
    links(nova, |page, _| {
        let last = page.skills.len().saturating_sub(1);
        let now = page.at.and_then(|at| place(page, at));
        let mut to = now.map_or(0, |now| now.saturating_add_signed(by).min(last));
        // One that went is no place for the keys.
        let step = if by < 0 { -1 } else { 1 };
        while let Some(it) = page.skills.nth(to) {
            if let Some(key) = it.key() {
                page.at = Some(At::Skill(key));
                break;
            }
            match to.checked_add_signed(step) {
                Some(next) if next <= last => to = next,
                _ => break,
            }
        }
    });
    sees(nova);
}

/// The one that the keys are at is in sight.
pub fn sees(nova: &mut Nova) {
    let at = {
        let page = nova.see::<Links>().0.borrow();
        page.at.and_then(|at| place(&page, at))
    };
    let Some(at) = at else { return };
    nova.later(move |doc, _| {
        if let Some(list) = drawn(doc, ".skill-rows") {
            doc.reveal_item(list, at, ScrollBlock::Nearest);
        }
    });
}

/// One of them, in the place of the table: where it works, what is in it, what it costs, and the way to put it away.
pub fn opened(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, it: &One) -> NodeId {
    let facts = &it.facts;
    let has = facts.has.clone();
    let files = words::many(facts.files as usize, "file", "files");
    let files = if facts.more { format!("More than {files}") } else { files };
    let used_says = used(d, facts).map_or_else(
        || none(facts).to_owned(),
        |says| format!("{}, {}", times(facts), says.trim_start_matches("Last used ")),
    );
    let mut lines: Vec<(&str, String)> = vec![];
    if let Some(adds) = facts.adds {
        lines.push(("Each session reads", words::many(adds as usize, "word", "words")));
        lines.push(("When it is used", words::many(facts.reads as usize, "word", "words")));
        lines.push(("Used", used_says));
    }
    if let Some(here) = facts.here {
        lines.push(("Added", day(d, here)));
    }
    ui!(retain doc, at =>
        <div>
            <div>{|doc: &mut Document, at| skills::places(doc, at, it)}</div>
            if facts.adds.is_some() {
                <div class="skill-has"><div class="skill-line"><h3>"What is in it"</h3><span class="skill-says">{files}</span></div>
                    <div class="skill-line"><span>"SKILL.md"</span></div>
                    for it in has.iter(), key = it.clone() { <div class="skill-line"><span class="fades">{it.trim_end_matches('/')}</span>if it.ends_with('/') { <span class="skill-says">"Folder"</span> }</div> }
                </div>
                <div class="skill-facts">
                    for (name, says) in lines.iter(), key = *name { <div class="skill-line"><span>{*name}</span><span class="skill-says">{says}</span></div> }
                </div>
            }
            <div>{|doc: &mut Document, at| skills::homes(doc, at, d, page, it)}</div>
        </div>
    )
}
