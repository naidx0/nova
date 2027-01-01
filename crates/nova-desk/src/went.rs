//! What the person gave from their Inbox to an agent, with one press and without being led away, and what they cleared there
//! that no computer keeps for them. What others wrote goes along as a quote that says so.

use crate::{
    Desk, Need, Reach, Show, Shows, Sign, View,
    came::{Id, Of},
    models,
    notice::About,
    places::Strip,
    table::State,
    words,
};
use nova_model::{
    Act, Along, DecisionId, ErrandId, FROM_INBOX, HostId, How, ItemId, Kind, Letter, Ms, Pick, ThingId, begins_large,
    brain::{AskBrain, Entry, MEETINGS, Talk},
    inert,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};
use uuid::Uuid;

/// Under this name on the disk, and so many of them.
pub(crate) const WENT: &str = "came-went";
const MANY: usize = 200;
/// Cleared, and not put off until some day.
pub const CLEARED: Ms = 253_370_764_800_000;
/// So much goes along: the last messages, and so many letters of all of it.
const LAST: usize = 8;
const MOST: usize = 12_000;
/// A meeting is one thing from its first word to its last. An hour of it has some fifty thousand letters.
const MET: usize = 80_000;
const NAME: usize = 60;
const ORDER: &str = "This came into my Inbox. See what it needs, do what you can, and tell me in a few words what is left for me. Send and publish nothing before I said yes.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Went {
    /// With this session.
    To(ThingId),
    /// It is not shown as long as it says this.
    Cleared(u64),
}

/// A session that begins together with its first words: one without them would be nothing, and its letter would say that an
/// agent has it.
#[derive(Debug)]
struct New {
    pick: Pick,
    h: usize,
    make: Act,
    of: Vec<About>,
    to: ThingId,
}

/// The whole of a talk was asked for, and goes to this session when it is there.
#[derive(Debug)]
struct Sends {
    ask: u64,
    id: Id,
    new: New,
    head: String,
    line: String,
    /// Its computer is an older one and gives only what it has.
    old: bool,
}

#[derive(Default)]
pub(crate) struct Given {
    all: Vec<(String, Went)>,
    sends: Vec<Sends>,
    /// The words of what lies in a box, by its name.
    texts: HashMap<String, Text>,
    /// How many were in its talk when they were asked for, and when the last one came.
    then: HashMap<String, (u32, Ms)>,
    /// Given in this window, and its session has not begun with it yet: since when.
    fresh: HashMap<String, Ms>,
    /// It was sent, and not all of its letters have their words yet.
    goes: Option<Goes>,
}

#[derive(Debug)]
enum Text {
    /// By this question, on this computer. An older one gives only what it has, and was asked for that.
    Asked(u64, HostId, bool),
    Here {
        head: String,
        body: String,
        cut: bool,
    },
}

#[derive(Debug)]
struct Goes {
    thing: ThingId,
    how: Option<How>,
    until: Ms,
}

/// So long a message waits for the words of a letter in it.
const WAITS: Ms = 2_000;
/// So long a session that begins with a letter can take until its computer says that it works.
const BEGINS: Ms = 10_000;

/// How much there is of a letter that lies in a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lies {
    Here,
    /// Only its newest part goes along.
    Cut,
    Comes,
    /// Its computer has it, and nothing comes from there. This says so.
    Away(String),
    Gone,
}

/// Before the name of what its session was done with. What that one does now is something else, until it is given the same
/// once more. An older Nova passes over it.
const WAS: &str = "was-";

fn key(of: About) -> String {
    match of {
        About::Talk(id) => format!("talk-{id}"),
        About::Need(Need::Asks(id)) => format!("asks-{id}"),
        About::Need(Need::Typed(id)) => format!("typed-{id}"),
        About::Need(Need::Waits(id)) => format!("waits-{id}"),
        About::Need(Need::Decision(id)) => format!("card-{id}"),
        About::Need(Need::Errand(id)) => format!("errand-{id}"),
        About::Done(id) => format!("done-{id}"),
    }
}

