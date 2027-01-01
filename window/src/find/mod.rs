//! Find: any session by a word of it, pages one was at, what was made, every setting and everything a key can do. Typing
//! looks, up and down move, Enter opens.

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;

use nova_desk::services::Service;
use nova_desk::{CanDo, Command, Desk, Doable, HERE, Show, Sign, Strip, View, words};
use nova_model::{ItemId, Kind, PieceId, Profile, ThingId, WorkspaceId};
use stencil_ui::{Document, Event, Key, NodeId, ScrollBehavior, ScrollBlock, Sheet, sheet, ui};

use crate::areas::Area;
use crate::control::{self, connect, library};
use crate::gives::{self, To};
use crate::left::begin_in;
use crate::news::News;
use crate::nova::{Nova, box_id};
use crate::pages::End;
use crate::press::{self, open, opens, soon};
use crate::reach;
use crate::start::Icon;
use crate::table::Taken;
use crate::{marks, pages, plugs, signs, terminal};

pub const SHEET: Sheet = sheet!("find.css");
pub const NAME: &str = "Find";
/// Before something is typed.
const LAST: usize = 5;
/// Nine lines fit. So many are drawn with a letter, and as many again when one comes near their end.
const DRAWN: usize = 14;
const LETTERS: usize = 2;
/// Services that begin like what is typed, and from how many letters on: two mean too many things that are here already.
const SERVICES: usize = 3;
const SERVICE_LETTERS: usize = 3;
const PROJECTS: usize = 3;
/// Pages one was at that are not open, and what was made.
const VISITED: usize = 3;
const MADE: usize = 5;

