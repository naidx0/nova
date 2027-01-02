//! What can be done with a session, a group and the list itself: where the right button was pressed, and the name that
//! becomes a field there where it stands.

use nova_desk::{Bundle, Hold, Left as Line, Lines, Onto, Show, Side, Strip, View, words};
use nova_model::{Kind, ThingId, WorkspaceId, tools::short};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, ui};

use super::{Mine, OVER, leads, line_of};
use crate::areas::Area;
use crate::float::Under;
use crate::gives;
use crate::news::News;
use crate::nova::Nova;
use crate::over::larges;
use crate::pages;
use crate::press::{choice, ends, hand, in_groups, item, press};
use crate::start::Icon;
use crate::talk::{forked, leaving};
use crate::top::{self, bundles};

#[derive(Clone, PartialEq)]
pub enum Named {
    Session(ThingId),
    /// By the name that it has.
    Group(String),
    /// A group of tabs. Its name is written on its head in the row.
    Bundle(Bundle),
    /// It stands in no list when all in it is above, so its field is on glass.
    Project(WorkspaceId),
}

/// What somebody else shares lives with them, and only they sort it.
pub fn guest(nova: &Nova, id: ThingId) -> bool {
    nova.desk.road_of(id).and_then(|road| nova.desk.computer_at(road)).is_some_and(|c| c.room)
}

/// A page and a terminal stand in no list. Their name is written on their tab.
fn is_tool(nova: &Nova, id: ThingId) -> bool {
    nova.desk.thing(id).is_some_and(|t| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. }))
}

/// Whether the person can give it another name, and there is a place where they see themselves write it.
pub fn can_name(nova: &Nova, id: ThingId) -> bool {
    let there = nova.desk.thing(id).is_some() && nova.desk.nova() != Some(id) && !guest(nova, id);
    there && (!is_tool(nova, id) || nova.desk.tabs().iter().any(|t| t.main == View::Thing(id)))
}

fn is_named(nova: &Nova, id: ThingId) -> bool {
    nova.see::<Mine>().naming == Some(Named::Session(id))
}

/// Whether this group of tabs gets its name now.
pub fn is_naming(nova: &Nova, it: &Bundle) -> bool {
    nova.see::<Mine>().naming.as_ref().is_some_and(|what| matches!(what, Named::Bundle(one) if one == it))
}

/// Whether its name is written on its tab now.
pub fn on_tab(nova: &Nova, id: ThingId) -> bool {
    is_tool(nova, id) && is_named(nova, id)
}

/// Whether it has a line of its own in the list.
pub fn is_listed(nova: &Nova, id: ThingId) -> bool {
    nova.desk.left().iter().any(|line| matches!(line, Line::One(it) | Line::In(it) if *it == id))
}

/// Whether its name is written over its pane now. What stands beside another session is in no list and has no tab.
pub fn in_head(nova: &Nova, id: ThingId) -> bool {
    let settled = || nova.desk.thing(id).is_some_and(|t| nova.desk.settled_on_its_own(t));
    is_named(nova, id) && !is_tool(nova, id) && !settled() && !is_listed(nova, id)
}