/// What a letter in a box is.
pub fn about_of(key: &str) -> Option<About> {
    let (what, id) = key.split_once('-')?;
    let uuid = || id.parse::<Uuid>().ok();
    Some(match what {
        "talk" => About::Talk(id.parse().ok()?),
        "asks" => About::Need(Need::Asks(ThingId(uuid()?))),
        "typed" => About::Need(Need::Typed(ThingId(uuid()?))),
        "waits" => About::Need(Need::Waits(ThingId(uuid()?))),
        "card" => About::Need(Need::Decision(DecisionId(uuid()?))),
        "errand" => About::Need(Need::Errand(ErrandId(uuid()?))),
        "done" => About::Done(ThingId(uuid()?)),
        _ => return None,
    })
}

fn plain(text: &str, most: usize) -> String {
    let text: String = text.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).take(most).collect();
    text.trim().to_owned()
}

/// As a quote: each line of it says that it is one, so nothing in it can end it.
fn quoted(head: &str, body: &str) -> String {
    let most = if body.len() > MOST { MET } else { MOST };
    let all = plain(&format!("{head}\n\n{body}"), most);
    let lines: String = all.lines().map(|it| format!("> {}\n", it.trim_end())).collect();
    format!("{FROM_INBOX}\n{}", inert(&lines))
}

fn along(it: Letter, head: &str, body: &str) -> String {
    let (from, says, tells) = (ThingId(Uuid::nil()), it.says.clone(), quoted(head, body));
    Along { from, says, tells, points: false, shapes: vec![], only: false, letter: Some(Box::new(it)) }.file()
}

/// "The lease and 2 more".
fn named(title: &str, many: usize) -> String {
    let more = if many > 1 { format!(" and {} more", many - 1) } else { String::new() };
    plain(title, NAME) + &more
}

/// So many messages of it go along, and so many letters.
fn most_of(met: bool) -> (usize, usize) {
    if met { (usize::MAX, MET) } else { (LAST, MOST) }
}

fn said(entries: &[Entry], met: bool) -> String {
    let (last, most) = most_of(met);
    let last = &entries[entries.len().saturating_sub(last)..];
    let one = |it: &Entry| format!("{}: {}", if it.mine { "Me" } else { &*it.who }, it.text.trim());
    let all: Vec<_> = last.iter().map(one).collect();
    // Of a long one the newest is what it is about.
    let mut left = most;
    let fits = |it: &&String| {
        let has = it.len() <= left;
        left = left.saturating_sub(it.len());
        has
    };
    let many = all.iter().rev().take_while(fits).count().max(1);
    all[all.len().saturating_sub(many)..].join("\n\n")
}

impl Desk {
    pub(crate) fn read_went(&mut self, bytes: &[u8]) -> bool {
        serde_json::from_slice(bytes).map(|all| self.to_agents.all = all).is_ok()
    }

    fn notes_went(&mut self, of: &[About], it: Option<&Went>) {
        let keys: Vec<_> = of.iter().map(|it| key(*it)).collect();
        self.to_agents.all.retain(|had| !keys.iter().any(|it| *it == had.0.trim_start_matches(WAS)));
        keys.iter().for_each(|key| _ = self.to_agents.fresh.remove(key));
        if let Some(it) = it {
            if matches!(it, Went::To(_)) {
                self.to_agents.fresh.extend(keys.iter().map(|key| (key.clone(), self.now)));
            }
            self.to_agents.all.extend(keys.into_iter().map(|key| (key, it.clone())));
        }
        let over = self.to_agents.all.len().saturating_sub(MANY);
        self.to_agents.all.drain(..over);
        self.keeps_went();
        self.stale = true;
    }

    fn keeps_went(&mut self) {
        let all = (!self.to_agents.all.is_empty()).then(|| self.to_agents.all.clone());
        self.keep(WENT.into(), all.as_ref(), false);
        self.show(Show::Control);
    }