#[derive(Clone, PartialEq)]
enum Hit {
    /// A thread, and the place in it that has the words.
    Thing(ThingId, Option<ItemId>),
    /// The address of a page one was at, and its name.
    Visited(String, String),
    Made(PieceId),
    /// A new session in a project that is called so.
    Begin(WorkspaceId),
    Do(CanDo),
    /// One that is not connected yet.
    Connect(&'static Service),
    /// What was typed goes into the box of Nova.
    Nova,
}

/// What is typed, and which line the keys are at.
#[derive(Default)]
struct Typed {
    /// In small letters, as they are looked for.
    words: String,
    /// As they were typed, for Nova.
    typed: String,
    at: usize,
    /// The keys went to it, so it is said. While one types the letters are heard.
    steps: bool,
    /// How often one came to the end of what is drawn.
    further: usize,
    /// It looks for a session into whose box this goes, and for nothing else.
    gives: Option<Rc<dyn Taken>>,
    /// Said right before it opens, so that the next time it looks for everything again.
    fresh: bool,
}

/// One looks for the session that gets this.
pub fn gives(nova: &mut Nova, given: Rc<dyn Taken>) {
    nova.shut();
    *nova.my() = Typed { gives: Some(given), fresh: true, ..Typed::default() };
    nova.act(|d| d.run(Command::Find));
}

pub struct Find {
    at: NodeId,
    first: bool,
    /// As in `Typed`, when it was drawn last.
    further: usize,
}

impl Find {
    pub fn new(doc: &mut Document, at: NodeId) -> Self {
        // It begins with nothing, whatever was looked for the last time.
        soon(doc, |n| {
            let typed = n.my::<Typed>();
            if !std::mem::take(&mut typed.fresh) {
                typed.gives = None;
            }
            types(n, "");
            n.act(Desk::ask_library);
        });
        Self { at, first: true, further: 0 }
    }
}

impl Area for Find {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Found | Show::List | Show::Thing(_) | Show::Tabs))
            && !news.own::<Typed>()
        {
            return;
        }
        let first = std::mem::take(&mut self.first);
        let words = if first { "" } else { &nova.see::<Typed>().words };
        let (all, at) = if first { (hits(nova, ""), 0) } else { now(nova) };
        // Before Nova stands what was not found.
        let none = !words.is_empty() && all.first().is_none_or(|hit| *hit == Hit::Nova);
        let drawn = (DRAWN * (1 + nova.see::<Typed>().further)).max(at + DRAWN / 2);
        let called = |hit: &Hit| if let Hit::Thing(id, _) = hit { Some(&*nova.desk.thing(*id)?.name) } else { None };
        let names: Vec<_> = all.iter().take(drawn).map(called).collect();
        let alike = |i: usize| names[i].is_some() && names.iter().filter(|it| **it == names[i]).count() > 1;
        let quiet = if nova.desk.searching() { "Looking." } else { "Nothing has these words." };
        let not_searched = nova.desk.not_searched().filter(|_| !words.is_empty());
        // The keyboard stays in the field, and only what has it is read aloud: so this says the line.
        let says = all.get(at).filter(|_| !first && nova.see::<Typed>().steps);
        let says = says.map(|hit| {
            let ((heard, end), place) = (heard(nova, hit, words, alike(at)), format!("{} of {}", at + 1, all.len()));
            // It is said aloud once, when one comes to it, and not again when a minute is over.
            marks::listed(&[&heard, &end.once(), kind(nova, hit), &place])
        });
        let gives = nova.see::<Typed>();
        let gives = gives.gives.is_some() && (!first || gives.fresh);
        let hint = if gives { "Give to which session" } else { "Find a session, or something to do" };
        let (mut field, mut lit) = (NodeId::default(), None);
        ui!(retain doc, self.at =>
            <div class="find">
                <label class="find-head">
                    <i:search/>
                    <input ref={&mut field} id="find-words" placeholder={hint} aria-label={if gives { hint } else { NAME }}
                        on:input={|doc: &mut Document, ev: &mut Event| press::typing(doc, ev, |n, words| types(n, words.trim()))}
                        on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}/>
                </label>
                <span class="find-at" role="status" aria-label={says.unwrap_or_default()}></span>
                <div class="hits scrolls soft-end" role="listbox" aria-label="What was found"
                    on:scroll={move |doc: &mut Document, ev: &mut Event| {
                        let (y, most) = (doc.node(ev.current).scroll.y, doc.max_scroll(ev.current).y);
                        if y > 0.0 && most - y < 200.0 {
                            soon(doc, move |n| if hits(n, &n.see::<Typed>().words).len() > drawn { n.my::<Typed>().further += 1; });
                        }
                    }}>
                    if none { <p class="none">{quiet}</p> }
                    for (i, hit) in all.iter().enumerate().take(drawn), key = key(hit) {
                        <div>
                            if let Some(name) = head(nova, &all, i, words.is_empty()) { <h3 class="head">{name}</h3> }
                            {|doc: &mut Document, host| {
                                let node = one(doc, host, nova, hit, words, i == at, alike(i));
                                if i == at { lit = Some(node); }
                                node
                            }}
                        </div>
                    }
                    if let Some(says) = not_searched.as_ref().filter(|_| all.len() <= drawn) { <p class="none">{says}</p> }
                </div>
            </div>
        );
        if first {
            doc.focus(field);
        }
        // Who scrolls stays where they are when more is drawn.
        let further = nova.see::<Typed>().further;
        let more = std::mem::replace(&mut self.further, further) < further;
        if let Some(lit) = lit.filter(|_| news.own::<Typed>() && !more) {
            // The first one has its head above it, and with that out of sight the list was already near its end.
            match doc.closest(lit, ".hits").filter(|_| at == 0) {
                Some(list) => doc.scroll_to(list, 0.0, 0.0, ScrollBehavior::Auto),
                None => doc.scroll_into_view(lit, ScrollBlock::Nearest),
            }
        }
    }
}

fn types(nova: &mut Nova, typed: &str) {
    let (gives, words) = (nova.my::<Typed>().gives.take(), typed.to_lowercase());
    *nova.my() = Typed { words: words.clone(), typed: typed.into(), gives, ..Typed::default() };
    nova.act(|d| d.find(&words));
}

