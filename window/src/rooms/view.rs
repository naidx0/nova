//! The sheet on the people of a thread: who is in it and what they may, or how somebody is invited. And the signs that
//! say that others are in there.

use nova_desk::{Show, words};
use nova_model::{
    ThingId,
    rooms::{Guest, May, Room, See, Shared, SharedIs, tells_own},
};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{
    FIELD, Rooms, Step, choose, end, invites, leave, let_guest, make, named, names, of, open, rename, share, shut, to,
    typed,
};
use crate::areas::Area;
use crate::control::accounts::signs_in;
use crate::devices;
use crate::left::change::guest;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{Press, hand, opens, press, taken};
use crate::start::Icon;

const ALL: [(May, &str, &str, &str); 3] = [
    (May::Read, "read", "Read", ""),
    (May::Write, "write", "Read and write", ""),
    (May::Ask, "ask", "Write and ask the agent, on your plan", "In the folder of this session"),
];
const SEES: [(See, &str, &str); 2] =
    [(See::FromNow, "now", "Only what is said from now on"), (See::All, "all", "All messages, also those from before")];

pub struct People {
    at: NodeId,
    thing: ThingId,
}

impl People {
    pub fn new(at: NodeId, thing: ThingId) -> Self {
        Self { at, thing }
    }
}

impl Area for People {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        if !news.own::<Rooms>() && !news.any(|show| matches!(show, Show::Computers | Show::Thing(_) | Show::List)) {
            return;
        }
        let it = nova.see::<Rooms>();
        let key = match it.step {
            Step::People => "people",
            Step::Choose { .. } => "choose",
            Step::Offer { .. } => "offer",
            Step::Name => "name",
        };
        ui!(retain doc, self.at =>
            <div class="room-sheet">
                // Another step is another page: nothing of the one before stays, no field and no words in it.
                for key in [key], key = key {
                    <div class="room-page scrolls soft-end">{|doc: &mut Document, at| match (&it.step, key) {
                        (Step::People, _) => people(doc, at, nova, thing),
                        (Step::Choose { workspace, may, see }, _) => chosen(doc, at, nova, thing, *workspace, *may, *see),
                        (Step::Offer { made, .. }, _) => offer(doc, at, made.as_ref().map(|it| (it.link(), it.digits()))),
                        (Step::Name, _) => name(doc, at, thing),
                    }}</div>
                }
                if let Some(why) = &it.trouble { <p class="room-trouble" role="alert">{why}</p> }
            </div>
        );
    }
}

fn may_words(may: May) -> &'static str {
    match may {
        May::Read => "Can read",
        May::Write => "Can read and write",
        May::Ask => "Can write and ask the agent",
    }
}

/// A small press at the end of a line. `heard` says of what it is.
struct Tool {
    id: String,
    name: &'static str,
    heard: String,
    does: Press,
}

fn person(doc: &mut Document, at: NodeId, id: &str, name: &str, more: &str, tools: Vec<Tool>) -> NodeId {
    ui!(retain doc, at =>
        <div id={id.to_owned()} class="room-person" role="group" aria-label={format!("{name}, {more}")}>
            <div class="room-who"><p class="room-called fades">{name}</p><p class="room-more fades">{more}</p></div>
            for it in tools.iter(), key = it.id.clone() {
                <button id={it.id.clone()} class="act bare" aria-label={&it.heard} on:click={Press::clone(&it.does)}>{it.name}</button>
            }
        </div>
    )
}

fn renames(thing: ThingId) -> Tool {
    let heard = "Change your name here".into();
    Tool { id: "room-rename".into(), name: "Change name", heard, does: press(move |n| rename(n, thing)) }
}