pub fn session(nova: &mut Nova, id: ThingId, at: Under) {
    let Some(it) = nova.desk.thing(id) else { return };
    let (settled, pinned, stops) = (it.settled, it.pinned, nova.desk.can_stop(id));
    let (own, tool, talks) = (!guest(nova, id), is_tool(nova, id), matches!(it.kind, Kind::Thread { .. }));
    let pane = nova.desk.tab().map(|t| t.at);
    let beside = pane
        .filter(|_| matches!(nova.desk.front(), View::Thing(front) if front != id && nova.desk.nova() != Some(front)));
    let (named, group, bundled, high) = (can_name(nova, id), at.clone(), at.clone(), at.clone());
    let slim = super::slim(nova);
    let to = nova.desk.elsewhere(id).filter(|_| own).map(|(_, name)| name.to_owned());
    let (pin, pins) = if pinned { (Icon::Pinned, "Unpin") } else { (Icon::Pin, "Pin") };
    let (tick, settles) = if settled { (Icon::Undo, "Reopen") } else { (Icon::Settle, words::SETTLE) };
    // What it is, where it stands, and what ends it: three kinds of things, each by itself.
    let its = [
        named.then(|| item(Icon::Pencil, "Rename", move |n| name(n, Named::Session(id))).keys("F2")),
        (named && talks && it.name != nova_model::NEW && nova.desk.finds_a_name(id)).then(|| {
            item(Icon::RefreshCw, "Rename automatically", move |n| {
                n.act(|d| d.name_anew(id));
                n.tell("Finding a new name.");
            })
        }),
        (named && !settled && !tool).then(|| item(pin, pins, move |n| n.act(|d| d.pin(id, !pinned)))),
        // What one sees over a page is what one means by its link.
        Some(match pages::web_address(nova, id) {
            // The page may have led on since the menu opened.
            Some(_) => item(Icon::Copy, "Copy address", move |n| {
                if let Some(address) = pages::web_address(n, id) {
                    n.copy(address);
                    n.tell("Address copied.");
                }
            }),
            None => item(Icon::Copy, "Copy link", move |n| {
                n.copy(format!("nova://{}", short(id.0)));
                n.tell("Link copied.");
            }),
        }),
        pages::web_address(nova, id)
            .filter(|_| own)
            .map(|_| item(Icon::Plus, "Duplicate", move |n| pages::duplicates(n, id))),
        forked::offers(nova, id),
    ];
    let mine = nova.desk.tabs().into_iter().find(|it| it.main == View::Thing(id)).map(|it| it.id);
    let is_page = matches!(it.kind, Kind::Page { .. });
    let closes = mine.filter(|_| is_page);
    let gives = gives::offers(nova, gives::held(nova, id), at.clone());
    let place = [
        gives,
        mine.filter(|it| larges::can_part(nova, *it))
            .map(|it| item(Icon::ExternalLink, larges::PART, move |n| larges::part(n, it))),
        beside.map(|pane| {
            item(Icon::Split, "Open beside", move |n| {
                n.act_then_type(|d| d.put_down(Hold::Thing(id), Onto::Pane(pane, Side::Right)))
            })
        }),
        (own && !tool).then(|| item(Icon::Layout, "Add to group", move |n| into(n, id, group.clone()))),
        bundles::tab_of(nova, id)
            .filter(|_| own)
            .map(|_| item(Icon::Layout, "Add to group", move |n| bundles::into(n, id, bundled.clone()))),
        leaving::line(nova, id, line_of(nova, id)),
        to.map(|name| {
            item(Icon::Folder, format!("Move to {name}"), move |n| {
                n.act(|d| d.move_to_its_work(id));
                n.tell(format!("Moved to {name}."));
            })
        }),
        // A tile has no lines, and a page is no session.
        (!slim && !is_page).then(|| item(Icon::List, LINES, move |n| lines(n, high.clone()))),
    ];
    let ends = [
        stops.then(|| item(Icon::Stop, words::STOP, move |n| n.act(|d| d.stop(id)))),
        own.then(|| item(tick, settles, move |n| n.act(|d| d.settle(id, !settled)))),
        (own && nova.desk.pending_changes(id))
            .then(|| item(Icon::Undo, "Discard unsent changes", move |n| n.act(|d| d.cancel_changes(id)))),
        // A page is closed, and the small arrow at the tabs still has it.
        closes.map(|tab| item(Icon::X, "Close tab", move |n| top::close(n, tab)).keys(&crate::keys::here("Ctrl+W"))),
        (own && closes.is_none()).then(|| {
            item(Icon::Trash, "Delete", move |n| {
                n.sheet(Under::Node(line_of(n, id)), "Delete", move |_, at, _| Box::new(Deletes { at, id }));
            })
        }),
    ];
    let all = in_groups([its.into(), place.into(), ends.into()]);
    nova.menu(at, "More options", all);
}

/// As it is called in Settings, too. It holds for all of them.
const LINES: &str = "Lines per session";

fn lines(nova: &mut Nova, at: Under) {
    let now = nova.desk.lines();
    let all = [("One", Lines::One), ("Two", Lines::Two), ("Three", Lines::Three)];
    let all = all.map(|(name, it)| choice(name, now == it, move |n| n.act(|d| d.show_lines(it))));
    nova.menu(at, LINES, all.into());
}

/// What can be done with a group.
pub fn group(nova: &mut Nova, name: &str, at: Under) {
    let Some(it) = (0..).map_while(|at| nova.desk.group(at)).find(|g| g.name == name && !g.helpers) else { return };
    let (project, own) = (it.project, it.own.then(|| name.to_owned()));
    let into = own.clone();
    let begins = item(Icon::MessageSquare, "New session here", move |n| super::begin(n, project, own.clone()));
    let folder = into.map(|it| item(Icon::Folder, "Add a folder here", move |n| add_folder(n, Some(it.clone()))));
    let (named, name, is) = (Named::Group(name.into()), name.to_owned(), name.to_owned());
    let renames = item(Icon::Pencil, "Rename", move |n| self::name(n, named.clone()));
    let goes = item(Icon::X, "Remove group, keep sessions", move |n| n.act(|d| d.drop_group(&name)));
    let moves = moves(nova, &is);
    nova.menu(
        at,
        "Group options",
        [begins].into_iter().chain(folder).chain([renames]).chain(moves).chain([goes]).collect(),
    );
}

