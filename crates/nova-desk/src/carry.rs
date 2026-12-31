//! What the person added on another of their computers comes over to this one: plugins, skills, extensions and settings.
//! They see all of it before, tick what they want, and one press brings that and nothing else. What is here already stays as
//! it is, whatever stands on the other one.
//!
//! The engine here asks the other computer, and brings plugins and skills. A setting is only a value, which is set here. An
//! extension comes from its maker, and that is for the window.

use crate::{
    Asked, Desk, Fact, Reach, SIGN_INS, Show,
    connected::here,
    search::WAYS,
    settings::{AGENTS_MAY, SEARCH, Setting},
    words,
};
use nova_model::{
    Get, Got, HostId, Ms, No, Server, ServerId, SkillId, begins_large,
    carry::{Arrived, AskCarry, Beside, Carried, Carries, Coming, GotCarry, Ticked},
    servers::{AskServer, DoServer, Login, NO_KEY, WANTS_KEY, Works},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What came, so that one press can take it away again.
pub(crate) const PIECE: &str = "carried";
/// As long as a skill that was taken away can come back.
const KEPT: Ms = 30 * 86_400_000;
/// So long nobody asks again for what waits when the line to that computer never looked broken.
const AGAIN: Ms = 15_000;
const VISITS: &str = "visits";
/// The settings that a window has for itself, beside those of the two lines. What all computers of the person share anyway
/// is not in here, and not with which agent a session begins: the other computer may not have it.
const OWN: [&str; 17] = [
    "size",
    "frame",
    "lines",
    "slim",
    "number",
    "bookmarks-bar",
    VISITS,
    "agents-pages",
    "agents-open",
    SIGN_INS,
    SEARCH,
    "calls",
    "calls-for-all",
    "help-words",
    "help-slips",
    "help-next",
    "help-learns",
];

fn is_own(key: &str) -> bool {
    OWN.contains(&key) || Fact::UNDER.iter().chain(&Fact::FOOT).any(|it| it.1 == key)
}

/// It lets agents see or do more than Nova does by itself.
fn opens(key: &str, to: &str) -> bool {
    matches!((key, to), (VISITS, "on") | (SIGN_INS, "everywhere"))
}

/// An address of the person's own to search with has nothing in it that could be a key: one word that is asked for, and
/// before it only names in letters.
fn is_plain(way: &str) -> bool {
    let Some(rest) = way.split_once("://").map(|it| it.1) else { return false };
    let (site, rest) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let name = |it: &str| it.len() <= 24 && it.chars().all(|c| c.is_ascii_alphabetic() || "-_.".contains(c));
    let (path, asks) = rest.split_once('?').unwrap_or((rest, "q=%s"));
    let path_is = path.split('/').all(|it| name(it) || it == "%s");
    !site.contains('@') && path_is && asks.split_once('=').is_some_and(|(of, to)| name(of) && to == "%s")
}

/// Over which of the lists a kind stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Head {
    Plugins,
    Skills,
    Extensions,
    Settings,
    /// Settings with which agents may do more. Nobody ticks these by a press for many.
    More,
}

impl Head {
    pub fn of(kind: Carries) -> Self {
        match kind {
            Carries::Plugin | Carries::Service => Self::Plugins,
            Carries::Skill => Self::Skills,
            Carries::Extension => Self::Extensions,
            Carries::Setting => Self::Settings,
        }
    }

    pub fn says(self) -> &'static str {
        match self {
            Self::Plugins => "Plugins",
            Self::Skills => "Skills",
            Self::Extensions => "Extensions",
            Self::Settings => "Settings",
            Self::More => AGENTS_MAY,
        }
    }
}

/// What this window can do with extensions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fits {
    /// They run on this computer.
    pub extends: bool,
    /// The names of those that this Nova gets from their makers.
    pub offers: Vec<String>,
}

/// How far it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Is {
    /// The other computer is asked what there is.
    Looks,
    /// It could not say, and why.
    No(String),
    There,
    /// The person said yes, and not all of it has an answer.
    Comes,
    /// The other computer went away in the middle. The rest comes when it is back.
    Waits,
    Came,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub it: Carried,
    pub beside: Beside,
    pub ticked: bool,
    /// Agents may do more with it.
    pub more: bool,
    /// What came of it, for what was ticked.
    pub came: Option<Result<(), String>>,
}