    /// Notes which of them was done with what it was given. After that it can work on something else.
    pub(crate) fn notes_done_with(&mut self) {
        let mut all = std::mem::take(&mut self.to_agents.all);
        let mut changed = false;
        for (key, went) in &mut all {
            let Went::To(id) = *went else { continue };
            if key.starts_with(WAS) {
                continue;
            }
            let Some(thing) = self.thing(id) else { continue };
            let Some(sign) = self.entry(id).map(|it| it.sign) else { continue };
            if matches!(sign, Sign::Works(_) | Sign::Waits | Sign::NeedsYou) {
                self.to_agents.fresh.remove(key);
            } else if (thing.settled || matches!(sign, Sign::New | Sign::Seen | Sign::Stopped))
                && !self.to_agents.fresh.contains_key(key)
            {
                (*key, changed) = (format!("{WAS}{key}"), true);
            }
        }
        self.to_agents.all = all;
        if changed {
            self.keeps_went();
        }
    }

    /// The session that has this, as long as it is there.
    pub fn is_with(&self, of: About) -> Option<ThingId> {
        self.thing(self.went_to(of)?.0).map(|it| it.id)
    }

    /// Which session was given this, and whether it was done with it once.
    fn went_to(&self, of: About) -> Option<(ThingId, bool)> {
        let key = key(of);
        let it = self.to_agents.all.iter().find(|it| it.0.trim_start_matches(WAS) == key)?;
        if let Went::To(id) = it.1 { Some((id, it.0 != key)) } else { None }
    }

    /// An agent works on it, waits there for something that it began, or asks the person. One that was given it just now
    /// begins.
    pub(crate) fn is_at_it(&self, of: About) -> bool {
        if self.goes_to_new(of) {
            return true;
        }
        let Some((id, false)) = self.went_to(of) else { return false };
        let Some((thing, sign)) = self.thing(id).zip(self.entry(id).map(|it| it.sign)) else { return false };
        let begins = || {
            let since = self.to_agents.fresh.get(&key(of));
            let here = self.host_of(id.0).is_some_and(|h| !self.away(h));
            here && !thing.settled && since.is_some_and(|at| (0..BEGINS).contains(&(self.now - at)))
        };
        matches!(sign, Sign::Works(_) | Sign::Waits | Sign::NeedsYou) || sign == Sign::None && begins()
    }

    /// Another number when something else is with agents.
    pub(crate) fn given_turn(&self) -> (usize, usize) {
        let to = self.to_agents.all.iter().filter(|it| matches!(it.1, Went::To(_)) && !it.0.starts_with(WAS)).count();
        (to, self.to_agents.sends.len())
    }

    /// How that session stands, for the line of what it has.
    pub fn stands_with(&self, of: About) -> Option<State> {
        if self.goes_to_new(of) {
            return Some(State::WithAgent);
        }
        let sign = self.entry(self.is_with(of)?)?.sign;
        if self.went_to(of).is_some_and(|it| it.1) && sign != Sign::Stopped {
            return Some(State::AgentDone);
        }
        Some(match sign {
            Sign::Limit => State::Limit,
            Sign::NeedsYou => State::AgentAsks,
            Sign::New | Sign::Seen => State::AgentDone,
            Sign::Stopped => State::Failed,
            _ => State::WithAgent,
        })
    }

    /// A session begins with it as soon as its words are here.
    fn goes_to_new(&self, of: About) -> bool {
        self.to_agents.sends.iter().any(|it| About::Talk(it.id) == of)
    }

    /// What it says now: with other words it is there again.
    fn says_now(&self, need: Need) -> u64 {
        let mut hash = DefaultHasher::new();
        self.title_of(need).hash(&mut hash);
        if let Need::Typed(id) = need {
            self.paper(id).text.hash(&mut hash);
        }
        if let Need::Waits(id) = need {
            let held = self.thing(id).and_then(|it| it.waiting.held.as_ref());
            held.map(|it| &it.draft.text).hash(&mut hash);
        }
        hash.finish()
    }

