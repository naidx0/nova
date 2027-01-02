//! How the window is, and every key.

use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::door::PROGRAMS;
use nova_desk::settings::{
    AGENTS_MAY, ASKS_WHOM, BEGINS, CALLS, GLASS, LEARNS, MAY, SEARCH, Setting, Sheet, TELLS_NOBODY, Way,
};
use nova_desk::{BOX_KEYS, BROKE, Command, Ground, KEYS};
use nova_model::tools::Set;
use stencil_kit::MenuItem;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::row::{field, switch_line, way, ways};
use super::{Field, List, Page, change, may, programs, write};
use crate::alerts::leave;
use crate::float::Under;
use crate::nova::Nova;
use crate::over::rights::{self, ALLOWS};
use crate::pages::IMPORTED;
use crate::press::{along_with, choice, hand, press, taken, typing};
use crate::rove::{several, several_drawn};
use crate::setup::OFF;
use crate::signs::boxed::{AT_HEADS, Of, boxed};
use crate::start::Icon;

#[cfg(target_os = "macos")]
const SHOW: &str = "Show in Finder";
#[cfg(not(target_os = "macos"))]
const SHOW: &str = "Show in Explorer";

/// What is no setting of the desk, with other words for it, and where it stands. Rare: under "More".
const OTHERS: [(&str, &str, List, bool, &str); 16] = [
    ("Set up", "start begin onboarding", List::SetUp, false, ""),
    (
        "Connections",
        "services accounts computers devices pair phone skills plugins mcp servers mail email gmail slack github passwords websites sign login log out",
        List::Connected,
        false,
        "",
    ),
    ("Agents", "providers accounts models plans install add update sign login log out", List::Agents, false, ""),
    ("Shortcuts", "shortcuts keyboard hotkeys keybindings", List::Keys, false, ""),
    // As it was called before its pages had names of their own.
    ("General", "", List::Appearance, false, ""),
    ("Computers", "computer this mac pc nova", List::Computers, false, ""),
    (IMPORTED, "forget remove brought visits pages", List::Browser, false, "#forget-imported"),
    (
        ALLOWS,
        "permissions screen recording accessibility microphone camera press listen allow",
        List::Computers,
        false,
        ".right-line button",
    ),
    ("Nova updates", "version upgrade newest check release changelog news about", List::Computers, false, "#nova-news"),
    (KEPT_IN, "folder files data disk storage path location backup", List::Computers, false, "#show-work"),
    (TELLS_NOBODY, "privacy private tracking analytics data internet", List::Computers, true, "#tells-nobody"),
    (
        BROKE,
        "bugs issue report feedback problem help wrong crash error support contact",
        List::Computers,
        true,
        "#tell-broke",
    ),
    (OFF, "remove uninstall delete reset", List::Computers, true, "#take-off"),
    (
        crate::left::bring::NAME,
        "old continue resume history bring over other programs t3 code claude codex omp grok",
        List::Sessions,
        false,
        "#import-sessions",
    ),
    (PROGRAMS, "scripts ask door start sessions cli", List::Sessions, true, "#programs-open"),
    (super::came::SORTS, "inbox letters mail rules model", List::Notifications, true, "#came-reader"),
];
const KEPT_IN: &str = "Your data is stored in";

/// The field over the pages.
pub fn finds(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    let mut field = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="set-finds"><i:search/>
            <input ref={&mut field} id="settings-find" autocomplete="off" placeholder="Search" aria-label="Search settings"
                on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| change(n, |page, _| page.seeks = text))}
                on:keydown={|doc: &mut Document, ev: &mut Event| {
                    match ev.key {
                        Some(Key::Escape) if !doc.input_value(ev.current).is_empty() => hand(doc, |n| change(n, |page, _| page.seeks.clear())),
                        // To the first thing that can be pressed.
                        Some(Key::Enter | Key::Down) => {
                            let first = crate::press::drawn(doc, ".settings-page button:not([disabled])");
                            first.into_iter().for_each(|it| crate::rove::goes(doc, it));
                        }
                        _ => return,
                    }
                    taken(ev);
                }}/>
        </div>
    );
    doc.sync_input_value(field, FieldIdentity::Stable, &page.seeks);
    node
}