impl Line {
    fn is(&self, kind: Carries, key: &str) -> bool {
        self.it.kind == kind && self.it.key == key
    }

    pub fn head(&self) -> Head {
        if self.more { Head::More } else { Head::of(self.it.kind) }
    }

    /// Of what is different on both: when it was changed here, and there. A page says them by the clock, for they go on.
    pub fn times(&self) -> Option<[Option<Ms>; 2]> {
        if let Beside::Other(at) = self.beside { Some([at, self.it.at]) } else { None }
    }

    /// Whether it can come at all.
    pub fn can(&self) -> bool {
        self.beside == Beside::Missing
    }
}

/// All of one kind, as they stand on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Under<'a> {
    pub head: Head,
    /// So many of them can come.
    pub missing: usize,
    pub lines: Vec<&'a Line>,
}

impl Under<'_> {
    /// All of them in one sight: the names of what can come, and how many cannot. Then what came, and what is left to do.
    pub fn says(&self) -> String {
        if self.lines.iter().any(|it| it.came.is_some()) {
            let came = || self.lines.iter().filter(|it| it.came == Some(Ok(())));
            let of = |is: fn(&Carried) -> bool| came().filter(|it| is(&it.it)).map(|it| it.it.name.clone()).collect();
            let (keys, signs): (Vec<_>, Vec<_>) = (of(|it| !it.wants.is_empty()), of(|it| it.signs_in));
            let mut all = vec![words::and(came().map(|it| it.it.name.clone()).collect())];
            all.extend((!keys.is_empty()).then(|| {
                format!(
                    "{} {} here",
                    words::and(keys.clone()),
                    if keys.len() == 1 { "needs its key" } else { "need their keys" }
                )
            }));
            all.extend((!signs.is_empty()).then(|| format!("Sign in to {} here", words::and(signs))));
            all.retain(|it| !it.is_empty());
            return all.join(". ");
        }
        let names: Vec<_> = self.lines.iter().filter(|it| it.can()).map(|it| it.it.name.clone()).collect();
        let different = self.lines.iter().filter(|it| matches!(it.beside, Beside::Other(_))).count();
        let stays = self.lines.len() - names.len() - different;
        let mut all = vec![];
        all.extend((!names.is_empty()).then(|| words::and(names)));
        all.extend(
            (different > 0)
                .then(|| format!("{different} {} different here", if different == 1 { "is" } else { "are" })),
        );
        all.extend((stays > 0).then(|| format!("{stays} cannot come")));
        all.join(". ")
    }
}

/// What one of the other computers has, on the page of that computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Carrying {
    pub road: String,
    /// What the person calls that computer.
    pub from: String,
    pub is: Is,
    lines: Vec<Line>,
    asked: u64,
}

impl Carrying {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn heads(&self) -> Vec<Under<'_>> {
        let mut all: Vec<Under> = vec![];
        for line in &self.lines {
            let head = line.head();
            if all.last().is_none_or(|it| it.head != head) {
                all.push(Under { head, missing: 0, lines: vec![] });
            }
            if let Some(it) = all.last_mut() {
                it.missing += usize::from(line.can());
                it.lines.push(line);
            }
        }
        all
    }

    pub fn ticked(&self) -> usize {
        self.lines.iter().filter(|it| it.ticked).count()
    }

    pub fn came(&self) -> usize {
        self.lines.iter().filter(|it| it.came == Some(Ok(()))).count()
    }

    pub fn failed(&self) -> usize {
        self.lines.iter().filter(|it| matches!(it.came, Some(Err(_)))).count()
    }

    /// The person said yes to these, and their computer went away before.
    pub fn waiting(&self) -> usize {
        if self.is == Is::Waits { self.lines.iter().filter(|it| of_engine(it)).count() } else { 0 }
    }
}