    pub(crate) fn is_cleared(&self, need: Need) -> bool {
        let of = key(About::Need(need));
        let it = self.to_agents.all.iter().find(|it| it.0 == of);
        it.is_some_and(|it| it.1 == Went::Cleared(self.says_now(need)))
    }

    /// Off the page, or there again. No words are lost, and nobody is answered.
    pub fn clear_need(&mut self, need: Need, on: bool) {
        match need {
            Need::Asks(_) | Need::Decision(_) => self.put_need_off(need, on.then_some(CLEARED)),
            Need::Errand(_) | Need::Typed(_) | Need::Waits(_) => {
                let says = Went::Cleared(self.says_now(need));
                self.notes_went(&[About::Need(need)], on.then_some(&says));
            }
        }
    }

    /// Who could get it on this computer, each with its first model.
    pub fn may_get(&self) -> Vec<(String, Pick)> {
        let all = self.agents_at(self.home()).into_iter().flatten();
        let all = all.map(|it| (it.label.clone(), models::first_of(it), it));
        let last = self.last_pick(self.home());
        // The one that they use has the model that they chose for it.
        let own = |pick: Pick| last.filter(|it| it.agent == pick.agent).cloned().unwrap_or(pick);
        all.filter(|it| models::offered(std::slice::from_ref(it.2), &it.1)).map(|it| (it.0, own(it.1))).collect()
    }

    /// The agent of a session that gets something when the person names nobody.
    pub fn gets_it(&self) -> Option<String> {
        self.pick_for_new(self.home()).map(|it| nova_model::of_account(&it.agent).0.to_owned())
    }

    /// Of a meeting: how long it took and when it was over, or how far it came.
    pub fn how_long(&self, it: &Talk) -> Option<String> {
        let met = it.met.as_deref()?;
        let at = self.at_the_wall(it.at);
        Some(match words::took_a_meeting(met) {
            Some(it) if met.broke => format!("{it}, {at}"),
            Some(it) => format!("{it}, until {at}"),
            None => begins_large(&at),
        })
    }

    fn about_it(&self, of: About) -> Option<(String, String, String)> {
        let clean = |it: &str| plain(it, 300).replace('\n', " ");
        match of {
            // A session is with its agent already.
            About::Done(_) => None,
            About::Talk(id) => {
                let it = self.came().of(id).or_else(|| self.waiting_one(id))?;
                let feed = self.came().feed(&it.feed).map_or("", |it| &*it.name);
                let title = if it.title.trim().is_empty() { &it.line } else { &it.title };
                let url = it.url.as_deref().map_or(String::new(), |url| format!("\n{}", clean(url)));
                let met = it.met.as_deref();
                let who = met.map(|it| words::met(&it.who)).filter(|it| !it.is_empty());
                let who = who.unwrap_or_else(|| if it.who.is_empty() { feed.into() } else { it.who.clone() });
                let long = self.how_long(it).map_or(String::new(), |it| format!("\n{it}"));
                Some((
                    clean(title),
                    format!("From {}, in {}\nAbout: {}{url}{long}", clean(&who), clean(feed), clean(title)),
                    it.line.clone(),
                ))
            }
            About::Need(need) => {
                let card = self.card(need, None)?;
                let decision = if let Need::Decision(id) = need { self.decision(id) } else { None };
                let url =
                    decision.and_then(|it| it.url.as_deref()).map_or(String::new(), |url| format!("\n{}", clean(url)));
                let title = if card.title.is_empty() { &card.what } else { &card.title };
                let shows = match &card.shows {
                    Shows::Command(it) | Shows::Words(it) => it.clone(),
                    Shows::Letter { whole, .. } => whole.clone(),
                    Shows::Nothing | Shows::Many(_) => String::new(),
                };
                let from = if card.from.is_empty() { &card.who } else { &card.from };
                let body = [&card.reason, &shows].into_iter().filter(|it| !it.is_empty()).cloned();
                Some((
                    clean(title),
                    format!("From {}\nAbout: {}{url}", clean(from), clean(title)),
                    body.collect::<Vec<_>>().join("\n\n"),
                ))
            }
        }
    }