/// Whoever pressed something that they found is still in what they looked for, and leaves that first.
pub fn leaves_what_was_found(doc: &mut Document, ev: &mut Event) {
    let field = crate::press::drawn(doc, "#settings-find").filter(|it| !doc.input_value(*it).is_empty());
    if let Some(field) = field.filter(|_| ev.key == Some(Key::Escape)) {
        doc.focus(field);
        hand(doc, |n| change(n, |page, _| page.seeks.clear()));
        ev.prevent();
    }
}

/// All that fits what is looked for, from every page: a setting as it can be pressed there, and of the rest the way to it.
pub fn found(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let all = nova.desk.settings_for(&page.seeks);
    let low = page.seeks.to_lowercase();
    let words = nova_desk::telling(&low);
    let fits = |name: &str, also: &str| {
        let its = format!("{name} {also}").to_lowercase();
        words.iter().all(|part| its.split([' ', ',']).any(|word| word.starts_with(part)))
    };
    let there = |list: List, name: &str| {
        (super::AWAY.iter().any(|it| it.0 == list) || super::SETTINGS.iter().any(|it| it.0 == list))
            && (name != super::came::SORTS || super::came::has_reader(&nova.desk))
            && (name != PROGRAMS || !nova.desk.doors().is_empty())
            && (name != ALLOWS || cfg!(target_os = "macos"))
            && (name != OFF || crate::setup::can_go())
            && (name != IMPORTED || crate::pages::has_imported(nova))
    };
    let ways: Vec<_> = OTHERS.into_iter().filter(|it| there(it.2, it.0) && fits(it.0, it.1)).collect();
    ui!(retain doc, at =>
        <div class="settings-page">
            for it in all.iter(), key = it.key { <div>{|doc: &mut Document, at| if it.sheet() == Sheet::Agents { leads(doc, at, it) } else { own_line(doc, at, nova, page, it) }}</div> }
            for (name, _, list, rare, what) in ways.iter().copied(), key = name {
                <button class="row settings-goes-there" on:click={press(move |n| super::to_row(n, list, rare, if what.is_empty() { ".set-list.on".into() } else { format!(".settings-page {what}") }))}>
                    <span class="fades">{name}</span><i:{Icon::ChevronRight12} class="caret"/></button>
            }
            if all.is_empty() && ways.is_empty() { <p class="settings-none" role="status">"No results"</p> }
        </div>
    )
}

/// It stands on the page for agents, and there alone.
fn leads(doc: &mut Document, at: NodeId, it: &Setting) -> NodeId {
    let key = it.key;
    ui!(retain doc, at =>
        <button class="row settings-goes-there" on:click={press(move |n| super::to_setting(n, key))}>
            <span class="fades">{it.name}</span><i:{Icon::ChevronRight12} class="caret"/></button>
    )
}

/// What is set once for all agents, at the end of their page.
pub fn for_agents(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let mut all: Vec<_> = nova.desk.settings().into_iter().filter(|it| it.sheet() == Sheet::Agents).collect();
    all.sort_by_key(Setting::place);
    let (lets, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.key == MAY);
    ui!(retain doc, at =>
        <div class="roster-all">
            if !lets.is_empty() { {|doc: &mut Document, at| may::draw(doc, at, nova)} }
            if !all.is_empty() {
                <h3 class="shop-head">"All agents"</h3>
                for it in all.iter(), key = it.key { <div>{|doc: &mut Document, at| line(doc, at, nova, it, "")}</div> }
            }
        </div>
    )
}

