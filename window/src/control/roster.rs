//! The one page for agents: a row for each that one has, and under the one that was pressed its accounts, what new sessions
//! begin with, what it may do and which version each computer has. Last come those that one could add. What a press does is
//! in `connected`, `accounts` and `first`, and what is known of it in `nova_desk::roster`.

use nova_desk::accounts::Row as Account;
use nova_desk::connected::{Does, Row, here, looked};
use nova_desk::known::{self as programs, says_limits, takes_others};
use nova_desk::roster::{Left, Plan, There};
use nova_desk::settings::may;
use nova_desk::{Desk, words, works};
use nova_model::{AgentInfo, Rights};
use stencil_ui::{Document, Event, NodeId, ScrollBlock, ui};

use super::connected::{self, Line};
use super::row::{self, Way};
use super::{At, Page, accounts, links, may_one, places, settings, shop};
use crate::first;
use crate::float::Under;
use crate::marks;
use crate::nova::Nova;
use crate::press::{Press, drawn, press, soon};
use crate::start::Icon;
use crate::unroll;

/// What the row itself says by its button.
const SIGNS_IN: [&str; 2] = ["Not signed in", "Sign-in expired"];
/// Asked once, when the first agent has something newer.
const KEEPS: &str = "Update agents automatically?";
/// Ways of an agent that have a line of their own in its part.
const SIGN_IN_WAYS: [&str; 2] = ["change-account", "sign-out"];

/// It is open from now on, or closed again. One at a time.
fn turns(nova: &mut Nova, row: Row) {
    let at = At::Connected(row);
    let opens = links(nova, |page, _| {
        let opens = page.open != Some(at);
        (page.at, page.open) = (Some(at), opens.then_some(at));
        opens
    });
    if opens {
        nova.later(move |doc, _| {
            if let Some(it) = drawn(doc, &format!("#need-{}", row::id_of(at))) {
                let whole = doc.parent(it).unwrap_or(it);
                unroll::keeps_at(doc, whole, ScrollBlock::Nearest);
            }
        });
    }
}

fn info(d: &Desk, row: Row) -> Option<(usize, &AgentInfo)> {
    match row {
        Row::Agent(at) => here(d).and_then(|h| Some((h, d.agents_at(h)?.get(at)?))),
        Row::Theirs { computer, at } => Some((computer, d.agents_at(computer)?.get(at)?)),
        _ => None,
    }
}

pub(super) fn logo(d: &Desk, row: Row) -> Option<Icon> {
    info(d, row).map(|it| marks::agent(&it.1.name))
}

/// Where one press brings a newer one of it.
pub(super) fn updates(d: &Desk, row: Row) -> Vec<usize> {
    info(d, row).map_or(vec![], |it| d.updates_of(&it.1.name))
}

/// An agent that is here, as far as its program answers.
fn local(d: &Desk, row: Row) -> Option<(usize, &AgentInfo)> {
    info(d, row).filter(|it| matches!(row, Row::Agent(_)) && it.1.version.is_some())
}

/// In grey behind its name: the account in use, whose plans it has, or the plan where there is only one.
fn whose(d: &Desk, row: Row) -> String {
    let Some((h, it)) = local(d, row) else { return String::new() };
    if let Some(name) = d.account_in_use(h, &it.name) {
        return name.into();
    }
    let mut all: Vec<_> = programs::used(it).into_iter().map(|it| it.1).collect();
    if all.len() > 2 {
        let more = all.split_off(2).len();
        all.push(format!("{more} more"));
    }
    if all.is_empty() { plan(d, h, it).name } else { words::and(all) }
}

/// Of the sign-in in use, or of the only provider.
fn plan(d: &Desk, h: usize, it: &AgentInfo) -> Plan {
    if let [(id, _)] = programs::used(it)[..] {
        return d.plan_of_provider(h, &it.name, id);
    }
    d.plan_in(h, &it.name, it.accounts.as_ref().map_or("", |it| &it.uses))
}