    /// A session of its own begins with this, and the person stays where they are. `pick`: another agent than the usual one.
    /// False: no agent is here that could do it, so it lies in the box of a new tab.
    pub fn send_to_agent(&mut self, of: &[About], pick: Option<Pick>) -> bool {
        if matches!(of, [one] if self.goes_to_new(*one)) {
            return true;
        }
        let to = ThingId(self.luck.id(self.now));
        let Some(pick) = pick.or_else(|| self.pick_of(to)) else {
            self.say_with(of);
            return false;
        };
        let all: Vec<_> = of.iter().filter_map(|it| self.about_it(*it)).collect();
        let Some((title, ..)) = all.first() else { return false };
        let Some((h, workspace)) = self.space_for(to) else { return false };
        let name = named(title, all.len());
        let kind = Kind::Thread { pick: Some(pick.clone()) };
        let make = Act::Make { id: to, workspace, kind, name: Some(name).filter(|it| !it.is_empty()) };
        self.gives_all(of, all, New { pick, h, make, of: of.to_vec(), to });
        true
    }

    /// Into the box of a new tab in front, each as a chip. The person says what to do with it, and to whom.
    pub fn say_with(&mut self, of: &[About]) {
        let all: Vec<_> = of.iter().filter_map(|it| self.letter_of(*it)).collect();
        if !all.is_empty() {
            let new = self.new_tab(Strip::Agent);
            self.add_letters(new, &all);
        }
    }

    /// What a session is called that begins with what lies in this box: after the letter, and not after what was said to it.
    pub(crate) fn named_by_letters(&self, thing: ThingId) -> Option<String> {
        let all = self.letters_in(thing);
        let name = all.first().map(|it| named(&it.says, all.len()))?;
        Some(name).filter(|it| !it.is_empty())
    }

    /// The session that is done with the letter that one reads. Its last words stand there.
    pub(crate) fn done_with_open(&self) -> Option<ThingId> {
        let of = About::Talk(self.came().talk.as_ref()?.0);
        self.is_with(of).filter(|_| self.stands_with(of) == Some(State::AgentDone))
    }

    /// What its agent said last, once it is done with this.
    pub fn made_of(&self, of: About) -> Option<&str> {
        let thing = self.is_with(of).filter(|_| self.stands_with(of) == Some(State::AgentDone))?;
        self.last_words(thing, 0).map(str::trim).filter(|it| !it.is_empty())
    }

    fn gives_all(&mut self, of: &[About], all: Vec<(String, String, String)>, new: New) {
        // Whom the person gives to an agent is somebody that counts for them.
        for it in of {
            if let About::Talk(id) = it
                && self.came_at(id.on).is_some_and(|h| self.hosts[h].reach == Reach::Here)
            {
                self.ask_came(id.on, Of::Rest, AskBrain::Given(id.n));
            }
        }
        // Of one talk all that was said in it goes along, and of several what each is about.
        if let ([About::Talk(id)], [(_, head, line)]) = (of, &all[..]) {
            let (id, head, line) = (*id, head.clone(), line.clone());
            // One that is away would answer when it is back, and what is kept of it here goes at once.
            let here = self.came_at(id.on).is_some_and(|h| self.hosts[h].reach == Reach::Here);
            match here.then(|| self.ask_came(id.on, Of::Sends, AskBrain::Whole(id.n))).flatten() {
                Some(ask) => {
                    self.to_agents.sends.push(Sends { ask, id, new, head, line, old: false });
                    self.stale = true;
                    return self.show(Show::Control);
                }
                None => {
                    let body = said(&self.copied_of(id), self.feed_of(of[0]) == MEETINGS);
                    let file = self.goes_along(of[0], &head, if body.is_empty() { &line } else { &body });
                    return self.goes_out(new, vec![file]);
                }
            }
        }
        let of = of.iter().filter(|it| self.about_it(**it).is_some());
        let files = of.zip(&all).map(|(of, (_, head, line))| self.goes_along(*of, head, &plain(line, 600))).collect();
        self.goes_out(new, files);
    }