fn step(nova: &mut Nova, by: isize) {
    let (all, at) = now(nova);
    let typed = nova.my::<Typed>();
    (typed.at, typed.steps) = (at.saturating_add_signed(by).min(all.len().saturating_sub(1)), true);
}

fn keys(doc: &mut Document, ev: &mut Event) {
    let does: fn(&mut Nova) = match ev.key {
        Some(Key::Down) => |n| step(n, 1),
        Some(Key::Up) => |n| step(n, -1),
        Some(Key::Enter) => |n| {
            let (all, at) = now(n);
            all.get(at).cloned().into_iter().for_each(|hit| go(n, hit));
        },
        Some(Key::Tab) if !ev.mods.primary && !ev.mods.shift => |n| go(n, Hit::Nova),
        _ => return,
    };
    ev.prevent();
    open(doc, does);
}

/// Where a word stands in `text`, whatever its case. Only for letters that keep their length in lower case.
fn place(text: &str, word: &str) -> Option<(usize, usize)> {
    let low = text.to_lowercase();
    let at = low.find(word).filter(|_| low.len() == text.len())?;
    text.is_char_boundary(at + word.len()).then_some((at, at + word.len()))
}

/// What stands there, and which line of it the keys are at.
fn now(nova: &Nova) -> (Vec<Hit>, usize) {
    let typed = nova.see::<Typed>();
    let all = hits(nova, &typed.words);
    let at = typed.at.min(all.len().saturating_sub(1));
    (all, at)
}

/// What fits the words, best first: what is called so, then what can be done, then where they were said, and last of all Nova.
fn hits(nova: &Nova, words: &str) -> Vec<Hit> {
    let mut all = everything(nova, words);
    if let Some(given) = &nova.see::<Typed>().gives {
        all.retain(|hit| matches!(hit, Hit::Thing(id, _) if gives::would(nova, &**given, *id)));
    }
    all
}

fn everything(nova: &Nova, words: &str) -> Vec<Hit> {
    let desk = &nova.desk;
    let last = || {
        let open = desk.tabs().into_iter().flat_map(|t| if t.inside.is_empty() { vec![t.main] } else { t.inside });
        let all = open.filter_map(View::thing).chain(desk.threads().iter().copied());
        // One thread can stand in several panes: its talk, its plan, its changes.
        let mut seen = HashSet::new();
        let all = all.chain(desk.settled().iter().copied()).filter(|id| seen.insert(*id));
        let mut all: Vec<_> = all.filter_map(|id| desk.thing(id)).collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.touched));
        all.into_iter()
    };
    if words.is_empty() {
        // Enter goes back to the one before. Nobody looks for the one they are in.
        let here = desk.front().thing();
        let last = last().filter(|it| Some(it.id) != here).take(LAST).map(|it| Hit::Thing(it.id, None));
        return last.chain(desk.does_first().into_iter().map(Hit::Do)).collect();
    }
    let fits = |name: &str| words.split_whitespace().all(|word| place(name, word).is_some());
    let named = |id| {
        let project = || desk.project_at(id).is_some_and(|it| fits(words::folder(it.name)));
        desk.thing(id).is_some_and(|it| fits(&it.name)) || project()
    };
    let (mut all, said): (Vec<_>, Vec<_>) = desk.hits().partition(|hit| named(hit.thing));
    all.sort_by_key(|hit| is_page(nova, hit.thing));
    let mut all: Vec<_> = all.into_iter().map(|hit| Hit::Thing(hit.thing, hit.item)).collect();
    // Whoever types what they are called, as other programs do too, means all of them.
    if ["session", "sessions", "thread", "threads"].contains(&words) {
        let found: HashSet<_> = desk.hits().map(|hit| hit.thing).collect();
        all.extend(
            last().filter(|it| it.is_thread() && !found.contains(&it.id)).take(LAST).map(|it| Hit::Thing(it.id, None)),
        );
    }
    let long = words.chars().count() >= LETTERS;
    if long {
        all.extend(pages::visited(nova, words, VISITED).into_iter().map(|(address, name)| Hit::Visited(address, name)));
        // Programs after all the rest: many of them are called alike.
        let mut made: Vec<_> = desk.library_with_code();
        made.retain(|it| fits(&library::name(it.1).0));
        made.sort_by_key(|it| nova_desk::is_code(it.1));
        let made = made.into_iter();
        all.extend(made.take(MADE).map(|it| Hit::Made(it.1.id)));
        let mut called: Vec<_> =
            desk.projects().into_iter().filter(|it| !it.away && fits(words::folder(it.name))).collect();
        // The one that is called just that, and the newest.
        called.reverse();
        called.sort_by_key(|it| words::folder(it.name).to_lowercase() != words);
        all.extend(called.into_iter().take(PROJECTS).map(|it| Hit::Begin(it.id)));
    }
    all.extend(desk.can_do(words).into_iter().map(Hit::Do));
    let wants = words.strip_prefix("connect ").unwrap_or(words).trim();
    if wants.chars().count() >= SERVICE_LETTERS {
        all.extend(connect::by_name(&nova.desk, wants).into_iter().take(SERVICES).map(Hit::Connect));
    }
    all.extend(said.into_iter().map(|hit| Hit::Thing(hit.thing, hit.item)));
    all.extend(desk.nova().map(|_| Hit::Nova));
    all
}