/// Behind its name: what is wrong or unusual, through which computer it works, or whose account that is.
pub(super) fn beside(d: &Desk, page: &Page, row: Row, it: &Line) -> String {
    let there = matches!(page.connected.place(d, row).at, works::Where::There);
    match () {
        () if (it.bad || it.goes || it.idle) && SIGNS_IN.contains(&&*it.about) => String::new(),
        () if it.bad || it.goes => it.about.clone(),
        () if it.idle || there => it.ends.first().unwrap_or(&it.about).clone(),
        () => whose(d, row),
    }
}

fn line(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row) -> NodeId {
    let d = &nova.desk;
    let it = connected::line(nova, page, row);
    let stands = page.connected.stands(d, row);
    let id = row::id_of(it.at);
    let open = page.open == Some(it.at);
    let renews = matches!(stands.does, Some((_, Does::Renew(_))));
    let act = it.act.as_ref().filter(|_| needs(d, row, &stands) && !renews);
    // While this computer gets its new one, those that are left say it in the part.
    let waits = local(d, row).is_some_and(|it| it.1.renewing);
    let update = if act.is_none() && !waits { updates(d, row) } else { vec![] };
    let on = words::and(update.iter().map(|at| d.nick(*at)).collect());
    let whose = beside(d, page, row, &it);
    let left = local(d, row)
        .filter(|_| act.is_none() && update.is_empty() && !it.idle)
        .and_then(|(h, it)| plan(d, h, it).left);
    ui!(retain doc, at =>
        <div>
            <div id={format!("need-{id}")} class="roster-row" class:here={page.at == Some(it.at)} class:open={open} role="group" aria-label={it.heard()}>
                <button id={id.clone()} class="shop-line" aria-expanded={open.to_string()} on:click={press(move |n| turns(n, row))}>
                    <i class="shop-sign">{|doc: &mut Document, at| shop::mark(doc, at, &it.mark)}</i>
                    <b class="roster-name">{&it.name}</b>
                    <span class="roster-whose fades" class:asks={it.bad && it.signs} class:wrong={it.bad && !it.signs}>{whose.clone()}</span>
                </button>
                <span class="roster-end digits">
                    if let Some((says, does)) = act { <button id={format!("does-{id}")} class="act" data-does="does" on:click={Press::clone(does)}>{says}</button> }
                    else if it.just { <span class="good">"Connected"</span> }
                    else if let Some((_, it)) = info(d, row).filter(|_| !update.is_empty()) { <button id={format!("does-{id}")} class="act" data-does="does" title={format!("On {on}")} on:click={press({ let agent = it.name.clone(); move |n| n.act(|d| d.renew_everywhere(&agent)) })}>"Update"</button> }
                    else if let Some(left) = &left { <span title={left.of.clone()}>{left.says()}</span> }
                </span>
                <button class="icon small roster-turns" tabindex="-1" aria-hidden="true" on:click={press(move |n| turns(n, row))}><i:{Icon::ChevronDown12} class="small"/></button>
            </div>
            {|doc: &mut Document, at| unroll::rolls(doc, at, open, |doc, at| part(doc, at, nova, page, row, &it, act.is_none() && !renews))}
        </div>
    )
}

/// Its one press stands at its row: it needs the person, or there is something newer. What works without that asks for nothing.
fn needs(d: &Desk, row: Row, it: &nova_desk::connected::Stands) -> bool {
    let free = info(d, row).is_some_and(|it| it.1.works_without_sign_in);
    it.does.is_some() && !(free && !it.bad && !it.idle && it.about.contains("without"))
}

/// One kind of thing in the part of an agent, with its name at the left.
fn group(doc: &mut Document, at: NodeId, label: &str, draws: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="roster-group" role="group" aria-label={label}>
            <span class="roster-label">{label}</span><div class="roster-these">{|doc: &mut Document, at| draws(doc, at)}</div>
        </div>
    )
}

