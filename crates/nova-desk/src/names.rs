//! What stands behind `@` and `/` in the box. `@` names something that the agent is to read, `/` does something: a skill,
//! what the agent's own program knows, or what Nova's own tool does with this window. One list for both, narrowed by the
//! letters behind the sign.

use crate::{Asked, Command, Desk, Show, Strip, Tab, View, services};
use nova_model::{
    Along, Get, Kind, Letter, Ms, Rights, Slash, Thing, ThingId, WorkspaceId,
    does::{self, ALONE, AS_YOU, READS, TOOL},
    files::{self, Files, fits},
    plugs,
    rooms::{Called, is_drive},
    servers::Works,
    tools::{COMPUTER, Deed, DoHere, NAMED, Place, ROUTINE},
};
use std::{cell::LazyCell, cmp::Reverse, collections::HashSet, ops::Range, sync::Arc};
use uuid::Uuid;

/// No more rows than this at once behind `@`, and behind `/`, where one looks what there is.
const ROWS: [usize; 2] = [8, 60];
/// What Nova can do does not count for that: with it there are as many sessions and files as without it.
const OURS: [&str; 2] = ["Tool", "Connected"];
/// What was used last stands first. So many are kept.
const USED: usize = 40;
/// Behind a sign alone so many of them stand before all else.
const AGAIN: usize = 3;
/// The name of another program's window can be a whole sentence.
const TITLE: usize = 40;
/// The files are asked for again after so long, and what a program does behind `/` after that.
pub(crate) const OLD: [Ms; 2] = [60_000, 600_000];
/// Who said nothing is asked again after this.
pub(crate) const SOON: Ms = 5_000;

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// Whose it is, or what it is.
    pub group: String,
    pub name: String,
    /// Where it is, or what it does.
    pub about: String,
    /// When something came there last, which stands behind that.
    pub touched: Option<Ms>,
    /// What stands in the box for it.
    pub writes: String,
    pub is: Offered,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Offered {
    /// It goes with the message: a path, or `NAMED` and its id.
    Named(String),
    /// Words can follow.
    Word,
    /// It is done at once.
    Done,
    /// The new session begins on this computer.
    Sits(usize),
    /// Somebody or something of a room: see `Desk::chooses`.
    Calls(Called),
    /// It opens the list of agents.
    AddAgent,
    /// It stands there with its reason, and cannot be taken.
    Unavailable,
}

/// What Nova does when a message is only that. The window does it.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Here(DoHere),
    Run(Command),
    Go(View),
    /// The list of models, over the box.
    Models,
    /// It says nothing without words behind it.
    Words,
    Shorten,
    Fork,
    /// It cannot be, and this is why.
    NoFork(&'static str),
    /// The plate in Nova's box, with these words behind it.
    Routine(String),
}

enum Act {
    Deed(Deed),
    /// The same, and words follow.
    With(Deed),
    Place(Place),
    /// With words it is `Deed::Model`.
    Model,
    New,
    Plan,
    Changes,
    Shorten,
    Fork,
    /// It is a message, and the engine knows it by its first word.
    Goal,
    Routine,
}

/// By the names that Nova's own tool has for them.
const ACTS: [(&str, &str, Act); 20] = [
    ("new", "Open a new session", Act::New),
    ("plan", "Open this session's plan", Act::Plan),
    ("goal", "Keep working until a check passes", Act::Goal),
    ("changes", "See changed files", Act::Changes),
    ("compact", "Compact memory", Act::Shorten),
    ("model", "Choose a model", Act::Model),
    ("effort", "Choose the effort level", Act::Model),
    ("fork", "Continue from here in a new session", Act::Fork),
    ("settle", "Settle this session", Act::Deed(Deed::Settle)),
    ("rename", "Rename this session", Act::With(Deed::Rename)),
    ("pin", "Pin this session", Act::Deed(Deed::Pin)),
    ("beside", "Open another pane on the right", Act::Deed(Deed::Beside)),
    ("stop", "Stop the agent", Act::Deed(Deed::Stop)),
    ("inbox", "Open your Inbox", Act::Place(Place::Inbox)),
    ("usage", "See your plan usage", Act::Place(Place::Usage)),
    ("settings", "Open Settings", Act::Place(Place::Settings)),
    ("connections", "Open Connections", Act::Place(Place::Connections)),
    ("routine", "Create a routine", Act::Routine),
    ("routines", "Open your routines", Act::Place(Place::Routines)),
    ("memory", "Open Memory", Act::Place(Place::Memory)),
];

/// The sign before the caret that a word begins with, where it stands, and what is written behind it. A second `/` makes it
/// a path, and in an address the sign is in the middle of a word.
pub fn sign(before: &str) -> Option<(usize, char, &str)> {
    let from = before.rfind('\n').map_or(0, |at| at + 1);
    let begins =
        |at: usize| before[from..at].chars().next_back().is_none_or(|c| c.is_whitespace() || "([{\"'".contains(c));
    let (at, sign) = before
        .char_indices()
        .rev()
        .take_while(|(at, _)| *at >= from)
        .find(|(at, c)| "@/".contains(*c) && begins(*at))?;
    let words = &before[at + 1..];
    let path = sign == '/' && words.contains(|c: char| c.is_whitespace() || "/\\".contains(c));
    (!path && !words.starts_with(char::is_whitespace)).then_some((at, sign, words))
}