    /// The talk is there, or nobody can give it: then what is known of it here goes.
    pub(crate) fn came_whole(&mut self, ask: u64, entries: &[Entry], refused: bool) {
        let Some(n) = self.to_agents.sends.iter().position(|it| it.ask == ask) else { return };
        if refused && !self.to_agents.sends[n].old {
            let id = self.to_agents.sends[n].id;
            if let Some(ask) = self.ask_came(id.on, Of::Sends, AskBrain::Talk(id.n)) {
                (self.to_agents.sends[n].ask, self.to_agents.sends[n].old) = (ask, true);
                return;
            }
        }
        let it = self.to_agents.sends.remove(n);
        let kept = if entries.is_empty() { self.copied_of(it.id) } else { vec![] };
        let met = self.feed_of(About::Talk(it.id)) == MEETINGS;
        let body = said(if entries.is_empty() { &kept } else { entries }, met);
        let file = self.goes_along(About::Talk(it.id), &it.head, if body.is_empty() { &it.line } else { &body });
        self.goes_out(it.new, vec![file]);
    }

    /// Its computer went before it could give them.
    pub(crate) fn sends_lost(&mut self, h: usize) {
        let on = self.hosts[h].id;
        let lost: Vec<_> = self.to_agents.sends.iter().filter(|it| Some(it.id.on) == on).map(|it| it.ask).collect();
        lost.into_iter().for_each(|ask| self.came_whole(ask, &[], false));
        let asked = |it: &Text| if let Text::Asked(ask, of, _) = it { (Some(*of) == on).then_some(*ask) } else { None };
        let lost: Vec<_> = self.to_agents.texts.values().filter_map(asked).collect();
        lost.into_iter().for_each(|ask| _ = self.letter_came(ask, &[], false));
    }

    /// What the agent reads of it, behind a chip that says what it is. That others wrote it is said only to the agent.
    fn goes_along(&self, of: About, head: &str, body: &str) -> String {
        let letter = self.letter_of(of).unwrap_or_else(|| Letter {
            about: key(of),
            says: named(head.lines().nth(1).and_then(|it| it.strip_prefix("About: ")).unwrap_or_default(), 1),
            feed: self.feed_of(of),
            head: head.to_owned(),
        });
        along(letter, head, body)
    }

    fn goes_out(&mut self, New { pick, h, make, of, to: thing }: New, files: Vec<String>) {
        self.act_on(h, thing.0, make);
        self.notes_went(&of, Some(&Went::To(thing)));
        let item = ItemId(self.luck.id(self.now));
        self.act_on(
            h,
            thing.0,
            Act::Say {
                thing,
                item,
                text: ORDER.into(),
                files,
                pick: Some(pick),
                how: How::Now,
                chosen: vec![],
                by_hand: vec![],
            },
        );
    }

    // What lies in a box.

    /// What one reads on it while it is held. Nothing: it is not there any more, or nobody can be given that.
    pub fn letter_of(&self, of: About) -> Option<Letter> {
        let (says, head, _) = self.about_it(of)?;
        // "May I run this?" is what every agent asks.
        let says = match of {
            About::Need(need) if let Some(Shows::Command(it)) = self.card(need, None).map(|it| it.shows) => {
                plain(&it, 300).replace('\n', " ")
            }
            _ => says,
        };
        Some(Letter { about: key(of), says: plain(&says, NAME), feed: self.feed_of(of), head })
    }

    /// The key of where it came from. Empty: from an agent.
    pub fn feed_of(&self, of: About) -> String {
        let feed = match of {
            About::Talk(id) => self.came().of(id).or_else(|| self.waiting_one(id)).map(|it| it.feed.clone()),
            About::Need(Need::Decision(id)) => self.decision(id).map(|it| it.source.clone()),
            _ => None,
        };
        feed.unwrap_or_default()
    }