fn is_page(nova: &Nova, id: ThingId) -> bool {
    nova.desk.thing(id).is_some_and(|t| matches!(t.kind, Kind::Page { .. }))
}

/// What it is, in one word.
fn kind(nova: &Nova, hit: &Hit) -> &'static str {
    match hit {
        Hit::Thing(id, _) if !is_page(nova, *id) => "Session",
        Hit::Thing(..) | Hit::Visited(..) => "Page",
        Hit::Made(_) => "Made",
        Hit::Begin(_) => "Project",
        Hit::Connect(_) => "Service",
        Hit::Do(_) => "Command",
        Hit::Nova => "",
    }
}

fn key(hit: &Hit) -> String {
    match hit {
        Hit::Thing(id, _) => id.to_string(),
        Hit::Begin(id) => id.to_string(),
        Hit::Visited(address, _) => address.clone(),
        Hit::Made(id) => format!("{id:?}"),
        Hit::Do(it) => it.name.clone(),
        Hit::Connect(it) => it.key.into(),
        Hit::Nova => "nova".into(),
    }
}

/// Over the first of each group.
fn head(nova: &Nova, all: &[Hit], i: usize, last: bool) -> Option<&'static str> {
    // Below what can be done stands where the words were only said.
    let does = |hit: &Hit| matches!(hit, Hit::Begin(_) | Hit::Do(_) | Hit::Connect(_));
    let group = |i: usize| match &all[i] {
        Hit::Thing(..) if last => "Last used",
        Hit::Thing(..) if all[..i].iter().any(does) => "Said in",
        Hit::Thing(id, _) if !is_page(nova, *id) => "Sessions",
        Hit::Thing(..) | Hit::Visited(..) => "Pages",
        Hit::Made(_) => "Made",
        Hit::Nova => "",
        _ => "Do",
    };
    let name = group(i);
    (!name.is_empty() && i.checked_sub(1).map(group) != Some(name)).then_some(name)
}