/// As with the keys on its head, and only where it can go. The empty name is Default.
fn moves(nova: &Nova, name: &str) -> Vec<MenuItem> {
    let all = [(true, Icon::ChevronUp, "Move up", '\u{2191}'), (false, Icon::ChevronDown, "Move down", '\u{2193}')];
    let goes = |(up, sign, says, key)| {
        let (name, to) = (name.to_owned(), nova.desk.head_beside(name, up)?);
        let keys = format!("{}{key}", if cfg!(target_os = "macos") { "\u{2325}" } else { "Alt+" });
        Some(item(sign, says, move |n| super::puts(n, &name, to.as_deref(), true)).keys(&keys))
    };
    all.into_iter().filter_map(goes).collect()
}

/// Into which group this goes.
fn into(nova: &mut Nova, id: ThingId, at: Under) {
    let is = nova.desk.thing(id).and_then(|t| t.group.clone());
    let one =
        |name: &str, to: Option<String>| choice(name, is == to, move |n| n.act(|d| d.put_in_group(id, to.as_deref())));
    let mut all = vec![one(words::DEFAULT, None)];
    all.extend(nova.desk.own_groups().into_iter().map(|name| one(&name.clone(), Some(name))));
    all.push(item(Icon::Layout, words::NEW_GROUP, move |n| begin(n, Some(id))));
    nova.menu(at, "Choose a group", all);
}

/// A new group, with its name open to be written. `with`: what is its first.
pub fn begin(nova: &mut Nova, with: Option<ThingId>) {
    begin_with(nova, with.as_slice());
}

/// A new group, with its name open to be written. `with`: every session that begins in it.
pub fn begin_with(nova: &mut Nova, with: &[ThingId]) {
    let group = nova.act(|d| {
        let name = d.make_group(words::NEW_GROUP);
        for &id in with {
            // What is pinned stands in no group.
            if d.thing(id).is_some_and(|it| it.pinned) {
                d.pin(id, false);
            }
            d.put_in_group(id, Some(&name));
        }
        name
    });
    name(nova, Named::Group(group));
}

/// What can be begun.
pub fn list(nova: &mut Nova, at: Under) {
    begins(nova, at, vec![]);
}

/// The same on the head of Default, which can also go elsewhere.
pub fn default(nova: &mut Nova, at: Under) {
    let moves = moves(nova, "");
    begins(nova, at, moves);
}

fn begins(nova: &mut Nova, at: Under, moves: Vec<MenuItem>) {
    let room = matches!(at, Under::Point(..));
    let mut all = vec![
        item(Icon::MessageSquare, "New session", |n| leads(n, |d| _ = d.new_tab(Strip::Agent))),
        item(Icon::Layout, words::NEW_GROUP, |n| begin(n, None)),
        item(Icon::Folder, "Open folder", |n| add_folder(n, n.desk.group_here())),
        item(Icon::ArrowDown, super::bring::NAME, super::bring::open),
    ];
    // Who presses in the empty room of the list mostly wants to put something there.
    if room {
        all.swap(0, 1);
    }
    all.extend(moves);
    nova.menu(at, "List options", all);
}

/// The person chooses a folder, and a new session begins in it, in this group of theirs.
fn add_folder(nova: &mut Nova, group: Option<String>) {
    crate::talk::projects::open(nova, group);
}

/// Its name becomes a field with all of it chosen, there where it stands.
pub fn name(nova: &mut Nova, what: Named) {
    let mut listed = !matches!(what, Named::Project(_) | Named::Bundle(_));
    if let Named::Session(id) = what {
        if !can_name(nova, id) {
            return;
        }
        listed = !is_tool(nova, id);
        if nova.desk.thing(id).is_some_and(|t| t.settled) {
            if let Some(at) = nova.desk.put_by().iter().position(|it| *it == id) {
                let mine = nova.my::<Mine>();
                mine.settled = mine.settled.max(at + 1).max(super::FEW);
            } else if is_listed(nova, id) {
                // A settled session that asks for input still has its own row.
                nova.act(|d| d.unfold_to(id));
            } else {
                // Only the visible pane can show a field for a helper without a row.
                listed = false;
                if nova.here() != Some(id) {
                    nova.act(|d| d.go(View::Thing(id)));
                }
            }
        } else if listed {
            nova.act(|d| d.unfold_to(id));
        }
    }
    // A tile has no room to write a name.
    let came = listed && (nova.narrow || nova.slim()) && !nova.is_open(OVER);
    if came {
        super::come(nova);
    } else if listed && nova.large() {
        super::edge::comes(nova);
    }
    let mine = nova.my::<Mine>();
    mine.naming = Some(what);
    mine.came = came;
    nova.focus_on("naming", Some(0));
}