/// The engine here brings it, and nothing came of it yet.
fn of_engine(it: &Line) -> bool {
    it.ticked && it.came.is_none() && Head::of(it.it.kind) <= Head::Skills
}

/// What came in one press.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Brought {
    from: HostId,
    at: Ms,
    all: Vec<One>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct One {
    kind: Carries,
    key: String,
    name: String,
    /// Of a plugin or a service: how this computer calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Uuid>,
    /// Of a setting: what it was before, and what it is since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<(String, String)>,
}

#[derive(Default)]
pub(crate) struct Carry {
    now: Option<Carrying>,
    fits: Fits,
    /// The press that is on its way or was the last one, as long as its page is there.
    press: Option<Brought>,
    brought: Vec<Brought>,
    /// The computer for which something waits was seen away since.
    gone: bool,
    asked_at: Ms,
    /// The extensions here. Nothing: the window did not say yet.
    extensions: Option<Vec<Carried>>,
    /// What the engine here was told last. Nothing: this line to it heard nothing of it.
    told: Option<Vec<Carried>>,
    /// Something of it can be another one.
    pub news: bool,
}

/// With it goes what the person gave it here since, and that is nowhere else.
fn given(it: &Server) -> Option<String> {
    let lacks = matches!(&it.works, Works::No(why) if why == WANTS_KEY || why.ends_with(NO_KEY));
    let why = match () {
        () if it.login == Some(Login::Saved) => "you signed in to it here since",
        () if !it.keys.is_empty() && !lacks => "you gave it a key here since",
        () => return None,
    };
    Some(why.into())
}

impl Desk {
    /// The person wants to see what there is on this other computer of theirs.
    pub fn carry_from(&mut self, road: &str, fits: Fits) {
        let home = here(self);
        let from = self.own_computers().into_iter().find(|(at, it)| it.road == Some(road) && Some(*at) != home);
        let Some((home, (at, _))) = home.zip(from) else { return };
        match self.carry.now.as_ref().map(|it| &it.is) {
            Some(Is::Comes) => return,
            Some(Is::Waits) => self.carry_shut(),
            _ => {}
        }
        let from = self.nick(at);
        self.carry.fits = fits;
        let (is, asked) = if self.hosts[home].reach == Reach::Here {
            let ask = AskCarry::From { road: road.into() };
            (Is::Looks, self.ask(home, Asked::Carry, Get::Carry(ask)))
        } else {
            (Is::No(format!("{}. Try again", words::ENGINE_AWAY)), 0)
        };
        self.carry.press = None;
        self.carry.now = Some(Carrying { road: road.into(), from, is, lines: vec![], asked });
        self.show(Show::Control);
    }

    pub fn carrying(&self) -> Option<&Carrying> {
        self.carry.now.as_ref()
    }

    /// The person closed the list. What is on its way comes all the same, and what waits does not.
    pub fn carry_shut(&mut self) {
        if self.carry.now.as_ref().is_some_and(|it| it.is == Is::Waits) {
            self.no_more_comes("It did not come");
        }
        if self.carry.now.as_ref().is_some_and(|it| it.is != Is::Comes) {
            self.carry.now = None;
            self.show(Show::Control);
        }
    }

    fn carry_line(&self, one: Coming, seen: &[Line]) -> Option<Line> {
        let Coming { mut it, mut beside } = one;
        if beside == Beside::Same || seen.iter().any(|had| had.is(it.kind, &it.key)) {
            return None;
        }
        if beside == Beside::Missing && it.kind == Carries::Extension {
            let fits = &self.carry.fits;
            if !fits.extends {
                beside = Beside::Stays("Extensions do not run on this computer".into());
            } else if !fits.offers.contains(&it.name) {
                beside = Beside::Stays("This Nova does not offer it. Add it here from its file".into());
            }
        }
        let mut more = false;
        if it.kind == Carries::Setting {
            let to = it.value.clone().unwrap_or_default();
            let own = self.setting(&it.key).filter(|own| is_own(own.key));
            if let Some(own) = &own {
                it.name = own.whole();
            }
            let known =
                own.is_some_and(|own| own.all.iter().any(|it| it.0 == to) || own.key == SEARCH && is_plain(&to));
            if !known && !matches!(beside, Beside::Stays(_)) {
                beside = Beside::Stays("This Nova has no such setting to bring over".into());
            }
            more = opens(&it.key, &to);
        }
        let ticked = beside == Beside::Missing && !more;
        Some(Line { it, beside, ticked, more, came: None })
    }