/// One sign-in of an agent, or one of its providers.
struct Seat {
    key: String,
    /// The one in use of several has a check mark, and a provider its logo.
    sign: Option<Icon>,
    name: String,
    plan: Plan,
    acts: Vec<(&'static str, String, Press)>,
    /// By the id of its button.
    dots: Option<(String, Press)>,
}

/// `each`: of several, so what is left stands in one column.
fn seat(doc: &mut Document, at: NodeId, it: &Seat, signs: bool, each: bool) -> NodeId {
    let left = it.plan.left.as_ref();
    ui!(retain doc, at =>
        <div class="seat" class:seat-two={it.acts.len() > 1} role="group" aria-label={marks::listed(&[&it.name, &it.plan.name])}>
            if signs { <i class="seat-sign">if let Some(sign) = it.sign { <i:{sign}/> }</i> }
            <b class="fades">{&it.name}</b><span class="seat-plan fades">{&it.plan.name}</span>
            <span class="seat-left digits" title={left.map(|it| it.of.clone()).unwrap_or_default()}>{left.map(Left::says).unwrap_or_default()}</span>
            <span class="seat-acts" class:seat-each={each}>for (key, says, does) in it.acts.iter(), key = *key { <button class="act bare" data-does={*key} aria-label={format!("{says}: {}", it.name)} on:click={Press::clone(does)}>{says}</button> }</span>
            if let Some((id, does)) = &it.dots { <button id={id.clone()} class="icon small" data-does="dots" title="More" aria-label={format!("More for {}", it.name)} aria-haspopup="menu" on:click={Press::clone(does)}><i:more-horizontal/></button> }
        </div>
    )
}

/// As many as there are, one under the other.
fn seats(d: &Desk, h: usize, it: &AgentInfo, about: &str, ways: &[(Icon, Way)]) -> Vec<Seat> {
    let of_way = |key: &str| {
        let (_, (key, says, does)) = ways.iter().find(|it| it.1.0 == key)?;
        let does = does.clone();
        Some((*key, says.clone(), press(move |n| does(n)) as Press))
    };
    if it.accounts.is_some() {
        return d.account_rows(h, &it.name).into_iter().map(|row| of_account(d, h, &it.name, row)).collect();
    }
    if takes_others(&it.name) {
        let one = |(id, name): (&str, String)| {
            let out = of_way(id).map(|(key, _, does)| (key, "Sign out".to_owned(), does));
            Seat {
                key: id.into(),
                sign: Some(marks::service(id)),
                name,
                plan: d.plan_of_provider(h, &it.name, id),
                acts: out.into_iter().collect(),
                dots: None,
            }
        };
        return programs::used(it).into_iter().map(one).collect();
    }
    // Its plan says already that somebody is signed in.
    let mut plan = d.plan_in(h, &it.name, "");
    let name = match it.signed_in {
        _ if it.works_without_sign_in => "Free models".into(),
        Some(true) if !plan.name.is_empty() => std::mem::take(&mut plan.name),
        Some(true) => "Signed in".into(),
        Some(false) => "Not signed in".into(),
        None => about.to_owned(),
    };
    vec![Seat {
        key: it.name.clone(),
        sign: None,
        name,
        plan,
        acts: SIGN_IN_WAYS.into_iter().filter_map(of_way).collect(),
        dots: None,
    }]
}

fn of_account(d: &Desk, h: usize, agent: &str, row: Account) -> Seat {
    let id = format!("seat-{agent}-{}", row.is.id);
    let out = row.is.signed_in == Some(false);
    let act = (out || !row.uses).then(|| {
        let (agent, is) = (agent.to_owned(), row.is.clone());
        match out {
            true => ("sign-in", "Sign in".to_owned(), press(move |n| accounts::signs_in(n, h, &agent, &is)) as Press),
            false => {
                ("use", "Use".to_owned(), press(move |n| accounts::uses_from_now(n, h, agent.clone(), &is)) as Press)
            }
        }
    });
    Seat {
        key: row.is.id.clone(),
        sign: row.uses.then_some(Icon::Check12),
        name: row.is.name.clone(),
        plan: if out { Plan::default() } else { d.plan_in(h, agent, &row.is.id) },
        acts: act.into_iter().collect(),
        dots: Some((id.clone(), {
            let agent = agent.to_owned();
            press(move |n| accounts::of_one(n, h, agent.clone(), &row, id.clone()))
        })),
    }
}

/// What it cannot do, where somebody looks for it.
fn cannot(it: &AgentInfo) -> Vec<&'static str> {
    let mut all = vec![];
    match () {
        () if takes_others(&it.name) => all.push("One account per provider"),
        () if programs::has_free(&it.name) => all.push("Sign out in OpenCode"),
        () if it.accounts.is_none() => all.push("One account at a time"),
        () => {}
    }
    if !says_limits(&it.name) {
        all.push("Plan usage isn't available");
    }
    all
}