fn people(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let room = of(nova, thing);
    let mine = room.is_some_and(|room| room.me.is_none());
    let own = nova.desk.tells_own(thing);
    let why = own.map_or_else(|| words::NOT_WITH_OTHERS.into(), |it| tells_own(&it.label));
    // Another account has a folder of Nova's, with no words of the person in it.
    let more = own.and_then(|it| Some((it.label.clone(), it.name.clone(), it.accounts.as_ref()?.next.clone())));
    let host = nova.desk.host_for(thing);
    let (theirs, over) = (guest(nova, thing), shut(nova, thing));
    let changes = nova.see::<Rooms>().changes;
    ui!(retain doc, at =>
        <div class="room-in">
            if let Some(room) = room {
                <div>{|doc: &mut Document, at| {
                    let what = if mine { "You. It is your session" } else { "It is their session" };
                    person(doc, at, "room-owner", &room.owner.name, what, mine.then(|| renames(thing)).into_iter().collect())
                }}</div>
                for g in room.guests.iter(), key = g.who.id.0 {
                    <div>
                        {|doc: &mut Document, at| one(doc, at, thing, room, g)}
                        if mine && changes == Some(g.who.id) {
                            <div role="radiogroup" aria-label={format!("What {} can do", g.who.name)}>
                                for (may, key, name, more) in ALL, key = key {
                                    <div>{|doc: &mut Document, at| {
                                        let id = g.who.id;
                                        let does = press(move |n| let_guest(n, thing, id, may));
                                        option(doc, at, format!("let-{key}"), name, more, may == g.may, does)
                                    }}</div>
                                }
                            </div>
                        }
                    </div>
                }
                if !room.shared.is_empty() { <p class="head">"Shared here"</p> }
                for it in room.shared.iter(), key = it.id.0 {
                    <div>{|doc: &mut Document, at| in_it(doc, at, thing, it)}</div>
                }
            }
            if theirs {
                if over { <p class="room-words">"Its owner ended it for you. What you have read so far is still here until you leave."</p> }
                <button id="room-leave" class="row room-line" on:click={press(move |n| leave(n, thing))}>
                    <i:x/><span class="room-who"><span class="room-called">"Leave"</span></span>
                </button>
            } else if invites(nova, thing) {
                <button id="room-invite" class="row room-line" on:click={press(move |n| choose(n, thing))}>
                    <i:plus/><span class="room-who"><span class="room-called">"Invite somebody"</span></span>
                </button>
            } else if !nova.desk.works_with_others(thing) {
                <p class="room-words">{why}</p>
                if let Some((label, agent, next)) = more {
                    <button id="room-account" class="row room-line" on:click={press(move |n| {
                        n.shut();
                        signs_in(n, host, &agent, &next);
                    })}>
                        <i:plus/><span class="room-who"><span class="room-called">{format!("Add another {label} account for rooms")}</span></span>
                    </button>
                }
            } else {
                <p class="room-words">"To invite somebody, open this session on the computer it lives on."</p>
            }
        </div>
    )
}

/// Somebody in it. The owner can change what they may, and end it.
fn one(doc: &mut Document, at: NodeId, thing: ThingId, room: &Room, g: &Guest) -> NodeId {
    let (id, name) = (g.who.id, &g.who.name);
    let me = room.me == Some(id);
    let tools = if room.me.is_none() {
        let changes = press(move |n| {
            let it = n.my::<Rooms>();
            it.changes = (it.changes != Some(id)).then_some(id);
        });
        vec![
            Tool {
                id: format!("change-{id}"),
                name: "Change",
                heard: format!("Change what {name} can do"),
                does: changes,
            },
            Tool {
                id: format!("end-{id}"),
                name: "End",
                heard: format!("End it for {name}"),
                does: press(move |n| end(n, thing, id)),
            },
        ]
    } else {
        me.then(|| renames(thing)).into_iter().collect()
    };
    let role = if me { "You" } else { may_words(g.may) };
    let detail = if g.workspace { format!("{role} in this workspace") } else { role.into() };
    person(doc, at, &format!("person-{id}"), name, &detail, tools)
}

fn in_it(doc: &mut Document, at: NodeId, thing: ThingId, it: &Shared) -> NodeId {
    let id = it.id;
    let does = press(move |n| n.act(|d| d.unshare(thing, id)));
    let ends = Tool { id: format!("unshare-{id}"), name: "End", heard: format!("End sharing {}", it.name), does };
    person(doc, at, &format!("shared-{id}"), &it.name, share::what(it.is), vec![ends])
}

/// One of several. The tick has its place also when it is not there.
fn option(doc: &mut Document, at: NodeId, id: String, name: &str, more: &str, on: bool, does: Press) -> NodeId {
    ui!(retain doc, at =>
        <button id={id} class="row room-line" title={more} role="radio" tabindex={crate::rove::stop(on)} aria-checked={on.to_string()} on:click={Press::clone(&does)}>
            <span class="ticks">if on { <i:check/> }</span>
            <span class="room-who"><span class="room-called">{name}</span></span>
        </button>
    )
}