fn go(nova: &mut Nova, hit: Hit) {
    if let Some(given) = nova.see::<Typed>().gives.clone() {
        if let Hit::Thing(id, _) = hit {
            nova.shut();
            gives::by_keys(nova, &given, To::Line(id));
        }
        return;
    }
    let words = nova.see::<Typed>().typed.clone();
    if hit == Hit::Nova && (words.is_empty() || nova.desk.nova().is_none()) {
        return;
    }
    nova.shut();
    match hit {
        Hit::Thing(id, _) if nova.desk.nova() == Some(id) => return reach::show(nova),
        Hit::Thing(id, item) => nova.act(|d| d.go_to(id, item)),
        Hit::Begin(id) => return begin_in(nova, id),
        Hit::Visited(address, name) => nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: address, profile: Profile::Mine }, &name);
        }),
        Hit::Made(id) => library::opens_made(nova, id),
        Hit::Do(it) => match it.does {
            Doable::Run(nova_desk::Command::Control) => control::front(nova),
            Doable::Run(nova_desk::Command::Inbox) => return control::beside::come(nova),
            Doable::Run(command) => nova.act(|d| d.run(command)),
            Doable::CloseAll => nova.act(Desk::close_all),
            Doable::Terminal => {
                let new = nova.act(|d| d.new_tab(Strip::Agent));
                terminal::start(nova, new, None);
            }
            Doable::New(plug) => {
                let new = nova.act(|d| d.new_tab(Strip::Agent));
                plugs::begin(nova, new, plug);
            }
            Doable::Take(key, at) => nova.act(|d| d.take_choice(key, at)),
            Doable::Set(key) => return control::to_setting(nova, key),
            Doable::Go(to) => return control::to(nova, to),
            Doable::Broke => return crate::broke::tell(nova),
            Doable::Weighs => return crate::weighs::show(nova),
            Doable::Updates => return crate::setup::to_line(nova),
            Doable::Import => return crate::left::bring::open_alone(nova),
        },
        Hit::Connect(it) => return connect::go(nova, it),
        Hit::Nova => {
            // Behind what stands there already. Nothing is sent.
            reach::show(nova);
            if let Some(id) = nova.desk.nova() {
                let was = nova.desk.paper(id).text;
                let apart = if was.is_empty() || was.ends_with(char::is_whitespace) { "" } else { " " };
                let all = format!("{was}{apart}{words}");
                nova.act(|d| d.typed(id, &all));
                nova.focus_on(box_id(id), Some(usize::MAX));
            }
        }
    }
    nova.focus_box();
}

/// These words, and what was looked for stands out in them.
fn marked(doc: &mut Document, at: NodeId, all: &str, words: &str) -> NodeId {
    let mut places: Vec<_> = words.split_whitespace().filter_map(|word| place(all, word)).collect();
    places.sort_unstable();
    places.dedup_by(|next, last| next.0 < last.1);
    let mut parts = vec![];
    let mut from = 0;
    for (start, end) in places {
        parts.extend([(false, &all[from..start]), (true, &all[start..end])]);
        from = end;
    }
    parts.push((false, &all[from..]));
    ui!(retain doc, at =>
        <span>
            for (i, (lit, part)) in parts.iter().enumerate(), key = i { <span class:has={*lit}>{*part}</span> }
        </span>
    )
}

type Says<'a> = Cow<'a, str>;