/// A plan or a model more for one that takes those of others, by its own sign-in.
fn provider(it: &AgentInfo, under: String) -> Option<Press> {
    let (agent, command) = (it.name.clone(), programs::signs_in(it));
    let menu = takes_others(&agent);
    (menu || programs::has_free(&agent)).then(|| {
        press(move |n| match menu {
            true => first::offers(n, &agent, Under::Node(under.clone())),
            false => first::go(n, &command),
        }) as Press
    })
}

fn line_of(id: &str) -> String {
    format!("{id}-line")
}

/// The list over the box of a session, here for new ones, with this agent open in it.
fn models(nova: &mut Nova, id: &str, agent: &str) {
    crate::talk::open_for_new_in(nova, &line_of(id), id);
    nova.act(|d| d.open_models_of(agent));
}

#[allow(clippy::too_many_arguments)]
fn part(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row, line: &Line, acts: bool) -> NodeId {
    let d = &nova.desk;
    let id = row::id_of(line.at);
    let stands = page.connected.alone(d, row);
    let agent = local(d, row);
    let (first, mut more) =
        if let Row::Agent(at) = row { connected::of_agent(d, at, &stands) } else { (vec![], vec![]) };
    let seats = agent.map_or(vec![], |(h, it)| seats(d, h, it, &line.about, &more));
    let signs = agent.is_some_and(|it| it.1.accounts.is_some() || takes_others(&it.1.name));
    let next = agent.and_then(|(h, it)| Some((h, it.name.clone(), it.accounts.as_ref()?.next.clone())));
    let add_id = format!("provider-{id}");
    let adds = agent.and_then(|it| provider(it.1, add_id.clone()));
    let begins = matches!(row, Row::Agent(at) if connected::begins(d, at));
    let (usual, rest): (Vec<_>, Vec<_>) = first.into_iter().partition(|it| it.0 == "usual");
    let begin = d.new_sessions_begin_with().filter(|_| begins);
    let model_id = format!("model-of-{id}");
    let can = agent.filter(|it| !it.1.models.is_empty() && !stands.bad);
    let rights =
        agent.filter(|_| !stands.bad).map(|(h, it)| (d.agent_ways(h, &it.name).len() > 1, d.agent_choice(&it.name)));
    let lets = more.iter().position(|it| it.1.0 == "may").map(|at| more.remove(at));
    let provider_ids: Vec<_> =
        agent.map_or(vec![], |it| programs::used(it.1).into_iter().map(|it| it.0.to_owned()).collect());
    more.retain(|(_, it)| !SIGN_IN_WAYS.contains(&it.0) && !provider_ids.iter().any(|id| id == it.0));
    let copies = info(d, row).map_or(vec![], |it| d.copies(&it.1.name));
    let several = copies.len() > 1;
    let agent_name = info(d, row).map_or("", |it| &*it.1.name);
    let versions = several || copies.iter().any(|it| !it.version.is_empty());
    // Its row says it too, and has not always room for all of it.
    let own = line.bad && !SIGNS_IN.contains(&&*line.about);
    let (does, also) = (line.act.as_ref().filter(|_| acts && stands.does.is_some()), line.also.as_ref());
    let does = does.filter(|_| adds.is_none());
    let said = looked(d, row);
    // When it was looked at is told where its version stands.
    let seen = said.as_ref().map(|it| it.1.clone()).unwrap_or_default();
    let said = said.filter(|_| line.bad);
    if let Some((h, it)) = agent {
        // Of several accounts each has its own, behind its dots.
        let folder = accounts::folder(nova, it, "").filter(|_| it.accounts.is_none());
        more.extend(folder.map(|at| {
            let does = move |n: &mut Nova| n.file(at.clone(), true);
            (Icon::Folder, row::way("folder", "Show in folder", does))
        }));
        more.extend(accounts::used_up(d, h, &it.name, format!("more-{id}")).map(|it| (Icon::ArrowRight, it)));
    }
    ui!(retain doc, at =>
        <div id={format!("open-{id}")} class="roster-part" role="group" aria-label={line.heard()}>
            if own || does.is_some() || also.is_some() {
                <div class="shop-is"><p>{if own { &*line.about } else { "" }}</p>
                    if let Some((says, does)) = also { <button id={format!("also-{id}")} class="act" data-does="also" on:click={Press::clone(does)}>{says}</button> }
                    if let Some((says, does)) = does { <button id={format!("does-{id}")} class="act" data-does="does" on:click={Press::clone(does)}>{says}</button> }
                </div>
            }
            if let Some((words, when)) = &said { if !words.is_empty() { <p class="roster-no">{words}</p> } <p class="connected-when">{when}</p> }
            if let Some((_, it)) = agent {
                <div>{|doc: &mut Document, at| group(doc, at, if takes_others(&it.name) { "Providers" } else { "Accounts" }, |doc, at| ui!(retain doc, at =>
                    <div>
                        for one in seats.iter(), key = one.key.clone() { <div>{|doc: &mut Document, at| seat(doc, at, one, signs, it.accounts.is_some() && seats.len() > 1)}</div> }
                        for says in cannot(it), key = says { <p class="roster-no">{says}</p> }
                        if let Some((h, agent, next)) = &next { <button class="act bare roster-adds" data-does="new-account" title={accounts::comes_along(&it.label)} on:click={press({ let (h, agent, next) = (*h, agent.clone(), next.clone()); move |n| accounts::signs_in(n, h, &agent, &next) })}><i:plus/>"Add account"</button> }
                        if let Some(does) = &adds { <button id={add_id.clone()} class="act bare roster-adds" data-does="add-provider" on:click={Press::clone(does)}><i:plus/>"Add provider"</button> }
                    </div>
                ))}</div>
            }
            if let Some((_, it)) = can {
                <div>{|doc: &mut Document, at| group(doc, at, "New sessions", |doc, at| ui!(retain doc, at =>
                    <div id={line_of(&model_id)} class="roster-ways">
                        <button id={model_id.clone()} class="act" aria-haspopup="dialog" data-does="model" on:click={press({ let (id, agent) = (model_id.clone(), it.name.clone()); move |n| models(n, &id, &agent) })}>
                            if let Some((model, effort)) = &begin { <span>{model}</span> if !effort.is_empty() { <span class="settings-effort">{effort}</span> } } else { <span>"Choose model"</span> }<i:{Icon::ChevronDown12} class="caret"/></button>
                        {|doc: &mut Document, at| row::ways(doc, at, &usual)}
                    </div>
                ))}</div>
            }
            if let Some((several, choice)) = rights {
                <div>{|doc: &mut Document, at| group(doc, at, "Permissions", |doc, at| ui!(retain doc, at =>
                    <div class="roster-ways">
                        if let Some((icon, (_, _, does))) = lets.as_ref().filter(|_| several) {
                            <button id={format!("may-{id}")} class="act" data-does="may" aria-haspopup="menu" on:click={press({ let does = does.clone(); move |n| does(n) })}><i:{*icon}/>{choice.map_or(may_one::AS_OTHERS, |it| may(it).name)}<i:{Icon::ChevronDown12} class="caret"/></button>
                        } else { <p class="roster-no">{words::held_back(Rights::Asks)}</p> }
                    </div>
                ))}</div>
            }
            if versions {
                <div>{|doc: &mut Document, at| group(doc, at, if several { "Computers" } else { "Version" }, |doc, at| ui!(retain doc, at =>
                    <div title={seen.clone()}>for it in copies.iter(), key = it.computer { <div>
                        <div>{|doc: &mut Document, at| copy(doc, at, agent_name, it, several)}</div>
                        for says in it.notes.iter(), key = says.clone() { <p class="roster-no">{says}</p> }
                    </div> }</div>
                ))}</div>
            }
            <div class="roster-rest">{|doc: &mut Document, at| row::ways_more(doc, at, format!("more-{id}"), &rest, &more)}</div>
            <div>{|doc: &mut Document, at| places::others(doc, at, nova, page, row)}</div>
        </div>
    )
}