/// One page: what one changes now and then, and behind one line what one sets once.
pub fn sheet(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, list: List) -> NodeId {
    let mine = |it: &Setting| list != List::Computers && super::page_of(it.sheet()) == list;
    let mut all: Vec<_> = nova.desk.settings().into_iter().filter(mine).collect();
    all.sort_by_key(Setting::place);
    let stays = |it: &Setting| page.changed.as_ref().is_some_and(|all| all.contains(&it.key));
    let (rare, few): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.is_rare() && !stays(it));
    let doors = if list == List::Sessions { nova.desk.doors() } else { vec![] };
    // Somebody waits for a yes there.
    let asked = doors.iter().any(|it| !it.door.asks.is_empty());
    let programs = !asked && !doors.is_empty();
    let sorts = list == List::Notifications && super::came::has_reader(&nova.desk);
    let mut parts: Vec<_> = rare.iter().map(Setting::part).collect();
    parts.dedup();
    let others = [
        (programs, "other apps"),
        (sorts, "email sorting"),
        (list == List::Computers, "no telemetry"),
        (list == List::Computers, "report a problem"),
        (list == List::Computers && crate::setup::can_go(), "uninstall Nova"),
    ];
    parts.extend(others.iter().filter(|it| it.0).map(|it| it.1));
    let more = page.more;
    ui!(retain doc, at =>
        <div class="settings-page">
            for it in few.iter(), key = it.key { <div>{|doc: &mut Document, at| own_line(doc, at, nova, page, it)}</div> }
            if list == List::Computers { {|doc: &mut Document, at| this(doc, at, nova)} }
            if list == List::Sessions {
                <div class="settings-line"><span>"Sessions from other apps"</span>
                    <button id="import-sessions" class="act" aria-label={crate::left::bring::NAME} on:click={press(crate::left::bring::open_alone)}>"Import"</button></div>
            }
            if asked { {|doc: &mut Document, at| programs::draw(doc, at, nova)} }
            if !parts.is_empty() {
                <button id="settings-more" class="row settings-more" aria-expanded={more.to_string()} on:click={press(|n| super::change(n, |page, _| page.more = !page.more))}>
                    <span>{if more { "Less" } else { "More" }}if !more { <span class="settings-has">{format!(": {}", parts.join(", "))}</span> }</span><i:{Icon::ChevronDown12} class="caret"/></button>
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, more, |doc, at| ui!(retain doc, at =>
                    <div>
                        {|doc: &mut Document, at| under_heads(doc, at, nova, page, &rare)}
                        if programs { {|doc: &mut Document, at| programs::draw(doc, at, nova)} }
                        if sorts { {|doc: &mut Document, at| super::came::reader(doc, at, nova)} }
                        if list == List::Computers { {|doc: &mut Document, at| this_too(doc, at, nova)} }
                    </div>
                ))}
            }
            // It takes something away.
            if list == List::Browser { {|doc: &mut Document, at| crate::pages::imported(doc, at, nova)} }
        </div>
    )
}

/// What stands under the name of the page has no head of its own.
fn under_heads(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, all: &[Setting]) -> NodeId {
    let heads = all.chunk_by(|a, b| a.head == b.head);
    ui!(retain doc, at =>
        <div>
            for some in heads, key = some[0].head {
                <div>if !matches!(some[0].head, "Appearance" | "Browser") { {|doc: &mut Document, at| head(doc, at, some[0].head)} }
                    for it in some.iter(), key = it.key { <div>{|doc: &mut Document, at| own_line(doc, at, nova, page, it)}</div> }</div>
            }
        </div>
    )
}

/// With what belongs to it alone.
fn own_line(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Setting) -> NodeId {
    ui!(retain doc, at =>
        <div>
            if it.key == SEARCH && page.field == Some(Field::Search) {
                <div class="settings-line"><span>{it.name}</span>
                    <div class="settings-own">{|doc: &mut Document, at| field(Field::Search, "Address with %s for the search words", if own(it) { &it.now } else { "" })(doc, at)}</div></div>
            } else {
                {|doc: &mut Document, at| line(doc, at, nova, it, "")}
            }
            if it.key == LEARNS && nova.desk.has_habits() {
                <div class="settings-line"><span>"What Nova has learned"</span>
                    <button id="forget-habits" class="act" on:click={press(|n| n.act(|d| d.forget_habits()))}>"Clear"</button></div>
            }
        </div>
    )
}