/// What stands in its line: its picture, how it stands, its name, what is behind that, and its end.
/// `alike`: another one there has the same name.
fn says<'a>(
    nova: &'a Nova,
    hit: &'a Hit,
    words: &'a str,
    alike: bool,
) -> Option<(Icon, Sign, Says<'a>, Says<'a>, End<'a>)> {
    let none = Says::default;
    Some(match hit {
        &Hit::Thing(id, item) => {
            let it = nova.desk.entry(id)?;
            // The words around the match, when it is somewhere in the session, and its project when that has them.
            let around = nova.desk.hits().find(|h| h.thing == id && h.item == item).map(|h| h.around.into());
            let whose = if alike { pages::whose(nova, id).map(Says::from) } else { None };
            let end = End::of(&it);
            (marks::of(nova, Some(id)), it.sign, it.name.into(), whose.or(around).unwrap_or(it.line.into()), end)
        }
        &Hit::Begin(id) => {
            let it = nova.desk.project(id)?;
            let on = it.computer.filter(|name| nova.desk.computer_at(HERE).is_none_or(|here| here.name != *name));
            let on = on.map(|name| format!("on {name}")).unwrap_or_default();
            let says = format!("New session in {}", words::folder(it.name));
            (Icon::Folder, Sign::None, says.into(), none(), End::says(on))
        }
        Hit::Visited(address, name) => {
            (Icon::Globe, Sign::None, name.as_str().into(), pages::bare(address).into(), End::says(""))
        }
        &Hit::Made(id) => {
            let (_, it) = nova.desk.library_with_code().into_iter().find(|it| it.1.id == id)?;
            let (name, kind) = library::name(it);
            (Icon::FileText, Sign::None, name.into(), it.from.as_str().into(), End::says(kind))
        }
        Hit::Do(it) => {
            let end = if it.is_key { End::says(crate::keys::here(&it.end)) } else { End::says(it.end.as_str()) };
            (Icon::ArrowRight, Sign::None, it.name.as_str().into(), none(), end)
        }
        Hit::Connect(it) => {
            (connect::mark(it), Sign::None, format!("Connect {}", it.name).into(), none(), End::says(it.what))
        }
        Hit::Nova => {
            (Icon::MessageSquare, Sign::None, nova.see::<Typed>().typed.as_str().into(), none(), End::says("Tab"))
        }
    })
}

const ASKS: &str = "Ask Nova ";

/// Its line as it is read aloud, and what stands at the end of that.
fn heard<'a>(nova: &'a Nova, hit: &'a Hit, words: &'a str, alike: bool) -> (String, End<'a>) {
    let Some((_, sign, name, more, end)) = says(nova, hit, words, alike) else { return (String::new(), End::says("")) };
    let first = if *hit == Hit::Nova { ASKS } else { "" };
    let stands = if matches!(sign, Sign::None | Sign::Seen | Sign::Limit) { end } else { End::says(words::sign(sign)) };
    (marks::listed(&[&format!("{first}{name}"), &more]), stands)
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, hit: &Hit, words: &str, lit: bool, alike: bool) -> NodeId {
    let Some((icon, sign, name, more, end)) = says(nova, hit, words, alike) else { return at };
    // Whoever connects one is led there by its name.
    let id = if let Hit::Connect(it) = hit { Some(format!("find-{}", it.key)) } else { None };
    let heard = heard(nova, hit, words, alike);
    let site = match hit {
        Hit::Thing(id, _) if matches!(sign, Sign::None | Sign::Seen) => pages::icon(nova, Some(*id)),
        Hit::Visited(address, _) => pages::known_icon(nova, address),
        _ => None,
    };
    let (to, mut button) = (hit.clone(), NodeId::default());
    let node = ui!(retain doc, at =>
        <button ref={&mut button} id={id} class="hit" class:on={lit} role="option" aria-selected={lit.to_string()} tabindex="-1" on:click={opens(move |n| go(n, to.clone()))}>
            if *hit == Hit::Nova { <span class="mark">{|doc: &mut Document, at| signs::nova(doc, at, nova, 16)}</span> }
            else if let Some(site) = site { {|doc: &mut Document, at| pages::site(doc, at, site)} }
            else { {|doc: &mut Document, at| marks::draw(doc, at, sign, icon)} }
            <span class="says">
                if *hit == Hit::Nova { <span class="fades more">{ASKS}<span class="name">{&*name}</span></span> }
                else { <span class="fades name">{|doc: &mut Document, at| marked(doc, at, &name, words)}</span> }
                if !more.is_empty() { <span class="fades more">{|doc: &mut Document, at| marked(doc, at, &more, words)}</span> }
            </span>
            <span class="end digits">{|doc: &mut Document, at| end.clone().draw(doc, at)}</span>
        </button>
    );
    let (before, stands) = heard;
    stands.names(doc, button, before);
    node
}