/// Something that Nova can do, as a row.
fn tool(group: &str, what: String, about: &str, plain: &str) -> Option<(usize, Offer)> {
    let name = does::chosen(&what)?.2.to_owned();
    let writes = format!("@{name}");
    Some((
        fits(&name, plain)?,
        Offer { group: group.into(), name, about: about.into(), touched: None, writes, is: Offered::Named(what) },
    ))
}

/// Where a word is over.
fn ends(rest: &str) -> bool {
    let mut next = rest.chars();
    let c = next.next().unwrap_or(' ');
    !(c.is_alphanumeric() || "_-/\\".contains(c)) && !(c == '.' && next.next().is_some_and(char::is_alphanumeric))
}

/// Behind a space one mostly writes on. It counts only where it stands in the name itself. `low`: in small letters.
fn has(name: &str, low: &str) -> bool {
    !low.contains(' ') || name.to_lowercase().contains(low)
}

impl Desk {
    /// The list for a box with these words before its caret, and where the sign stands. Nothing when nothing fits.
    pub fn offers(&self, thing: ThingId, before: &str) -> Option<(usize, Vec<Offer>)> {
        let (at, sign, typed) = sign(before)?;
        // In a room the sign calls people. What is named already is not looked for again.
        if let Some(room) = self.company(thing) {
            let all = self.room_names(room, typed, false);
            return (sign == '@' && !all.is_empty()).then_some((at, all));
        }
        let room = self.hosts.get(self.host_for(thing)).is_none_or(crate::Host::room);
        if room || self.named(thing, before).iter().any(|it| it.0.start == at) {
            return None;
        }
        let (plain, low) = (files::words(typed).0, typed.to_lowercase());
        let mut groups =
            if sign == '@' { self.to_name(thing, &plain, &low) } else { self.to_do(thing, &plain, at == 0) };
        if sign == '@'
            && let Some(id) = self.project_of(thing)
            && let Some(Ok(list)) = self.skills(id)
        {
            groups.push(
                list.iter()
                    .filter_map(|s| {
                        if !matches!(&s.id, nova_model::SkillId::Home(path) if path.starts_with("plugins/"))
                            || !self.skill_on(id, &s.id)
                        {
                            return None;
                        }
                        Some((
                            fits(&s.name, &plain)?,
                            Offer {
                                group: "Skill".into(),
                                name: s.name.clone(),
                                about: s.description.clone(),
                                touched: None,
                                writes: format!("@{}", s.name),
                                is: Offered::Word,
                            },
                        ))
                    })
                    .collect(),
            );
        }
        for group in &mut groups {
            group.retain(|(_, it)| has(&it.name, &low));
            group.sort_by_key(|(far, it)| {
                (*far, self.taste.named.iter().position(|used| *used == it.writes).unwrap_or(USED))
            });
        }
        groups.retain(|group| !group.is_empty());
        // Behind `@` they stand in their own order, those first that begin with these letters.
        // Who writes the whole name of what Nova can do means that, whatever else begins so.
        let whole = |it: &Offer| OURS.contains(&&*it.group) && it.name.to_lowercase() == low;
        groups.sort_by_key(|group| {
            let (far, it) = &group[0];
            if sign == '@' { (!whole(it), (*far).min(1)) } else { (true, *far) }
        });
        let counts = |group: &Vec<(usize, Offer)>| !OURS.contains(&&*group[0].1.group);
        while groups.iter().filter(|it| counts(it)).map(Vec::len).sum::<usize>() > ROWS[usize::from(sign == '/')] {
            groups.iter_mut().rev().filter(|it| counts(it)).max_by_key(|group| group.len()).map(Vec::pop);
            groups.retain(|group| !group.is_empty());
        }
        let mut all: Vec<_> = groups.into_iter().flatten().map(|(_, it)| it).collect();
        if sign == '@' && typed.is_empty() {
            let last: Vec<_> = self.taste.named.iter().filter(|it| it.starts_with('@')).take(AGAIN).collect();
            all.sort_by_key(|it| last.iter().position(|used| **used == it.writes).unwrap_or(AGAIN));
        }
        (!all.is_empty()).then_some((at, all))
    }