/// The version on one computer, and what is with it.
fn copy(doc: &mut Document, at: NodeId, agent: &str, it: &There, several: bool) -> NodeId {
    let ends = match &it.away {
        Some(away) => away.word().to_owned(),
        None if it.renewing => "Updating".into(),
        None if !it.newer.is_empty() && !it.version.is_empty() => format!("{} available", it.newer),
        None if it.version.is_empty() && !it.here => format!("Install it in Nova on {}", it.nick),
        None if it.today => "Updated today".into(),
        None => String::new(),
    };
    let version = if it.version.is_empty() { "Not installed" } else { &*it.version };
    ui!(retain doc, at =>
        <div class="seat" role="group" aria-label={marks::listed(&[&it.nick, version, &ends])}>
            if several { <b class="fades">{&it.nick}</b> }
            <span class="seat-plan digits fades">{version}</span><span class="seat-left digits">{ends.clone()}</span>
            if several && it.updates() { <span class="seat-acts"><button class="act bare" data-does="renew" aria-label={format!("Update on {}", it.nick)} on:click={press({ let (on, agent) = (it.computer, agent.to_owned()); move |n| n.act(|d| d.renew(on, &agent)) })}>"Update"</button></span> }
        </div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let (have, free) = shop::agents(d, page);
    let adds: Vec<_> = have
        .iter()
        .filter_map(|row| local(d, *row))
        .filter_map(|(_, it)| {
            let id = format!("adds-provider-{}", it.name);
            Some((id.clone(), it.label.clone(), marks::agent(&it.name), provider(it, id)?))
        })
        .collect();
    let asks = shop::asks_to_keep(d, page);
    ui!(retain doc, at =>
        <div class="roster" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, false))}>
            for row in have.iter().copied(), key = row::id_of(At::Connected(row)) { <div>{|doc: &mut Document, at| line(doc, at, nova, page, row)}</div> }
            if asks {
                <div class="shop-asks" role="group" aria-label={KEEPS}>
                    <p title="Only while they're idle">{KEEPS}</p>
                    <button id="updates-yes" class="act" on:click={press(|n| links(n, |_, d| d.asked_updates(true)))}>"Yes"</button>
                    <button id="updates-no" class="act bare need-quiet" on:click={press(|n| links(n, |_, d| d.asked_updates(false)))}>"No"</button>
                </div>
            }
            if !free.is_empty() {
                <h3 class="shop-head">"Add agent"</h3>
                for row in free.iter().copied(), key = row::id_of(At::Connected(row)) { <div>{|doc: &mut Document, at| line(doc, at, nova, page, row)}</div> }
            }
            if !adds.is_empty() {
                <h3 class="shop-head">"Add provider"</h3>
                for (id, label, sign, does) in adds.iter(), key = id.clone() {
                    <div class="roster-row">
                        <span class="shop-line roster-still"><i class="shop-sign"><i:{*sign}/></i><b class="roster-of">{label}</b><span class="roster-whose fades">"Works with many providers"</span></span>
                        <span class="roster-end"><button id={id.clone()} class="act" data-does="provider" aria-label={format!("Add provider to {label}")} on:click={Press::clone(does)}>"Add"</button></span>
                    </div>
                }
            }
            <div>{|doc: &mut Document, at| settings::for_agents(doc, at, nova)}</div>
        </div>
    )
}