fn this(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let d = &nova.desk;
    let here = nova_desk::connected::here(d);
    let alone = d.own_computers().iter().all(|it| Some(it.0) == here);
    let (says, does) = if alone { ("Add another computer", "Add") } else { ("Add or remove a computer", "Open") };
    ui!(retain doc, at =>
        <div>
            {|doc: &mut Document, at| crate::setup::update(doc, at, nova)}
            {|doc: &mut Document, at| crate::setup::others(doc, at, nova)}
            <div class="settings-line"><span>{says}</span>
                <button id="other-computers" class="act" on:click={press(|n| super::open(n, List::Connected))}>{does}</button>
            </div>
            <h3 class="head centre-head">"This computer"</h3>
            {|doc: &mut Document, at| crate::setup::comes(doc, at)}
            <div class="settings-line settings-told"><span>{KEPT_IN}<span class="settings-about">{nova.data.display().to_string()}</span></span>
                <button id="show-work" class="act" on:click={press(|n| { let data = n.data.clone(); n.system(move |host| _ = host.reveal_path(&data)); })}>{SHOW}</button>
            </div>
            if cfg!(target_os = "macos") { {|doc: &mut Document, at| rights::draw(doc, at, nova)} }
        </div>
    )
}

fn this_too(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    ui!(retain doc, at =>
        <div>
            <div class="settings-line"><span id="tells-nobody" title={ASKS_WHOM}>{TELLS_NOBODY}</span></div>
            <div class="settings-line" title="Includes your Nova and system versions, and nothing else."><span>{BROKE}</span>
                <button id="tell-broke" class="act" on:click={press(crate::broke::tell)}>"Open"</button>
            </div>
            {|doc: &mut Document, at| crate::setup::away(doc, at, nova)}
        </div>
    )
}

/// The name of a group, and what kind of thing it is about.
pub fn head(doc: &mut Document, at: NodeId, name: &str) -> NodeId {
    let (of, sign) = match name {
        AGENTS_MAY => (Of::Agents, Icon::MayAsks),
        "Inbox" => (Of::Letters, Icon::Inbox),
        "Typing help" => (Of::Memory, Icon::Memories),
        PROGRAMS => (Of::Computers, Icon::Terminal),
        // The lines that the window shows.
        _ => (Of::Looks, Icon::List),
    };
    ui!(retain doc, at => <h3 class="head centre-head">if AT_HEADS { {|doc: &mut Document, at| boxed(doc, at, of, sign)} }{name}</h3>)
}

/// The person's own way to search, which is no choice of the list.
fn own(it: &Setting) -> bool {
    it.key == SEARCH && !it.all.iter().any(|one| one.0 == it.now)
}