    pub(crate) fn carry_got(&mut self, id: u64, got: Result<Got, No>) {
        let Some(is) = self.carry.now.as_ref().filter(|it| it.asked == id).map(|it| it.is.clone()) else { return };
        let got = match got {
            Ok(Got::Carry(it)) => Ok(it),
            Ok(_) => Err("Update Nova on this computer first".into()),
            Err(no) => Err(no.words),
        };
        match (is, got) {
            (Is::Looks, Ok(GotCarry::There(all))) => {
                let mut lines: Vec<Line> = vec![];
                for one in all {
                    lines.extend(self.carry_line(one, &lines));
                }
                // First what can come. The settings stand as on their page.
                lines.sort_by_cached_key(|it| {
                    let place = OWN.iter().position(|key| *key == it.it.key).unwrap_or(OWN.len());
                    let place = if it.it.kind == Carries::Setting { place } else { 0 };
                    (it.head(), !it.can(), place, it.it.name.to_lowercase())
                });
                if let Some(now) = &mut self.carry.now {
                    (now.is, now.lines) = (Is::There, lines);
                }
            }
            (Is::Looks, got) => {
                let why = got.err().unwrap_or_else(|| "Update Nova on this computer first".into());
                if let Some(now) = &mut self.carry.now {
                    now.is = Is::No(why);
                }
            }
            (Is::Comes, Ok(GotCarry::Came(all))) => {
                let (waits, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.waits);
                all.into_iter().for_each(|it| self.arrived(it));
                match &mut self.carry.now {
                    Some(now) if !waits.is_empty() && now.is == Is::Comes => {
                        now.is = Is::Waits;
                        (self.carry.gone, self.carry.asked_at) = (false, self.now);
                    }
                    _ => self.no_more_comes("It did not come. Look again"),
                }
            }
            (Is::Comes, got) => self.no_more_comes(&got.err().unwrap_or_else(|| "It did not come. Look again".into())),
            _ => return,
        }
        if self.carry.now.as_ref().is_some_and(|it| matches!(it.is, Is::Comes | Is::Waits | Is::Came)) {
            // What came is in the lists of this computer now.
            self.ask_server(AskServer::Plugins);
            let projects: Vec<_> = self.skills.keys().copied().collect();
            projects.into_iter().for_each(|it| self.refresh_skills(it));
        }
        self.show(Show::Control);
    }

    /// The engine said all that it will say. What it was asked for and did not name is not here.
    fn no_more_comes(&mut self, why: &str) {
        let Some(now) = &mut self.carry.now else { return };
        now.lines.iter_mut().filter(|it| of_engine(it)).for_each(|it| it.came = Some(Err(why.into())));
        self.carry_ends();
    }

    /// Another engine is at this computer now, and it was not asked. The same one is asked again by the link.
    pub(crate) fn carry_lost(&mut self, h: usize) {
        if here(self) != Some(h) {
            return;
        }
        (self.carry.told, self.carry.news) = (None, true);
        let Some(now) = &mut self.carry.now else { return };
        let waits = matches!(self.asked.get(&now.asked), Some((_, Asked::Carry)));
        const BROKE: &str = "The connection broke. Look again";
        match now.is {
            Is::Looks => now.is = Is::No(BROKE.into()),
            Is::Comes if waits => self.no_more_comes(BROKE),
            _ => return,
        }
        self.show(Show::Control);
    }