    /// Into the box of this talk, each once. Nothing is sent, and nothing changes in the Inbox.
    pub fn add_letters(&mut self, thing: ThingId, of: &[Letter]) {
        for it in of {
            let had = |file: &String| Letter::of(file).is_some_and(|had| had.about == it.about);
            let mut files = self.paper(thing).files.to_vec();
            if !files.iter().any(had) {
                files.push(it.file());
                self.attach(thing, files);
            }
            self.looks_up(it);
        }
        self.show(Show::Box(thing));
    }

    /// Its words, if they are not here yet and somebody can give them. Those from before something new came are not all.
    fn looks_up(&mut self, it: &Letter) {
        let about = &*it.about;
        let Some(of) = about_of(about) else { return };
        let now = if let About::Talk(id) = of {
            self.came().of(id).or_else(|| self.waiting_one(id)).map(|it| (it.many, it.at))
        } else {
            None
        };
        let then = self.to_agents.then.get(about).copied();
        match self.to_agents.texts.get(about) {
            Some(Text::Here { .. }) if now.is_some() && then.is_some() && now != then => {
                self.to_agents.texts.remove(about);
            }
            Some(_) => return,
            None => {}
        }
        if let Some(now) = now {
            self.to_agents.then.insert(about.into(), now);
        } else {
            self.to_agents.then.remove(about);
        }
        let About::Talk(id) = of else {
            let Some((_, head, line)) = self.about_it(of) else { return };
            let cut = line.chars().count() > MOST;
            _ = self.to_agents.texts.insert(about.into(), Text::Here { head, body: line, cut });
            return;
        };
        if self.is_of(id).is_none() {
            if let Some(ask) = self.ask_came(id.on, Of::Sends, AskBrain::Whole(id.n)) {
                self.to_agents.texts.insert(about.into(), Text::Asked(ask, id.on, false));
            }
        } else if let Some(kept) = self.kept_whole(id) {
            self.has_words(it, &kept);
        }
    }

    /// All of it is here, too, so its computer may be away.
    fn kept_whole(&self, id: Id) -> Option<Vec<Entry>> {
        let many = self.came().of(id)?.many as usize;
        Some(self.copied_of(id)).filter(|it| !it.is_empty() && it.len() >= many)
    }

    fn has_words(&mut self, it: &Letter, entries: &[Entry]) {
        let met = it.feed == MEETINGS;
        let (last, most) = most_of(met);
        let cut = entries.len() > last || entries.iter().map(|it| it.text.len()).sum::<usize>() > most;
        let here = Text::Here { head: it.head.clone(), body: said(entries, met), cut };
        self.to_agents.texts.insert(it.about.clone(), here);
    }

    pub fn lies(&self, it: &Letter) -> Lies {
        match self.to_agents.texts.get(&it.about) {
            Some(Text::Here { cut: true, .. }) => Lies::Cut,
            Some(Text::Here { .. }) => Lies::Here,
            Some(Text::Asked(..)) => Lies::Comes,
            None => match about_of(&it.about) {
                // The list may show something else now. Whether it is still there says its computer.
                Some(About::Talk(id)) => {
                    let gone = self.absent_of(id).filter(|_| self.kept_whole(id).is_none());
                    gone.map_or(Lies::Here, |it| Lies::Away(it.says()))
                }
                Some(of) if self.about_it(of).is_none() => Lies::Gone,
                Some(_) => Lies::Here,
                None => Lies::Gone,
            },
        }
    }

    fn letters_in(&self, thing: ThingId) -> Vec<Letter> {
        self.paper(thing).files.iter().filter_map(|it| Letter::of(it)).collect()
    }