/// One setting with what sets it, on the page or in a talk. `within` keeps the names of the two apart.
fn line(doc: &mut Document, at: NodeId, nova: &Nova, it: &Setting, within: &str) -> NodeId {
    let (key, name) = (it.key, if within.is_empty() { it.name.to_owned() } else { it.whole() });
    let name = name.as_str();
    let id = format!("{within}{key}");
    if it.way == Way::Switch {
        let to = if it.is_on() { "off" } else { "on" };
        // What it costs is told to who points at it.
        return ui!(retain doc, at =>
            <div title={&it.about}>{|doc: &mut Document, at| switch_line(doc, at, "settings-line", (name, None), (&id, name), it.is_on(), move |n| {
                n.act(|d| d.set(key, to));
                if key == CALLS { leave::asks(n); }
            })}
                if key == CALLS { {|doc: &mut Document, at| leave::line(doc, at, nova, within)} }
            </div>
        );
    }
    let says = if own(it) { nova.desk.searches().0 } else { it.says(&it.now).to_owned() };
    ui!(retain doc, at =>
        <div class="settings-line"><span>{name}if key == GLASS { <span class="settings-about glass-for">"For menus and pop-ups"</span><span class="settings-about glass-none">"This screen shows no glass"</span> }</span>
            if it.way == Way::Several {
                {|doc: &mut Document, at| {
                    let all = it.all.iter().enumerate().map(|(n, (to, says))| (format!("{id}-{to}"), says.clone(), n));
                    let choices: Vec<_> = it.all.iter().map(|it| it.0.clone()).collect();
                    let now = choices.iter().position(|to| *to == it.now).unwrap_or(usize::MAX);
                    let does = move |n: &mut Nova, at: usize| {
                        let to = n.desk.setting(key).and_then(|it| Some(it.all.get(at)?.0.clone()));
                        to.into_iter().for_each(|to| _ = n.act(|d| d.set(key, &to)));
                    };
                    match key {
                        "size" => several(doc, at, name, "several settings-size digits", all, now, does),
                        "frame" => several_drawn(doc, at, name, "several look-row", all, now, does, Some(sample)),
                        GLASS => ui!(retain doc, at =>
                            <div class="glass-row">
                                {|doc: &mut Document, at| several(doc, at, name, "several", all, now, does)}
                                {|doc: &mut Document, at| slide(doc, at, &id, name, nova.desk.glass())}
                            </div>
                        ),
                        _ => several(doc, at, name, "several", all, now, does),
                    }
                }}
            } else if let Some((model, effort)) = nova.desk.new_sessions_begin_with().filter(|_| key == BEGINS) {
                // The list of the box itself, and not a menu that looks like it.
                <button id={&id} class="act" aria-haspopup="dialog" aria-label={format!("{name} {model} {effort}")} on:click={press({ let id = id.clone(); move |n| crate::talk::open_for_new(n, &id) })}>{&model}if !effort.is_empty() { <span class="settings-effort">{&effort}</span> }<i:{Icon::ChevronDown12} class="caret"/></button>
            } else {
                <button id={&id} class="act" aria-haspopup="menu" aria-label={format!("{name} {says}")} on:click={press({ let (id, on_page) = (id.clone(), within.is_empty()); move |n| choose(n, key, &id, on_page) })}>{&says}<i:{Icon::ChevronDown12} class="caret"/></button>
            }
        </div>
    )
}

/// The frame of a look, a pane on it, and a box in that.
fn sample(doc: &mut Document, at: NodeId, look: usize) -> NodeId {
    let look = Ground::ALL[look].key();
    ui!(retain doc, at => <span class={format!("look-of {look}")} aria-hidden="true"><i><i></i></i></span>)
}

/// How much tint the glass has: what one pulls is a piece of it, over stripes, so one sees there what one gets.
fn slide(doc: &mut Document, at: NodeId, id: &str, name: &str, is: u16) -> NodeId {
    let sets = |n: &mut Nova, to: u16| _ = n.act(|d| d.set(GLASS, &to.to_string()));
    let pulls = move |doc: &mut Document, ev: &mut Event| {
        along_with(doc, ev, Some(".glass-knob"), move |n, to| sets(n, (to * 100.0).round() as u16));
    };
    let node = ui!(retain doc, at =>
        <div id={format!("{id}-slide")} class="glass-slide" role="slider" tabindex="0" aria-label={name} aria-valuemin="0" aria-valuemax="100" aria-valuenow={is.to_string()} aria-valuetext={format!("{is}% tinted")}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev)} on:pointermove={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev)} on:lostpointercapture={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev)}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                // From where it is when its turn comes: two keys can come between two pictures.
                let to: fn(u16) -> u16 = match ev.key {
                    Some(Key::Left | Key::Down) => |is| is.saturating_sub(5),
                    Some(Key::Right | Key::Up) => |is| is + 5,
                    Some(Key::PageDown) => |is| is.saturating_sub(20),
                    Some(Key::PageUp) => |is| is + 20,
                    Some(Key::Home) => |_| 0,
                    Some(Key::End) => |_| 100,
                    _ => return,
                };
                taken(ev);
                hand(doc, move |n| sets(n, to(n.desk.glass()).min(100)));
            }}>
            <div class="glass-way"><i class="glass glass-knob"></i></div>
        </div>
    );
    doc.style(node).var("--at", f32::from(is) / 100.0);
    node
}