/// Enter, or a press somewhere else: that is its name now. An empty one changes nothing.
fn named(nova: &mut Nova, what: &Named, name: &str) {
    let mine = nova.my::<Mine>();
    if mine.naming.as_ref() != Some(what) {
        return;
    }
    mine.naming = None;
    if std::mem::take(&mut mine.came) && nova.is_open(OVER) || nova.is_open(RENAME) {
        nova.shut();
    } else if nova.large() {
        super::edge::goes(nova);
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if !name.is_empty() {
        nova.act(|d| match what {
            Named::Session(id) => d.rename(*id, &name),
            Named::Group(was) => d.rename_group(was, &name),
            Named::Bundle(was) => d.rename_bundle(was, Bundle { name: name.clone(), ..was.clone() }),
            Named::Project(id) => d.rename_project(*id, &name),
        });
    }
}

pub fn field(doc: &mut Document, at: NodeId, what: Named, name: &str) -> NodeId {
    let enters = what.clone();
    let begun = doc.get_element_by_id("naming").is_some();
    let node = ui!(retain doc, at =>
        <input id="naming" class="naming" aria-label="Name"
            // It lies in a button, which would take the press and the space. The keys of the window go on to it.
            on:click={|_: &mut Document, ev: &mut Event| ev.stop()}
            on:pointerdown={|_: &mut Document, ev: &mut Event| ev.stop()}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                if !ev.mods.primary {
                    ev.stop();
                }
                let what = enters.clone();
                ends(doc, ev, move |n, name| {
                    named(n, &what, &name.unwrap_or_default());
                    n.focus_box();
                });
            }}
            on:blur={move |doc: &mut Document, ev: &mut Event| {
                let (what, name) = (what.clone(), doc.input_value(ev.current).to_owned());
                hand(doc, move |n| named(n, &what, &name));
            }}/>
    );
    if !begun {
        doc.set_input_value(node, name);
    }
    node
}

const RENAME: &str = "Rename";

/// What can be done with a project, where it is chosen.
pub fn project(nova: &mut Nova, id: WorkspaceId, at: String) {
    let under = Under::Node(at.clone());
    let all = vec![
        item(Icon::Pencil, RENAME, move |n| {
            n.sheet(Under::Node(at.clone()), RENAME, move |_, at, _| Box::new(Renames { at, id }));
            name(n, Named::Project(id));
        }),
        item(Icon::X, "Remove from list, keep sessions", move |n| n.act(|d| d.close_project(id, true))),
    ];
    nova.menu(under, "Project options", all);
}

struct Renames {
    at: NodeId,
    id: WorkspaceId,
}

impl Area for Renames {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, _: &News) {
        let Some(it) = nova.desk.project(self.id) else { return };
        ui!(retain doc, self.at => <div class="renames">{|doc: &mut Document, at| field(doc, at, Named::Project(it.id), it.reads)}</div>);
    }
}

/// The second press before a session is gone.
struct Deletes {
    at: NodeId,
    id: ThingId,
}

impl Area for Deletes {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let id = self.id;
        let Some(it) = nova.desk.thing(id).filter(|_| news.any(|show| matches!(show, Show::List | Show::Thing(_))))
        else {
            return;
        };
        let project = nova.desk.project(it.workspace).map_or("the project", |it| it.reads);
        let (says, applies) = words::deletes(it, project);
        ui!(retain doc, self.at =>
            <div class="deletes">
                <p>{says}</p>
                <div class="answers two">
                    if applies { <button id="delete-applies" class="act pill" on:click={press(move |n| { n.act(|d| d.take_copy(id, true)); n.shut(); })}>"Apply changes"</button> }
                    <button id="delete-yes" class="act pill main" on:click={press(move |n| { n.act(|d| d.delete(id)); n.shut(); })}>"Delete"</button>
                    <button id="delete-no" class="act pill" on:click={press(Nova::shut)}>"Cancel"</button>
                </div>
            </div>
        );
        crate::float::safe(doc, self.at, "#delete-no");
    }
}