    /// Whether every letter in this box has its words. Else it goes as soon as they are here, or the person hears what is
    /// missing: never does a message go without something that stood in its box.
    pub(crate) fn letters_ready(&mut self, thing: ThingId, how: Option<How>) -> bool {
        self.to_agents.goes.take_if(|it| it.thing == thing);
        let all = self.letters_in(thing);
        all.iter().for_each(|it| self.looks_up(it));
        let lacks = |it: &&Letter| !matches!(self.to_agents.texts.get(&it.about), Some(Text::Here { .. }));
        let Some(it) = all.iter().find(lacks) else { return true };
        match self.lies(it) {
            Lies::Away(says) => self.say_note(&format!("Not sent: {says}, and \"{}\" is there.", it.says)),
            Lies::Gone => self.say_note(&format!("Not sent: \"{}\" is not in the Inbox any more.", it.says)),
            _ => self.to_agents.goes = Some(Goes { thing, how, until: self.now + WAITS }),
        }
        false
    }

    /// They become what the agent reads, and their lines say that it has them.
    pub(crate) fn letters_go(&mut self, thing: ThingId, files: &mut [String]) {
        let mut went = vec![];
        for file in files {
            let Some(it) = Letter::of(file) else { continue };
            let Some(Text::Here { head, body, .. }) = self.to_agents.texts.remove(&it.about) else { continue };
            self.to_agents.then.remove(&it.about);
            went.extend(about_of(&it.about));
            *file = along(it, &head, &body);
        }
        if !went.is_empty() {
            self.notes_went(&went, Some(&Went::To(thing)));
        }
    }

    /// The words of a letter in a box, or nobody could give them. True when somebody asked for that.
    pub(crate) fn letter_came(&mut self, ask: u64, entries: &[Entry], refused: bool) -> bool {
        let is = |it: &Text| matches!(it, Text::Asked(n, ..) if *n == ask);
        let Some(about) = self.to_agents.texts.iter().find(|it| is(it.1)).map(|it| it.0.clone()) else { return false };
        let old = matches!(self.to_agents.texts.remove(&about), Some(Text::Asked(_, _, true)));
        if let Some(About::Talk(id)) = about_of(&about).filter(|_| refused && !old)
            && let Some(ask) = self.ask_came(id.on, Of::Sends, AskBrain::Talk(id.n))
        {
            self.to_agents.texts.insert(about, Text::Asked(ask, id.on, true));
            return true;
        }
        if !entries.is_empty() {
            let had = self.slips.values().flat_map(|it| &it.files).filter_map(|it| Letter::of(it));
            if let Some(it) = had.into_iter().find(|it| it.about == about) {
                self.has_words(&it, entries);
            }
        }
        self.show_letters(&about);
        if let Some(it) = self.to_agents.goes.take() {
            let mut all = self.letters_in(it.thing).into_iter();
            // One that nobody could give is not asked for again and again.
            match all.find(|had| had.about == about && !self.to_agents.texts.contains_key(&about)) {
                Some(had) => self.says_unsent(&had),
                None => self.send(it.thing, it.how),
            }
        }
        true
    }

    fn show_letters(&mut self, about: &str) {
        let has = |it: &String| Letter::of(it).is_some_and(|it| it.about == about);
        let all: Vec<_> = self.slips.iter().filter(|it| it.1.files.iter().any(has)).map(|it| *it.0).collect();
        all.into_iter().for_each(|it| self.show(Show::Box(ThingId(it))));
    }

    fn says_unsent(&mut self, it: &Letter) {
        self.say_note(&format!("Not sent: the words of \"{}\" did not come.", it.says));
    }

    /// When the message that waits for its letters stops waiting.
    pub fn letters_due(&self) -> Option<Ms> {
        self.to_agents.goes.as_ref().map(|it| it.until)
    }

    pub fn letters_turn(&mut self) {
        if let Some(it) = self.to_agents.goes.take_if(|it| it.until <= self.now) {
            let lacks = |it: &Letter| !matches!(self.to_agents.texts.get(&it.about), Some(Text::Here { .. }));
            if let Some(it) = self.letters_in(it.thing).into_iter().find(lacks) {
                self.says_unsent(&it);
            }
        }
    }

    /// Whoever sent it goes there with one press.
    pub fn go_with(&mut self, of: About) {
        if let Some(id) = self.is_with(of) {
            self.visit(View::Thing(id));
        }
    }
}