    /// What stands under the name of one of them.
    pub fn carry_says(&self, line: &Line) -> String {
        let it = &line.it;
        let from = self.carry.now.as_ref().map_or("", |it| &it.from);
        let after = if !it.wants.is_empty() {
            "Needs its key here"
        } else if it.signs_in {
            "Sign in here afterwards"
        } else {
            ""
        };
        let sets = |to: &str| {
            let setting = self.setting(&it.key);
            let of = |to: &str| setting.as_ref().map_or_else(String::new, |own| begins_large(own.says(to)));
            let now = setting.as_ref().map(|it| it.now.clone()).unwrap_or_default();
            format!("Here: {}. {from}: {}.", of(&now), of(to))
        };
        match (&line.came, &line.beside) {
            (Some(Err(why)), _) | (None, Beside::Stays(why)) => why.clone(),
            (Some(Ok(())), _) if it.signs_in => "Sign in here".into(),
            (Some(Ok(())), _) => after.into(),
            (None, _) if of_engine(line) && self.carry.now.as_ref().is_some_and(|it| it.is == Is::Waits) => {
                format!("Waits for {from}")
            }
            (None, Beside::Other(_)) => it.value.as_deref().map_or_else(|| "Different here".into(), sets),
            (None, _) => match it.value.as_deref() {
                Some(to) if opens(&it.key, to) => "Agents may do more with it, so it is not ticked".into(),
                Some(to) => sets(to),
                None if after.is_empty() => nova_model::first_line(&it.about).into(),
                None => after.into(),
            },
        }
    }

    pub fn carry_tick(&mut self, kind: Carries, key: &str) {
        let Some(now) = self.carry.now.as_mut().filter(|it| it.is == Is::There) else { return };
        now.lines.iter_mut().filter(|it| it.is(kind, key) && it.can()).for_each(|it| it.ticked = !it.ticked);
        self.show(Show::Control);
    }

    /// All of one kind, or none of it when all of them are.
    pub fn carry_tick_all(&mut self, head: Head) {
        let Some(now) = self.carry.now.as_mut().filter(|it| it.is == Is::There) else { return };
        let of = |it: &&mut Line| it.head() == head && !it.more && it.can();
        let on = now.lines.iter_mut().filter(of).any(|it| !it.ticked);
        now.lines.iter_mut().filter(of).for_each(|it| it.ticked = on);
        self.show(Show::Control);
    }

    /// The one press. Gives the extensions that the window gets from their makers, and whether each is on over there: the
    /// window says of each what came of it.
    pub fn carry_bring(&mut self) -> Vec<(String, bool)> {
        let Some(home) = here(self) else { return vec![] };
        let Some(now) = self.carry.now.as_mut().filter(|it| it.is == Is::There && it.ticked() > 0) else {
            return vec![];
        };
        now.is = Is::Comes;
        let ticked: Vec<_> = now.lines.iter().filter(|it| it.ticked).map(|it| it.it.clone()).collect();
        let road = now.road.clone();
        let of = |head: Head| ticked.iter().filter(move |it| Head::of(it.kind) == head);
        let from = (0..self.hosts.len()).find(|at| self.hosts[*at].road.as_deref() == Some(&road));
        let from = from.and_then(|at| self.hosts[at].id).unwrap_or_else(|| HostId(Uuid::nil()));
        self.carry.press = Some(Brought { from, at: self.now, all: vec![] });
        for it in of(Head::Settings) {
            let (was, to) = (self.setting(&it.key).map(|it| it.now), it.value.clone().unwrap_or_default());
            let why = (!self.set(&it.key, &to)).then(|| "It could not be set here".into());
            let set = was.zip(self.setting(&it.key).map(|it| it.now));
            self.comes(it.kind, &it.key, None, why, set);
        }
        self.asks_to_bring(home);
        self.carry_ends();
        self.show(Show::Control);
        of(Head::Extensions).map(|it| (it.name.clone(), !it.off)).collect()
    }

    /// What of it has not come yet and is for the engine, each as the person saw it.
    fn asks_to_bring(&mut self, home: usize) {
        let Some(now) = &self.carry.now else { return };
        let one = |it: &Line| Ticked { kind: it.it.kind, key: it.it.key.clone(), stamp: it.it.stamp };
        let all: Vec<_> = now.lines.iter().filter(|it| of_engine(it)).map(one).collect();
        if !all.is_empty() {
            let ask = AskCarry::Bring { road: now.road.clone(), all };
            let asked = self.ask(home, Asked::Carry, Get::Carry(ask));
            self.carry.now.iter_mut().for_each(|it| it.asked = asked);
        }
    }