    /// Nova, sessions, files and folders, what Nova can do, projects and what is open, all on the computer of its agent,
    /// because only there it can read them. Then the other computers.
    fn to_name(&self, thing: ThingId, plain: &str, low: &str) -> Vec<Vec<(usize, Offer)>> {
        let h = self.host_for(thing);
        let offer = |far, group: &str, name: &str, about: &str, called: &str, what| {
            let (group, name, about) = (group.into(), name.into(), about.into());
            (far, Offer { group, name, about, touched: None, writes: format!("@{called}"), is: Offered::Named(what) })
        };
        let files = self.files(thing);
        let one = |(far, path)| {
            let name = files::names(path).next()?;
            let folder = path.strip_suffix(name)?.trim_end_matches('/');
            Some(offer(far, "File", name, folder, files.called(path), format!("{}/{path}", files.folder)))
        };
        let mut found: Vec<_> = files.find(plain, ROWS[0]).into_iter().filter_map(one).collect();
        let mut folders = HashSet::new();
        for path in files.paths.iter().filter(|_| !plain.is_empty()) {
            let up = path.rmatch_indices('/').map(|(at, _)| &path[..at]);
            // Who knows the folder knows those over it.
            up.take_while(|it| folders.insert(*it)).for_each(drop);
        }
        let mut folders: Vec<_> = folders.into_iter().collect();
        folders.sort_unstable();
        found.extend(folders.into_iter().filter_map(|path| {
            let name = files::names(path).next()?;
            let far = fits(name, plain).or_else(|| Some(fits(path, plain)? + 1))?;
            Some(offer(
                far,
                "Folder",
                name,
                path.strip_suffix(name)?.trim_end_matches('/'),
                path,
                format!("{}/{path}", files.folder),
            ))
        }));
        let far = |it: &Thing| fits(&it.name, plain).filter(|_| it.id != thing && self.host_of(it.id.0) == Some(h));
        let of = |group, far, it: &Thing| {
            #[cfg(test)]
            tests::MADE.set(tests::MADE.get() + 1);
            let (id, it) = (it.id, self.entry(it.id)?);
            let (about, touched) = if group == "Open" { (&*it.line, None) } else { (it.project, Some(it.touched)) };
            Some(match it.kind.file() {
                Some(path) => offer(far, group, it.name, &path, files::names(&path).next()?, path.clone()),
                None => {
                    let (far, offer) = offer(far, group, it.name, about, it.name, format!("{NAMED}{id}"));
                    (far, Offer { touched, ..offer })
                }
            })
        };
        let tabs: HashSet<_> = self.places.tabs.iter().flat_map(Tab::views).filter_map(View::thing).collect();
        let tool = |kind: &Kind| matches!(kind, Kind::Terminal { .. } | Kind::Page { .. });
        let mut open: Vec<_> = tabs.iter().filter_map(|id| self.thing(*id)).filter(|it| tool(&it.kind)).collect();
        open.sort_unstable_by_key(|it| (Reverse(it.touched), it.id));
        // No more than the list has room for, in the order that `offers` gives them: a row costs more than a look at a name.
        let is = |it: &&Thing| it.is_thread() && !self.unlisted(it.id) && has(&it.name, low);
        let ranked = self.things().filter(is).filter_map(|it| {
            let far = far(it)?;
            let used = self.taste.named.iter().position(|used| used.strip_prefix('@') == Some(&it.name));
            Some((far, used.unwrap_or(USED), Reverse(it.touched), it.id))
        });
        let mut sessions: Vec<_> = ranked.collect();
        sessions.sort_unstable();
        sessions.truncate(ROWS[0]);
        let projects = self.projects().into_iter().filter(|it| self.host_of(it.id.0) == Some(h));
        let projects = projects.filter_map(|it| {
            let folder = it.folder?;
            Some(offer(fits(it.name, plain)?, "Project", it.name, folder, it.name, folder.into()))
        });
        let nova = self.hosts[h].nova.filter(|it| *it != thing).and_then(|it| self.thing(it)).and_then(|it| {
            Some(offer(fits(&it.name, plain)?, "Nova", &it.name, "Ask here", &it.name, format!("{NAMED}{}", it.id)))
        });
        let new = self.thing(thing).is_none();
        let computers =
            (0..self.hosts.len()).filter(|at| *at != h && self.hosts[*at].road.is_some() && !self.hosts[*at].room());
        let computers = computers.filter_map(|at| {
            let name = &self.hosts[at].called;
            let far = fits(name, plain)?;
            let about = if new { "Start there" } else { "Sessions there" };
            let (_, mut it) = offer(
                far,
                "Computer",
                name,
                about,
                name,
                format!("{COMPUTER}{}/{}", name.replace('/', " "), self.runs_on(at)),
            );
            if new {
                it.is = Offered::Sits(at);
            }
            Some((far, it))
        });
        vec![
            nova.into_iter().collect(),
            sessions.into_iter().filter_map(|(far, .., id)| of("Session", far, self.thing(id)?)).collect(),
            found,
            self.tools(thing, plain),
            self.connectors(thing, plain),
            projects.collect(),
            open.into_iter().filter_map(|it| of("Open", far(it)?, it)).collect(),
            computers.collect(),
        ]
    }