fn chosen(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, workspace: bool, may: May, see: See) -> NodeId {
    let first = nova.desk.room(thing).is_none();
    let alone = of(nova, thing).is_none();
    let set = |workspace, may, see| press(move |n| n.my::<Rooms>().step = Step::Choose { workspace, may, see });
    ui!(retain doc, at =>
        <div class="room-in">
            <h2 class="room-head">"Invite somebody"</h2>
            <p class="head">"Share"</p>
            <div role="radiogroup" aria-label="Share">
                <div>{|doc: &mut Document, at| option(doc, at, "scope-session".into(), "This session", "", !workspace, set(false, may, see))}</div>
                <div>{|doc: &mut Document, at| option(doc, at, "scope-workspace".into(), "This workspace, with its new sessions", "Also those that are settled", workspace, set(true, may, see))}</div>
            </div>
            <p class="head">"They can"</p>
            <div role="radiogroup" aria-label="They can">
                for (one, key, name, more) in ALL, key = key {
                    <div>{|doc: &mut Document, at| option(doc, at, format!("may-{key}"), name, more, one == may, set(workspace, one, see))}</div>
                }
            </div>
            if may == May::Ask { <p id="may-means" class="room-words">"The agent can change files there, and asks you before a command."</p> }
            <p class="head">"They see"</p>
            <div role="radiogroup" aria-label="They see">
                for (one, key, name) in SEES, key = key {
                    <div>{|doc: &mut Document, at| option(doc, at, format!("see-{key}"), name, "", one == see, set(workspace, may, one))}</div>
                }
            </div>
            if first {
                <p class="head">"Your name, as they see it"</p>
                <div>{|doc: &mut Document, at| field(doc, at, "Owner", move |n, name| make(n, thing, name))}</div>
            }
            <div class="room-ends">
                <button id="room-cancel" class="act bare" on:click={press(move |n| if alone { n.shut() } else { to(n, Step::People) })}>
                    {if alone { "Cancel" } else { "Back" }}
                </button>
                <button id="room-make" class="act main" on:click={move |doc: &mut Document, _: &mut Event| {
                    let name = typed(doc);
                    hand(doc, move |n| make(n, thing, &name));
                }}>"Make a link"</button>
            </div>
        </div>
    )
}

fn offer(doc: &mut Document, at: NodeId, made: Option<(&str, &str)>) -> NodeId {
    ui!(retain doc, at =>
        <div class="room-in">
            <h2 class="room-head">"In their Nova: Connections, I have a link"</h2>
            if let Some((link, digits)) = made {
                <div>{|doc: &mut Document, at| devices::invites(doc, at, "room", link, digits)}</div>
            } else {
                <p class="room-words" role="status">"One moment"</p>
            }
            <div class="room-ends"><button id="room-cancel" class="act bare" on:click={press(|n| to(n, Step::People))}>"Cancel"</button></div>
        </div>
    )
}

fn field(doc: &mut Document, at: NodeId, hint: &str, done: impl Fn(&mut Nova, &str) + Clone + 'static) -> NodeId {
    ui!(retain doc, at =>
        <input id={FIELD} class="types room-field" type="text" autocomplete="off" placeholder={hint} aria-label="Your name"
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                if ev.key == Some(Key::Enter) {
                    taken(ev);
                    let (name, done) = (typed(doc), done.clone());
                    hand(doc, move |n| done(n, &name));
                }
            }}/>
    )
}

fn name(doc: &mut Document, at: NodeId, thing: ThingId) -> NodeId {
    ui!(retain doc, at =>
        <div class="room-in">
            <h2 class="room-head">"Your name here"</h2>
            <div>{|doc: &mut Document, at| field(doc, at, "Your name", move |n, name| named(n, thing, name))}</div>
            <div class="room-ends">
                <button id="room-cancel" class="act bare" on:click={press(Nova::shut)}>"Not now"</button>
                <button id="room-named" class="act main" on:click={move |doc: &mut Document, _: &mut Event| {
                    let name = typed(doc);
                    hand(doc, move |n| named(n, thing, &name));
                }}>"Use this name"</button>
            </div>
        </div>
    )
}

/// The others in the head of its pane, by name. A press says who, and is where it ends.
pub fn heads(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let names = of(nova, thing).map(names);
    ui!(retain doc, at =>
        <div class="room-heads">
            if let Some(names) = names {
                <button id={format!("people-{thing}")} class="act bare room-names" aria-haspopup="dialog" aria-label={format!("Shared with {names}")} on:click={press(move |n| {
                    if n.is_open(super::NAME) { n.shut() } else { open(n, thing) }
                })}><i:{Icon::Users}/><span class="fades">{names.clone()}</span></button>
            }
        </div>
    )
}

/// That something is in a room, wherever it stands. A press goes to who is in there, where it can be ended.
pub fn shared_sign(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let has = |it: &Shared| it.from == Some(thing) && it.is != SharedIs::Change;
    let mine = |room: &&Room| room.me.is_none() && !room.alone() && room.shared.iter().any(has);
    let room = nova.desk.rooms().find(mine).map(|room| (room.thing, names(room)));
    ui!(retain doc, at =>
        <div class="room-heads">
            if let Some((room, names)) = room {
                <button id="head-with" class="act bare room-names" aria-label={format!("Shared with {names}")} on:click={opens(move |n| {
                    n.act(|d| d.go(nova_desk::View::Thing(room)));
                    if n.desk.in_a_tab() != Some(false) { open(n, room) }
                })}><i:{Icon::Users}/><span class="fades">{names.clone()}</span></button>
            }
        </div>
    )
}