    /// The yes stands for what waits. So it comes as soon as that computer is back.
    pub(crate) fn carry_goes_on(&mut self) {
        let Some(now) = self.carry.now.as_ref().filter(|it| it.is == Is::Waits) else { return };
        let at = self.hosts.iter().position(|it| it.road.as_deref() == Some(&now.road));
        // One that takes this computer no more is not away, and says why.
        let refuses = at.map_or(Some("That computer is no longer paired with this one".to_owned()), |at| {
            self.hosts[at].refused().then(|| nova_model::NO_ENTRY.to_owned())
        });
        if let Some(why) = refuses {
            self.no_more_comes(&why);
            return self.show(Show::Control);
        }
        match at.map(|at| self.hosts[at].reach == Reach::Here) {
            None => return,
            Some(false) => return self.carry.gone = true,
            Some(true) if self.carry.gone || self.now - self.carry.asked_at >= AGAIN => {}
            Some(true) => return,
        }
        let Some(home) = here(self).filter(|h| self.hosts[*h].reach == Reach::Here) else { return };
        self.carry.now.iter_mut().for_each(|it| it.is = Is::Comes);
        self.asks_to_bring(home);
        self.show(Show::Control);
    }

    /// What came of one of them. The window says it of an extension.
    pub fn carry_came(&mut self, kind: Carries, key: &str, id: Option<Uuid>, why: Option<String>) {
        self.comes(kind, key, id, why, None);
        self.carry_ends();
        self.show(Show::Control);
    }

    fn arrived(&mut self, it: Arrived) {
        self.comes(it.kind, &it.key, it.id, it.why, None);
    }

    fn comes(
        &mut self,
        kind: Carries,
        key: &str,
        id: Option<Uuid>,
        why: Option<String>,
        set: Option<(String, String)>,
    ) {
        let Some(now) = self.carry.now.as_mut().filter(|it| matches!(it.is, Is::Comes | Is::Waits)) else { return };
        let Some(line) = now.lines.iter_mut().find(|it| it.is(kind, key) && it.ticked && it.came.is_none()) else {
            return;
        };
        let name = line.it.name.clone();
        line.came = Some(why.map_or(Ok(()), Err));
        if let (Some(Ok(())), Some(press)) = (&line.came, &mut self.carry.press) {
            press.all.push(One { kind, key: key.into(), name, id, set });
            // At once, for the window can end before the last of them is here.
            self.keep_carried();
        }
    }

    fn carry_ends(&mut self) {
        let Some(now) = self.carry.now.as_mut().filter(|it| matches!(it.is, Is::Comes | Is::Waits)) else { return };
        if now.lines.iter().any(|it| it.ticked && it.came.is_none()) {
            return;
        }
        now.is = Is::Came;
        self.carry.brought.extend(self.carry.press.take().filter(|it| !it.all.is_empty()));
        self.keep_carried();
    }

    fn keep_carried(&mut self) {
        let since = self.now - KEPT;
        self.carry.brought.retain(|it| it.at > since);
        let all: Vec<_> = self.carry.brought.iter().chain(&self.carry.press).cloned().collect();
        self.keep(PIECE.into(), (!all.is_empty()).then_some(&all), true);
    }

    pub(crate) fn read_carried(&mut self, bytes: &[u8]) -> bool {
        serde_json::from_slice(bytes).map(|all| self.carry.brought = all).is_ok()
    }

    /// The last press that brought something over from this computer.
    fn last_carried(&self, road: &str) -> Option<usize> {
        let of = self.hosts.iter().find(|it| it.road.as_deref() == Some(road))?.id?;
        self.carry.brought.iter().rposition(|it| it.from == of && it.at > self.now - KEPT)
    }

    /// So many things came with it, and can be taken away again.
    pub fn carried(&self, road: &str) -> Option<usize> {
        self.last_carried(road).map(|at| self.carry.brought[at].all.len())
    }