    /// Whom the host takes its agent for: see `does::NOT_FOR`. Nothing where it has none of Nova's tools.
    fn stands_as(&self, thing: ThingId) -> Option<Vec<&'static str>> {
        let host = self.hosts.get(self.host_for(thing)).filter(|it| !it.room())?;
        // With others at the table it only works in its folder, and a helper within a program has the tools of that alone.
        if self.company(thing).is_some() || self.thing(thing).is_some_and(|it| it.inside) {
            return None;
        }
        let from = |it: &&Thing| self.thing(it.from?);
        let routine = std::iter::successors(self.thing(thing), from).take(8).find_map(|it| it.routine);
        let as_you = routine.and_then(|id| self.routine(id)).is_some_and(|it| it.as_you);
        let alone = if as_you { AS_YOU } else { ALONE };
        let has = [(routine.is_some(), alone), (self.rights_of(thing) == Some(Rights::Reads), READS)];
        Some(has.into_iter().filter(|it| it.0).map(|it| it.1).collect())
    }

    /// What its agent can do with Nova, and the windows that are lent to it.
    fn tools(&self, thing: ThingId, plain: &str) -> Vec<(usize, Offer)> {
        let Some(who) = self.stands_as(thing) else { return vec![] };
        let may = |tool: &str| !does::refused(&who, tool);
        let lent = self.lent.iter().filter(|it| it.to == thing && may("borrow")).map(|it| {
            let name: String = it.name.chars().take(TITLE).collect();
            (does::one(does::WINDOW, &it.id.0.to_string(), name.trim()), "Shared with this session")
        });
        let own = does::ALL.iter().filter(|it| it.is_for(&who)).map(|it| (format!("{TOOL}{}", it.key), it.about));
        lent.chain(own).filter_map(|(what, about)| tool(OURS[0], what, about, plain)).collect()
    }

    /// The services that its agent may use where it works.
    fn connectors(&self, thing: ThingId, plain: &str) -> Vec<(usize, Offer)> {
        let (Some(who), Some(space)) = (self.stands_as(thing), self.does_in(thing)) else { return vec![] };
        let h = self.host_for(thing);
        let all = self.servers().into_iter().filter(|it| {
            !does::refused(&who, "use_tool")
                && self.host_of(it.id.0) == Some(h)
                && it.serves(space)
                && it.works == Works::Yes
                && it.usable() > 0
        });
        all.filter_map(|it| {
            let (name, about) = services::known(it).map_or((&*it.name, ""), |it| (it.name, it.what));
            tool(OURS[1], does::one(does::CONNECTOR, &it.name, name), about, plain)
        })
        .collect()
    }

    /// The same without letters, for the menu of the box: not the windows, which it has already.
    pub fn ours_for(&self, thing: ThingId) -> Vec<Offer> {
        let all = self.tools(thing, "").into_iter().map(|it| it.1);
        all.filter(
            |it| matches!(&it.is, Offered::Named(what) if does::ALL.iter().any(|it| what[TOOL.len()..] == *it.key)),
        )
        .collect()
    }

    /// The sessions of a computer, what works there first, each in a line.
    fn runs_on(&self, at: usize) -> String {
        let mut all: Vec<_> = self
            .things()
            .filter(|it| it.is_thread() && !it.settled && !self.unlisted(it.id) && self.host_of(it.id.0) == Some(at))
            .collect();
        all.sort_by_key(|it| (!it.busy(), Reverse(it.touched), it.id));
        let line = |it: &&Thing| Some(format!("{}: {}", it.name, self.entry(it.id)?.line));
        let all: Vec<_> = all.iter().take(20).filter_map(line).collect();
        if all.is_empty() { "No sessions.".into() } else { all.join("\n") }
    }

    /// Skills, what the program of its agent does, and what Nova does. Each name once: a skill before what a program says of
    /// the same one, and Nova before all, because its word is the same for every agent.
    fn to_do(&self, thing: ThingId, plain: &str, first: bool) -> Vec<Vec<(usize, Offer)>> {
        let offer = |group: &str, writes: String, about: &str, is| {
            let name = writes[1..].to_owned();
            fits(&name, plain)
                .map(|far| (far, Offer { group: group.into(), name, about: about.into(), touched: None, writes, is }))
        };
        let one = |(name, about, does): &(&str, &str, Act)| {
            offer(
                "Nova",
                format!("/{name}"),
                about,
                if matches!(does, Act::With(_) | Act::Goal) { Offered::Word } else { Offered::Done },
            )
        };
        let mut nova: Vec<_> = ACTS.iter().filter(|it| first && self.can(thing, &it.2)).filter_map(one).collect();
        let skills = self.project_of(thing).and_then(|id| Some((id, self.skills(id)?.ok()?)));
        let skills = skills.into_iter().flat_map(|(id, all)| all.iter().filter(move |it| self.skill_on(id, &it.id)));
        let mut own: Vec<_> =
            skills.filter_map(|it| offer("Skill", format!("/{}", it.name), &it.description, Offered::Word)).collect();
        let (agent, slashes) = self.slashes(thing).unwrap_or_default();
        // A command counts only where the message begins. What Codex wants with its own sign counts anywhere.
        let slashes = slashes.iter().filter(|it| (first || !it.writes.starts_with('/')) && it.writes.len() > 1);
        let mut theirs: Vec<_> = slashes
            .filter(|it| it.writes != "/compact" || !self.is_nova(thing))
            .filter_map(|it| offer(agent, it.writes.clone(), &it.about, Offered::Word))
            .collect();
        let mut seen = HashSet::new();
        [&mut nova, &mut own, &mut theirs]
            .into_iter()
            .for_each(|group| group.retain(|(_, it)| seen.insert(it.name.clone())));
        vec![own, theirs, nova]
    }

    /// Whether Nova could do that here now.
    fn can(&self, thing: ThingId, does: &Act) -> bool {
        let row = self.thing(thing).filter(|_| !self.is_nova(thing));
        match does {
            Act::Deed(Deed::Stop) => self.paper(thing).works,
            Act::Shorten => self.can_shorten(thing),
            Act::Fork => self.can_fork(thing),
            Act::Goal => !self.is_nova(thing),
            Act::Routine => self.is_nova(thing) && self.works_alone(),
            Act::Model | Act::New | Act::Place(_) | Act::Deed(Deed::Beside) => true,
            Act::Deed(Deed::Pin) => row.is_some_and(|it| !it.pinned),
            _ => row.is_some(),
        }
    }

    /// What this message tells Nova to do, when it is that and nothing else. Behind what takes no words there are none.
    pub fn act_of(&self, thing: ThingId, text: &str) -> Option<Wish> {
        let (name, rest) =
            text.trim().strip_prefix('/').map(|it| it.split_once(char::is_whitespace).unwrap_or((it, "")))?;
        let (.., does) = ACTS.iter().find(|it| it.0 == name)?;
        if !self.can(thing, does) {
            let why = || self.why_no_fork(thing).map(Wish::NoFork);
            return if matches!(does, Act::Fork) && rest.trim().is_empty() { why() } else { None };
        }
        let to = Some(rest.trim().to_owned()).filter(|it| !it.is_empty());
        let here = |deed, place: Option<Place>| {
            // Beside nothing: an empty half.
            let what = (place.is_none() && deed != Deed::Beside).then_some(thing);
            Wish::Here(DoHere { id: Uuid::nil(), deed, place, what, on: None, to: to.clone() })
        };
        Some(match does {
            Act::With(_) | Act::Goal if to.is_none() => Wish::Words,
            Act::With(deed) => here(*deed, None),
            Act::Model if to.is_some() => here(Deed::Model, None),
            Act::Model => Wish::Models,
            Act::Routine => Wish::Routine(to.clone().unwrap_or_default()),
            _ if to.is_some() => return None,
            Act::Deed(deed) => here(*deed, None),
            Act::Place(place) => here(Deed::Show, Some(*place)),
            Act::New => Wish::Run(Command::New(Strip::Agent)),
            Act::Plan => Wish::Go(View::Plan(thing)),
            Act::Changes => Wish::Go(View::Changes(thing)),
            Act::Shorten => Wish::Shorten,
            Act::Fork => Wish::Fork,
            Act::Goal => return None,
        })
    }

    /// It was taken from the list.
    pub fn takes(&mut self, thing: ThingId, it: &Offer) {
        let used = &mut self.taste.named;
        used.retain(|one| *one != it.writes);
        used.insert(0, it.writes.clone());
        used.truncate(USED);
        match &it.is {
            Offered::Named(what) => self.slip(thing).named.push(what.clone()),
            Offered::Sits(at) => self.choose_computer(thing, *at),
            _ => {}
        }
        self.stale = true;
    }

    /// One of them stands in the box in the place of all from there on. Where the letters are not the window's own.
    pub fn puts(&mut self, thing: ThingId, from: usize, it: &Offer) {
        let mut text = self.paper(thing).text.get(..from).unwrap_or_default().to_owned();
        self.takes(thing, it);
        if matches!(it.is, Offered::Named(_) | Offered::Word) {
            let begins = |c: char| c.is_whitespace() || "([{\"'".contains(c);
            let gap = if text.is_empty() || text.ends_with(begins) { "" } else { " " };
            text += &format!("{gap}{} ", it.writes);
        }
        self.typed(thing, &text);
        self.show(Show::Box(thing));
    }

    /// Whether the agent of `thing` works where `it` lies.
    pub fn on_one_computer(&self, it: ThingId, thing: ThingId) -> bool {
        let Some(h) = self.host_of(it.0) else { return false };
        // A helper that an engine here holds can work on another computer, and that is where its files are.
        let place = |it: ThingId, h: usize| {
            let on = self.thing(it).and_then(|it| it.on.as_ref()).map(|on| on.host.id);
            on.or_else(|| self.hosts.get(h)?.id)
        };
        let there = self.host_for(thing);
        let (a, b) = (place(it, h), place(thing, there));
        if a.is_some() || b.is_some() { a == b } else { h == there }
    }

    /// Where a new session can read `it`: the chosen project, or a project on its computer. Keep the computer even
    /// when it has no projects yet. The project of the one in front comes first, then its own.
    pub fn place_to_give(&self, it: ThingId, project: Option<WorkspaceId>) -> (usize, Option<WorkspaceId>) {
        let source = self.host_of(it.0).filter(|h| !self.hosts[*h].room());
        let usual = || {
            let h = source?;
            let mut all = [self.front().thing(), Some(it)].into_iter().flatten().filter_map(|it| self.project_of(it));
            all.find(|it| self.host_of(it.0) == Some(h)).or_else(|| self.usual_space(h))
        };
        let project = project.or_else(usual);
        let h = project.and_then(|it| self.host_of(it.0)).or(source).unwrap_or_else(|| self.home());
        (h, project)
    }

    /// Begin where `place_to_give` said before the new tab was there. A first project waits for the first message.
    pub fn begins_at(&mut self, new: ThingId, (h, project): (usize, Option<WorkspaceId>)) {
        match project {
            Some(project) => self.choose_project(new, project),
            None => {
                self.slip(new).h = h;
                self.soon(new);
                self.show(crate::Show::Box(new));
            }
        }
    }

    /// Whether that session begins where `it` is.
    pub fn begins_beside(&self, it: ThingId, project: Option<WorkspaceId>) -> bool {
        self.host_of(it.0) == Some(self.place_to_give(it, project).0)
    }

    /// This session, page, terminal or file as a chip for this box, where the agent of it can read it.
    pub fn chip_of(&self, thing: ThingId, it: ThingId) -> Option<String> {
        let row = self.thing(it).filter(|_| it != thing && self.host_of(it.0) == Some(self.host_for(thing)))?;
        Some(row.kind.file().unwrap_or_else(|| format!("{NAMED}{it}")))
    }

    /// Into the box of this talk, once. Nothing is sent.
    pub fn add_chip(&mut self, thing: ThingId, it: ThingId) {
        let Some(chip) = self.chip_of(thing, it) else { return };
        let mut files = self.paper(thing).files.to_vec();
        if !files.contains(&chip) {
            files.push(chip);
            self.attach(thing, files);
        }
    }

    /// What is typed to Nova is to be a routine, or only words again.
    pub fn plate(&mut self, on: bool) {
        let Some(nova) = self.nova() else { return };
        let mut files = self.paper(nova).files.to_vec();
        files.retain(|it| it != ROUTINE);
        if on {
            files.insert(0, ROUTINE.into());
        }
        self.attach(nova, files);
    }

    /// Where these words name something that goes with the message, and what it is.
    pub fn named(&self, thing: ThingId, text: &str) -> Vec<(Range<usize>, String)> {
        let slip = self.slips.get(&thing.0);
        self.named_in(text, slip.into_iter().flat_map(|it| it.named.iter().chain(&it.files).rev()))
    }

    /// The chips in a box: that, and each word that does something, once it is over.
    pub fn chips(&self, thing: ThingId, text: &str) -> Vec<Range<usize>> {
        let (mut all, mut at): (Vec<_>, _) = (self.named(thing, text).into_iter().map(|it| it.0).collect(), 0);
        let known =
            |first| self.to_do(thing, "", first).into_iter().flatten().map(|it| it.1.writes).collect::<Vec<_>>();
        let known = [true, false].map(|first| LazyCell::new(move || known(first)));
        for part in text.split_inclusive(char::is_whitespace) {
            let word = part.trim_end();
            if word.len() < part.len()
                && word.starts_with(['/', '$'])
                && known[usize::from(at > 0)].iter().any(|it| it == word)
            {
                all.push(at..at + word.len());
            }
            at += part.len();
        }
        all.sort_by_key(|it| it.start);
        all
    }

    /// The same for a message that was sent with these.
    pub fn named_in<'a>(
        &self,
        text: &str,
        files: impl Iterator<Item = &'a String> + Clone,
    ) -> Vec<(Range<usize>, String)> {
        let mut all: Vec<(Range<usize>, String)> = vec![];
        let any = files.clone().next().is_some();
        for (at, _) in text.match_indices('@').filter(|_| any).filter(|(at, _)| sign(&text[..=*at]).is_some()) {
            let rest = &text[at + 1..];
            let long = |what: &String| {
                let of = |name: &str| {
                    let behind = rest.strip_prefix(name)?;
                    (!name.is_empty() && ends(behind) && !is_drive(name, behind)).then_some(name.len())
                };
                if let Some((.., name)) = does::chosen(what) {
                    return of(name);
                }
                if let Some(there) = what.strip_prefix(COMPUTER) {
                    return of(there.split('/').next()?);
                }
                match what.strip_prefix(NAMED) {
                    Some(id) => of(&self.thing(ThingId(id.parse().ok()?))?.name),
                    None => {
                        let parts = what.match_indices(['/', '\\']).filter_map(|(at, _)| of(&what[at + 1..]));
                        let project = self.projects().into_iter().find(|it| it.folder == Some(what));
                        parts.chain(project.and_then(|it| of(it.name))).max()
                    }
                }
            };
            // The one that was named last, among those that are called the same.
            let best =
                files.clone().filter_map(|it| Some((long(it)?, it))).reduce(|a, b| if b.0 > a.0 { b } else { a });
            all.extend(best.map(|(long, what)| (at..at + 1 + long, what.clone())));
        }
        all
    }

    /// What a file of a message is called, or what was named with it.
    pub fn is_called(&self, what: &str) -> String {
        if let Some((.., name)) = does::chosen(what) {
            return name.into();
        }
        if let Some(it) = Along::of(what) {
            return it.says;
        }
        if let Some(it) = Letter::of(what) {
            return it.says;
        }
        if let Some(there) = what.strip_prefix(COMPUTER) {
            return there.split('/').next().unwrap_or_default().into();
        }
        let named = what.strip_prefix(NAMED).map(|id| id.parse().ok().and_then(|id| self.thing(ThingId(id))));
        named.map_or_else(|| self.file_called(what), |it| it.map_or("", |it| &it.name)).into()
    }

    /// What a file is called to a person. A drawing has the name that its tab has. In a list of what was changed it stands
    /// by its place in the project, and that has to be the only one that ends so.
    pub fn file_called<'a>(&'a self, path: &'a str) -> &'a str {
        if plugs::of(path).is_none() {
            return plugs::called(path);
        }
        let ends = |it: &str| std::path::Path::new(it).ends_with(path);
        let one = |is: &dyn Fn(&Thing) -> bool| {
            let mut open = self.things().filter(|it| is(it)).map(|it| &*it.name);
            open.next().filter(|_| open.next().is_none())
        };
        one(&|it| it.kind.file().is_some_and(|it| ends(&it)))
            .or_else(|| one(&|it| it.before.iter().any(|it| ends(it))))
            .unwrap_or(plugs::called(path))
    }

    /// Where a file of this computer lies since the person gave it another name. Nothing for one that is where it was, or
    /// when another one has its place now.
    pub fn moved(&self, by: ThingId, path: &str) -> Option<&Thing> {
        plugs::of(path)?;
        let path = files::written(path);
        let near = || self.things().filter(|it| self.host_of(it.id.0) == self.host_of(by.0));
        let there = near().any(|it| it.kind.file().is_some_and(|it| it == path));
        near().filter(|it| !there && it.before.iter().any(|it| *it == path)).max_by_key(|it| it.touched)
    }

    /// The files where its agent works, as they were when they were asked for last.
    pub(crate) fn files(&self, thing: ThingId) -> Arc<Files> {
        self.works_in(self.works_with(thing))
            .and_then(|at| self.names.get(&at))
            .map(|it| it.1.clone())
            .unwrap_or_default()
    }

    /// Nova is in no project: its files are those of the session that the person has open beside it.
    fn works_with(&self, thing: ThingId) -> ThingId {
        let near = |it: &ThingId| !self.is_nova(*it) && self.host_of(it.0) == self.host_of(thing.0);
        let open = || self.places.in_front().into_iter().filter_map(View::thing).find(near);
        if self.is_nova(thing) { open().unwrap_or(thing) } else { thing }
    }

    fn works_in(&self, thing: ThingId) -> Option<(WorkspaceId, Option<String>)> {
        Some((self.project_of(thing)?, self.thing(thing).and_then(|it| it.works.clone())))
    }

    /// The name of who answers there, and what its program does behind `/`.
    fn slashes(&self, thing: ThingId) -> Option<(&str, &[Slash])> {
        let agent = self.pick_of(thing)?.agent;
        let label = &self.agents_for(thing).iter().find(|it| it.name == agent)?.label;
        let own =
            self.does_in(thing).and_then(|at| self.slashes.get(&(at, agent.clone()))).filter(|it| !it.1.is_empty());
        // Until this folder is known, what the same program does elsewhere on that computer: nearly all of it is the same.
        let h = self.host_for(thing);
        let other = || {
            self.slashes
                .iter()
                .filter(|(of, it)| of.1 == agent && !it.1.is_empty() && self.host_of(of.0.0) == Some(h))
                .max_by_key(|it| it.1.0)
        };
        Some((label, &own.or_else(|| other().map(|it| it.1))?.1))
    }

    /// Where its program is asked what it does: Nova works somewhere too, and one without a project begins in the usual one.
    fn does_in(&self, thing: ThingId) -> Option<WorkspaceId> {
        let nova = || self.thing(thing).map(|it| it.workspace);
        self.project_of(thing).or_else(nova).or_else(|| self.usual_space(self.host_for(thing)))
    }

    /// What this message calls that nobody here knows. While its program has not said what it does, nobody can tell.
    pub fn unknown(&self, thing: ThingId, text: &str) -> Option<String> {
        let word = text.trim().strip_prefix('/')?.split_whitespace().next()?;
        let plain =
            word.starts_with(char::is_alphabetic) && word.chars().all(|c| c.is_alphanumeric() || "-_:.".contains(c));
        // Only the program of this computer was asked, and it says nothing of the one on another.
        let here = self.models_on(thing) == Some(self.host_for(thing));
        let (agent, _) = self.slashes(thing).filter(|_| plain && here && self.company(thing).is_none())?;
        let all = self.to_do(thing, "", true);
        let known = all.iter().flatten().any(|(_, it)| it.name == word);
        (!known).then(|| format!("{agent} has no /{word} command. Press Enter again to send it as text."))
    }

    /// A program needs seconds to say what it does, so each is asked once before somebody types `/`.
    pub(crate) fn ask_first_slashes(&mut self) {
        for thing in self.places.in_front().into_iter().filter_map(|it| match it {
            View::Thing(it) | View::New(it) => Some(it),
            _ => None,
        }) {
            let (h, Some(agent)) = (self.host_for(thing), self.pick_of(thing).map(|it| it.agent)) else { continue };
            let talks = self.thing(thing).is_none_or(Thing::is_thread)
                && self.agents_for(thing).iter().any(|it| it.name == agent);
            if talks
                && self.hosts[h].reach == crate::Reach::Here
                && !self.slashes.keys().any(|of| of.1 == agent && self.host_of(of.0.0) == Some(h))
            {
                self.ask_slashes(thing, false);
            }
        }
    }

    fn ask_slashes(&mut self, thing: ThingId, typed: bool) {
        let Some((space, agent)) = self.does_in(thing).zip(self.pick_of(thing).map(|it| it.agent)) else { return };
        let (Some(h), of) = (self.host_of(space.0), (space, agent.clone())) else { return };
        if !self.hosts[h].room() && self.slashes.get(&of).is_none_or(|it| self.now - it.0 >= OLD[1]) {
            self.slashes.entry(of.clone()).or_default().0 = self.now;
            self.ask(h, Asked::Slashes(thing, of, typed), Get::Slashes { workspace: space, agent, typed });
        }
    }

    /// Asks for all of that when somebody writes.
    pub(crate) fn ask_names(&mut self, thing: ThingId) {
        if self.slips.get(&thing.0).is_some_and(|it| it.text.contains('/')) {
            self.ask_slashes(thing, true);
        }
        let from = self.works_with(thing);
        let Some((at, h)) = self.works_in(from).and_then(|at| Some((at.clone(), self.host_of(at.0.0)?))) else {
            return;
        };
        if self.hosts[h].room() {
            return;
        }
        // Behind a new sign one looks for what the agent has just written.
        let says = |is: fn(&str) -> bool| self.slips.get(&thing.0).is_some_and(|it| is(&it.text));
        let begins = says(|it| it.ends_with('@'));
        let wanted = !self.unfinished || says(|it| it.contains('@'));
        if begins || wanted && self.names.get(&at).is_none_or(|it| self.now - it.0 >= OLD[0]) {
            self.names.entry(at.clone()).or_default().0 = self.now;
            self.ask(h, Asked::Names(thing, at.clone()), Get::Names { workspace: at.0, thing: from });
        }
        if !self.skills.contains_key(&at.0) {
            self.ask_skills(at.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Down, Host, HostId, PROTOCOL, Row, StartId};

    // How many rows of sessions were made for the lists.
    thread_local! { pub(super) static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    fn thread(n: u128, name: &str, touched: Ms) -> Thing {
        let id = |n| Uuid::from_u128(n);
        Thing::new(ThingId(id(100 + n)), WorkspaceId(id(9)), Kind::Thread { pick: None }, name.into(), touched)
    }

    fn knows(all: impl IntoIterator<Item = Thing>) -> Desk {
        let id = |n| Uuid::from_u128(n);
        let mut desk = Desk::open([], 1_000, [7; 16]);
        let host = Host {
            id: HostId(id(1)),
            name: "PC".into(),
            system: "linux".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        desk.link("here");
        desk.hear("here", Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        desk.hear("here", Down::Rows { rev: 1, rows: all.into_iter().map(Row::Thing).collect(), anew: true });
        desk.take();
        desk
    }

    /// Only those rows are made that can stand in the list, and they are the best: by where the letters stand in the name,
    /// then what was named last, then where something came last.
    #[test]
    fn of_many_sessions_only_the_best_are_made_into_rows() {
        let many = (0..1_000).map(|n| thread(n, &format!("Wall {n}"), 500));
        let few = [(1_000, "Wall by the sea", 700), (1_001, "Old wall", 900), (1_002, "Wall by the sea", 800)];
        let few = few.map(|(n, name, touched)| thread(n, name, touched));
        let mut desk = knows(many.chain(few));
        desk.taste.named = vec!["@Wall 77".into()];
        MADE.set(0);
        let (_, all) = desk.offers(ThingId(Uuid::from_u128(100)), "see @wall").unwrap();
        let all: Vec<_> = all.iter().map(|it| (&*it.name, it.touched)).collect();
        let first = [("Wall 77", Some(500)), ("Wall by the sea", Some(800)), ("Wall by the sea", Some(700))];
        assert_eq!(all[..3], first);
        // The first of them is the one that asks.
        assert_eq!(all[3..], ["Wall 1", "Wall 2", "Wall 3", "Wall 4", "Wall 5"].map(|it| (it, Some(500))));
        // Behind a space only those count that have it in their name so, and these are not lost behind others.
        let (_, all) = desk.offers(ThingId(Uuid::from_u128(100)), "see @old w").unwrap();
        assert_eq!(all.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["Old wall"]);
        assert!(MADE.get() <= 2 * ROWS[0], "{} rows made", MADE.get());
    }
}