fn choose(nova: &mut Nova, key: &'static str, under: &str, on_page: bool) {
    let Some(it) = nova.desk.setting(key) else { return };
    let now = &it.now;
    let one = |(to, says): &(String, String)| {
        let (is, to) = (to == now, to.clone());
        choice(says.as_str(), is, move |n| _ = n.act(|d| d.set(key, &to)))
    };
    let mut all: Vec<_> = it.all.iter().map(one).collect();
    if key == SEARCH && on_page {
        all.push(MenuItem::separator());
        all.push(choice("Custom address", own(&it), |n| write(n, Field::Search)));
    }
    nova.menu(Under::Node(under.into()), it.name, all);
}

/// All that a change of a setting shows in a talk, as one number. None: this Nova has no such setting.
pub fn state(nova: &Nova, set: &Set) -> Option<u64> {
    let it = nova.desk.setting(&set.key)?;
    let mut hash = DefaultHasher::new();
    (it.now, it.all).hash(&mut hash);
    Some(hash.finish())
}

/// An agent changed it or proposes to: the setting itself, with a press that does it or takes it back.
pub fn piece(doc: &mut Document, at: NodeId, nova: &Nova, set: &Set, id: &str) -> NodeId {
    let Some(it) = nova.desk.setting(&set.key) else { return at };
    let (key, is, waits) = (it.key, it.now == set.now, set.asks && it.now != set.now);
    let sets = |to: &str| {
        let to = to.to_owned();
        move |n: &mut Nova| _ = n.act(|d| d.set(key, &to))
    };
    let list = match () {
        () if waits => vec![way("take", format!("Change to \u{201c}{}\u{201d}", it.says(&set.now)), sets(&set.now))],
        () if is && set.was != set.now => vec![way("undo", "Undo", sets(&set.was))],
        () => vec![],
    };
    ui!(retain doc, at =>
        <div class="nova-piece set-piece" role="group" aria-label={it.whole()}>
            <div>{|doc: &mut Document, at| line(doc, at, nova, &it, &format!("in-{id}-"))}</div>
            if !list.is_empty() { <div>{|doc: &mut Document, at| ways(doc, at, &list)}</div> }
        </div>
    )
}

/// Every key, by what it does.
pub fn keys(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    // The nine of them are one line.
    let all = KEYS.iter().filter(|(_, it, _)| !matches!(it, Command::Tab(2..)));
    let all: Vec<_> = all
        .map(
            |(keys, it, name)| {
                if *it == Command::Tab(1) { ("Ctrl+1 to 9", "Go to tab 1 to 9") } else { (*keys, *name) }
            },
        )
        .collect();
    ui!(retain doc, at =>
        <div class="settings-page settings-keys">
            <h3 class="head centre-head">"Everywhere"</h3>
            <div>{|doc: &mut Document, at| crate::over::line(doc, at, nova)}</div>
            <h3 class="head centre-head">"In Nova"</h3>
            for (keys, name) in all.iter().copied(), key = name {
                <div class="settings-line"><span>{name}</span>
                    <span class="settings-caps">for (i, key) in caps(keys).into_iter().enumerate(), key = i { <kbd class="settings-cap">{key}</kbd> }</span>
                </div>
            }
            <h3 class="head centre-head">"In the message box"</h3>
            for (keys, name) in BOX_KEYS.iter().copied(), key = name {
                <div class="settings-line"><span>{name}</span>
                    <span class="settings-caps">for (i, key) in caps(keys).into_iter().enumerate(), key = i { <kbd class="settings-cap">{key}</kbd> }</span>
                </div>
            }
        </div>
    )
}

/// One cap for each key.
pub fn caps(keys: &str) -> Vec<String> {
    let one = |key: &str| match key {
        "Escape" => "Esc".into(),
        "=" => "+".into(),
        "-" => "\u{2212}".into(),
        key => key.to_owned(),
    };
    crate::keys::here(keys).split('+').map(one).collect()
}
