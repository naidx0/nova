//! How the window is, and every key.

use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::door::PROGRAMS;
use nova_desk::settings::{AGENTS_MAY, ASKS_WHOM, BEGINS, CALLS, LEARNS, SEARCH, Setting, TELLS_NOBODY, Way};
use nova_desk::{BOX_KEYS, Command, Ground, KEYS};
use nova_model::tools::Set;
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use super::row::{field, switch_line, way, ways};
use super::{Field, Page, may, programs, write};
use crate::alerts::leave;
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, press};
use crate::rove::{several, several_drawn};
use crate::signs::boxed::{AT_HEADS, Of, boxed};
use crate::start::Icon;

#[cfg(target_os = "macos")]
const SHOW: &str = "Show in Finder";
#[cfg(not(target_os = "macos"))]
const SHOW: &str = "Show in Explorer";

/// How the window is.
pub fn general(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let mut heads: Vec<(&str, Vec<Setting>)> = vec![];
    for it in nova.desk.settings() {
        match heads.last_mut().filter(|last| last.0 == it.head) {
            Some(last) => last.1.push(it),
            None => heads.push((it.head, vec![it])),
        }
    }
    ui!(retain doc, at =>
        <div class="settings-page">
            for (head, all) in heads.iter(), key = *head {
                <div>if *head == AGENTS_MAY { {|doc: &mut Document, at| may::draw(doc, at, nova)} } else {
                    {|doc: &mut Document, at| self::head(doc, at, head)}
                    for it in all.iter(), key = it.key {
                        <div>
                            if it.key == SEARCH && page.field == Some(Field::Search) {
                                <div class="settings-line"><span>{it.name}</span>
                                    <div class="settings-own">{|doc: &mut Document, at| field(Field::Search, "Address, with %s for the words", if own(it) { &it.now } else { "" })(doc, at)}</div></div>
                            } else {
                                {|doc: &mut Document, at| line(doc, at, nova, it, "")}
                            }
                            if it.key == LEARNS && nova.desk.has_habits() {
                                <div class="settings-line"><span>"What it learned so far"</span>
                                    <button id="forget-habits" class="act" on:click={press(|n| n.act(|d| d.forget_habits()))}>"Forget it"</button></div>
                            }
                        </div>
                    }
                    if all.iter().any(|it| it.key == SEARCH) { {|doc: &mut Document, at| crate::pages::imported(doc, at, nova)} }
                } </div>
            }
            {|doc: &mut Document, at| super::came::reader(doc, at, nova)}
            {|doc: &mut Document, at| programs::draw(doc, at, nova)}
            {|doc: &mut Document, at| self::head(doc, at, "This Nova")}
            {|doc: &mut Document, at| crate::setup::update(doc, at, nova)}
            <div class="settings-line"><span id="tells-nobody" title={ASKS_WHOM}>{TELLS_NOBODY}</span></div>
            <div class="settings-line settings-told"><span>"Your work is kept in"<span class="settings-about">{nova.data.display().to_string()}</span></span>
                <button id="show-work" class="act" on:click={press(|n| { let data = n.data.clone(); n.system(move |host| _ = host.reveal_path(&data)); })}>{SHOW}</button>
            </div>
            <div class="settings-line" title="With the version of Nova and of your system, and nothing else."><span>{nova_desk::BROKE}</span>
                <button id="tell-broke" class="act" on:click={press(crate::broke::tell)}>"Open"</button>
            </div>
            {|doc: &mut Document, at| crate::setup::away(doc, at, nova)}
        </div>
    )
}

/// The name of a group, and what kind of thing it is about.
pub fn head(doc: &mut Document, at: NodeId, name: &str) -> NodeId {
    let (of, sign) = match name {
        "Look" => (Of::Looks, Icon::Looks),
        "Pages" => (Of::Web, Icon::Globe),
        "Agents" => (Of::Agents, Icon::Cell),
        AGENTS_MAY => (Of::Agents, Icon::MayAsks),
        "Notifications" => (Of::Letters, Icon::Asks),
        "Inbox" => (Of::Letters, Icon::Inbox),
        "While you write" => (Of::Memory, Icon::Memories),
        PROGRAMS => (Of::Computers, Icon::Terminal),
        "This Nova" => (Of::Computers, Icon::Settings),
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
        <div class="settings-line"><span>{name}</span>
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
        all.push(choice("An address of your own", own(&it), |n| write(n, Field::Search)));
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
                if *it == Command::Tab(1) { ("Ctrl+1 to 9", "The first tab to the ninth") } else { (*keys, *name) }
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
            <h3 class="head centre-head">"In the box of a talk"</h3>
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