    /// Takes away what came with the last press. What the person made their own since stays, and says so. Gives the names of
    /// the extensions, for the window has those.
    pub fn carry_back(&mut self, road: &str) -> Vec<String> {
        let Some(home) = here(self).filter(|h| self.hosts[*h].reach == Reach::Here) else {
            self.say_note(&format!("{}. Try again", words::ENGINE_AWAY));
            return vec![];
        };
        let Some(at) = self.last_carried(road) else { return vec![] };
        let all = self.carry.brought.remove(at).all;
        let project = self.usual_space(home);
        let (mut extensions, mut stays) = (vec![], vec![]);
        for it in all {
            match (it.kind, it.id) {
                (Carries::Extension, _) => extensions.push(it.name),
                (Carries::Setting, _) => {
                    let now = self.setting(&it.key).map(|it| it.now);
                    if let Some((was, is)) = it.set.filter(|(_, is)| now.as_ref() == Some(is)) {
                        debug_assert_ne!(was, is);
                        self.set(&it.key, &was);
                    }
                }
                (Carries::Skill, _) => {
                    // The engine takes them away for a project, also those that all projects have.
                    match project {
                        Some(project) => self.takes_skill(project, SkillId::Home(it.key), it.name),
                        None => stays.push((it.name, "there is no project here".into())),
                    }
                }
                (Carries::Plugin, Some(id)) => {
                    let own = self.plugins.iter().find(|had| had.id == id).map_or(&[][..], |had| &had.servers);
                    match own.iter().filter_map(|it| self.server(*it)).find_map(given) {
                        Some(why) => stays.push((it.name, why)),
                        None => self.ask_server(AskServer::RemovePlugin { id }),
                    }
                }
                (Carries::Service, Some(id)) => match self.server(ServerId(id)).map(given) {
                    Some(Some(why)) => stays.push((it.name, why)),
                    Some(None) => self.do_server(DoServer::Drop { id: ServerId(id) }),
                    None => {}
                },
                (Carries::Plugin | Carries::Service, None) => {}
            }
        }
        for (name, why) in stays {
            self.say_note(&format!("{name} stays, for {why}."));
        }
        self.keep_carried();
        self.carry.now = None;
        self.show(Show::Control);
        extensions
    }

    /// Which extensions there are here. The window says it when it begins and with each change.
    pub fn carry_extensions(&mut self, all: Vec<Carried>) {
        if self.carry.extensions.as_ref() != Some(&all) {
            (self.carry.extensions, self.carry.news) = (Some(all), true);
        }
    }

    /// Only what the person set themselves, and of an address that could hold a key only that it stays.
    fn own_settings(&self) -> Vec<Carried> {
        let fresh = Self::default().settings();
        let mut all = self.settings();
        all.retain(|it| is_own(it.key) && fresh.iter().any(|new| new.key == it.key && new.now != it.now));
        let one = |it: Setting| {
            let stays = it.key == SEARCH && !WAYS.iter().any(|way| way.0 == it.now) && !is_plain(&it.now);
            Carried {
                kind: Carries::Setting,
                key: it.key.into(),
                name: it.whole(),
                about: String::new(),
                from: String::new(),
                does: vec![],
                wants: vec![],
                signs_in: false,
                starts: vec![],
                files: 0,
                off: false,
                value: (!stays).then_some(it.now),
                at: None,
                stamp: Uuid::nil(),
                stays: stays.then(|| "Its address may hold a key. Set it here".into()),
            }
        };
        all.into_iter().map(one).collect()
    }

    /// The engine here tells the other computers of the person, and knows none of this by itself.
    pub(crate) fn tells_carried(&mut self) {
        let Some(home) = here(self).filter(|h| self.carry.news && self.hosts[*h].there) else { return };
        let Some(mut all) = self.carry.extensions.clone() else { return };
        self.carry.news = false;
        all.extend(self.own_settings());
        if self.carry.told.as_ref() != Some(&all) {
            self.ask(home, Asked::CarryTold, Get::Carry(AskCarry::Has(all.clone())));
            self.carry.told = Some(all);
        }
    }
}
