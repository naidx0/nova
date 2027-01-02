//! What the person added on another of their computers comes over to this one: plugins, skills, extensions and settings.
//! One line says what is new there, one press brings it, and one takes it away again. Whoever wants to see all of it before
//! takes ticks away. What both have and have differently is in the same line and the same press, see `differs`.
//!
//! What came, what is on both and what the person did not want is settled: it is not offered again, whatever becomes of it
//! and whichever of their computers has it. Two that are not the same are offered again when one of them changes.
//!
//! The engine here asks the other computer, and brings plugins and skills. A setting is only a value, which is set here. An
//! extension comes from its maker, and that is for the window.

mod differs;

use crate::{
    Asked, Desk, Fact, Out, Reach, SIGN_INS, Show,
    acts::NOWHERE,
    connected::here,
    search::WAYS,
    settings::{AGENTS_MAY, GLASS, SEARCH, Setting},
    words,
};
use nova_model::{
    Get, Got, HostId, Ms, No, Server, ServerId, SkillGoneId, SkillId, begins_large,
    carry::{Arrived, AskCarry, Beside, Carried, Carries, Coming, GotCarry, Over, Stays, Swapped, Ticked},
    servers::{AskServer, DoServer, Login, Reach as Way, Works, lacks_key},
    sources::host,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

/// What came, so that one press can take it away again.
pub(crate) const PIECE: &str = "carried";
/// What is not offered again, by its kind and its key.
pub(crate) const SETTLED: &str = "settled-carried";
/// So many are said by their names, and more only by how many they are.
const NAMED: usize = 3;
const BROKE: &str = "Connection lost";
const MISSED: &str = "Import failed";
/// As long as a skill that was taken away can come back.
const KEPT: Ms = 30 * 86_400_000;
/// Nobody has read in less than these seconds what came.
const READS: f64 = 2.0;
/// So long nobody asks again for what waits when the line to that computer never looked broken.
const AGAIN: Ms = 15_000;
const VISITS: &str = "visits";
/// The settings that a window has for itself, beside those of the two lines. What all computers of the person share anyway
/// is not in here, and not with which agent a session begins: the other computer may not have it.
const OWN: [&str; 18] = [
    "size",
    "frame",
    GLASS,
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
    /// Both computers have these. Each says which one stays.
    Different,
    Plugins,
    Skills,
    Extensions,
    Settings,
    /// Settings with which agents may do more. Nobody brings these by a press for many.
    More,
    /// Each of these says why.
    Stays,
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
            Self::Different => "Different",
            Self::Plugins => "Plugins",
            Self::Skills => "Skills",
            Self::Extensions => "Extensions",
            Self::Settings => "Settings",
            Self::More => AGENTS_MAY,
            Self::Stays => "Not imported",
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
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Is {
    /// The other computer is asked what there is, and nothing is known so far.
    #[default]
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
    /// What is here under that name, when either of the two can take the place of the other.
    pub here: Option<Carried>,
    /// Which of these two stays: what Nova proposes, and then what the person said.
    pub stays: Stays,
    /// They decided about these two before.
    pub decided: bool,
    /// The person wants it, with the press that is on its way or was the last one.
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
        match self.can() {
            _ if self.here.is_some() => Head::Different,
            false => Head::Stays,
            true if self.more => Head::More,
            true => Head::of(self.it.kind),
        }
    }

    /// Whether it can come at all.
    pub fn can(&self) -> bool {
        self.beside == Beside::Missing
    }

    pub fn tick(&self) -> Ticked {
        let over = self.here.as_ref().map(|it| Over { here: it.stamp, stays: self.stays });
        Ticked { kind: self.it.kind, key: self.it.key.clone(), stamp: self.it.stamp, over }
    }

    /// What it starts, calls or reads, each in a sentence. Whoever chooses knows it before it comes.
    pub fn does(&self) -> String {
        does(&self.it)
    }

    fn settled(&self) -> Settled {
        (self.it.kind, self.it.key.clone())
    }

    fn went_wrong(&self) -> Option<&str> {
        self.came.as_ref().and_then(|it| it.as_ref().err()).map(String::as_str)
    }
}

fn does(it: &Carried) -> String {
    let mut all = match it.kind {
        Carries::Plugin => {
            let hooks = it.does.iter().filter_map(|part| part.strip_prefix("SessionStart: "));
            hooks.map(|words| format!("Runs {words} in each new session.")).collect()
        }
        Carries::Skill if it.does.is_empty() => vec![],
        Carries::Skill if it.does.len() <= NAMED => {
            vec![format!("Agents can run its {}.", words::and(it.does.clone()))]
        }
        Carries::Skill => vec![format!("Agents can run its {} programs.", it.does.len())],
        _ => it.does.clone(),
    };
    all.extend(it.starts.iter().map(|it| match it {
        Way::Program { command, args } => {
            format!("Runs {} for agents.", [&[command.clone()], &args[..]].concat().join(" "))
        }
        Way::Address(address) => format!("Connects to {}.", host(address)),
    }));
    all.join(" ")
}

type Settled = (Carries, String);

/// What one of the other computers has for this one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carrying {
    pub road: String,
    /// What the person calls that computer.
    pub from: String,
    pub is: Is,
    lines: Vec<Line>,
    /// The look that is on its way. What was known before stands there until it ends.
    looks: Option<u64>,
    /// What was asked for with the press.
    asked: u64,
    /// The person wants to know how the look ends. Of one that nobody asked for it is no news that it failed.
    pressed: bool,
    /// Since when what came of the last press is in front of somebody, by the clock of the window.
    read: Option<f64>,
    /// The press that is on its way.
    press: Option<Brought>,
    /// Something came with it that can go again.
    undoes: bool,
    /// While something waits: the computer was seen away since.
    gone: bool,
    asked_at: Ms,
}

impl Carrying {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// It was asked what there is, and has not said it so far.
    pub fn looks(&self) -> bool {
        self.looks.is_some()
    }

    /// What can come, by its kind, and at the end what stays.
    pub fn heads(&self) -> Vec<(Head, Vec<&Line>)> {
        let mut all: Vec<(Head, Vec<&Line>)> = vec![];
        for line in self.lines.iter().filter(|it| it.beside != Beside::Same) {
            match all.last_mut().filter(|it| it.0 == line.head()) {
                Some(it) => it.1.push(line),
                None => all.push((line.head(), vec![line])),
            }
        }
        all
    }

    fn of(&self, is: impl Fn(&Line) -> bool) -> Vec<&Line> {
        self.lines.iter().filter(|it| is(it)).collect()
    }
}

/// What the line of such a computer says, and what its press does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Says {
    pub words: String,
    /// The words say already of which computer they are.
    pub whole: bool,
    pub next: Option<Next>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Bring,
    /// The same, and of what both have differently what is proposed.
    Sync,
    /// What waits for the other computer does not come.
    Cancel,
    /// What came goes again.
    Back,
    Again,
}

impl Next {
    pub fn says(self) -> &'static str {
        match self {
            Self::Bring => "Import",
            Self::Sync => "Sync",
            Self::Cancel => "Cancel",
            Self::Back => "Undo",
            Self::Again => "Search again",
        }
    }
}

fn named(all: Vec<String>) -> String {
    if all.len() <= NAMED { words::and(all) } else { format!("{} items", all.len()) }
}

fn names(all: &[&Line]) -> String {
    named(all.iter().map(|it| it.it.name.clone()).collect())
}

/// stock, Linear. Or 2 plugins, 6 skills, 1 setting.
fn what(all: &[&Line]) -> Vec<String> {
    if all.len() <= NAMED {
        return all.iter().map(|it| it.it.name.clone()).collect();
    }
    let of = |head: Head| match all.iter().filter(|it| it.head() == head).count() {
        0 => None,
        1 => Some(format!("1 {}", head.says().to_lowercase().trim_end_matches('s'))),
        many => Some(format!("{many} {}", head.says().to_lowercase())),
    };
    [Head::Plugins, Head::Skills, Head::Extensions, Head::Settings].into_iter().filter_map(of).collect()
}

/// Each that did not come, and why. The same reason is said once for all that have it.
fn wrong(all: &[&Line]) -> String {
    let does = if all.iter().any(|it| it.here.is_some()) { "sync" } else { "import" };
    let mut whys: Vec<(&str, Vec<&Line>)> = vec![];
    for line in all {
        let why = line.went_wrong().unwrap_or_default().trim_end_matches('.');
        match whys.iter_mut().find(|it| it.0 == why) {
            Some(it) => it.1.push(line),
            None => whys.push((why, vec![line])),
        }
    }
    if whys.len() > NAMED {
        return format!("Couldn't {does} {}.", names(all));
    }
    let one = |(why, all): (&str, Vec<&Line>)| match &all[..] {
        // That reason says already whose it is.
        [one] if why.starts_with(&*one.it.name) => format!("{why}."),
        all => format!("Couldn't {does} {}. {why}.", names(all)),
    };
    whys.into_iter().map(one).collect::<Vec<_>>().join(" ")
}

/// The engine here brings it, and nothing came of it yet.
fn of_engine(it: &Line) -> bool {
    it.ticked && it.came.is_none() && (it.here.is_some() || Head::of(it.it.kind) <= Head::Skills)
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
    /// Of a plugin, a service or an extension: how this computer calls the one that came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Uuid>,
    /// Of a setting: what it was before, and what it is since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<(String, String)>,
    /// Of a skill: with which stamp it came. What the person makes of it since is theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stamp: Option<Uuid>,
    /// It took the place of another one, which the engine of that computer has kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    swap: Option<Swap>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Swap {
    id: Uuid,
    /// On the other computer.
    there: bool,
}

/// What goes again. It is said once, when the last of it has gone.
struct Goes {
    road: String,
    from: String,
    gone: Vec<String>,
    /// The engine has not put these aside so far.
    skills: Vec<(SkillGoneId, String)>,
}

#[derive(Default)]
pub(crate) struct Carry {
    /// One for each computer that was asked.
    there: Vec<Carrying>,
    fits: Fits,
    brought: Vec<Brought>,
    goes: Vec<Goes>,
    settled: BTreeSet<Settled>,
    /// The extensions here. Nothing: the window did not say yet.
    extensions: Option<Vec<Carried>>,
    /// What the engine here was told last. Nothing: this line to it heard nothing of it.
    told: Option<Vec<Carried>>,
    /// What took the place of something on this computer, as the engine has it.
    swaps: Vec<Swapped>,
    /// Settings that the engine waited for, and that are set.
    set: Vec<Uuid>,
    /// What is being put back, by its number, and with which computer.
    undoes: Vec<(u64, String)>,
    compares: Vec<differs::Compares>,
    /// Something of it can be another one.
    pub news: bool,
}

fn arrives(kind: Carries, key: &str, id: Option<Uuid>, why: Option<String>) -> Arrived {
    Arrived { kind, key: key.into(), id, why, waits: false, swap: None }
}

/// With it goes what the person gave it here since, and that is nowhere else.
fn given(it: &Server) -> Option<String> {
    let lacks = matches!(&it.works, Works::No(why) if lacks_key(why));
    let why = match () {
        () if it.login == Some(Login::Saved) => "you've signed in to it here",
        () if !it.keys.is_empty() && !lacks => "you've added a key for it here",
        () => return None,
    };
    Some(why.into())
}

impl Desk {
    /// What there is on this other computer of theirs. Nothing comes with it, and what is on its way goes on. `pressed`: the
    /// person wants to know it, and hears it also when nothing is new or when it goes wrong.
    pub fn carry_from(&mut self, road: &str, fits: Fits, pressed: bool) {
        let home = here(self);
        let from = self.own_computers().into_iter().find(|(at, it)| it.road == Some(road) && Some(*at) != home);
        let Some((home, (at, _))) = home.zip(from) else { return };
        let from = self.nick(at);
        self.carry.fits = fits;
        let stays = |it: &Carrying| match it.is {
            Is::Comes | Is::Waits => true,
            Is::Came => !pressed,
            _ => false,
        };
        if self.carrying(road).is_some_and(stays) {
            return;
        }
        let ask = Get::Carry(AskCarry::From { road: road.into() });
        let looks = (!self.away(home)).then(|| self.ask(home, Asked::Carry, ask));
        let all = &mut self.carry.there;
        let at = all.iter().position(|it| it.road == road).unwrap_or_else(|| {
            all.push(Carrying { road: road.into(), ..Carrying::default() });
            all.len() - 1
        });
        let it = &mut all[at];
        (it.from, it.looks, it.pressed) = (from, looks, pressed);
        if it.is != Is::There {
            (it.is, it.lines) = (Is::Looks, vec![]);
        }
        if looks.is_none() && (pressed || it.is == Is::Looks) {
            it.is = Is::No(words::ENGINE_AWAY.into());
        }
        self.show(Show::Control);
    }

    pub fn carrying(&self, road: &str) -> Option<&Carrying> {
        self.carry.there.iter().find(|it| it.road == road)
    }

    /// It would come with the one press.
    pub fn carry_is_new(&self, line: &Line) -> bool {
        line.can() && !line.more && !self.carry.settled.contains(&line.settled())
    }

    /// What would come from there with the one press: each by its name, or how many of a kind.
    pub fn carry_new(&self, road: &str) -> Vec<String> {
        self.carrying(road).map_or(vec![], |it| what(&it.of(|it| self.carry_is_new(it))))
    }

    /// What is said of this computer in one line. None: nothing is new there, or nobody knows, and nobody asked.
    pub fn carry_line(&self, road: &str) -> Option<Says> {
        let it = self.carrying(road)?;
        let (_, place) = self.own_computers().into_iter().find(|(_, it)| it.road == Some(road))?;
        let (came, left) = (it.of(|it| it.came == Some(Ok(()))), it.of(|it| it.ticked && it.came.is_none()));
        let failed = it.of(|it| it.went_wrong().is_some());
        let differs = |all: &[&Line]| all.iter().any(|it| it.here.is_some());
        let (words, next) = match &it.is {
            Is::Looks | Is::No(_) if !it.pressed => return None,
            Is::Looks => ("Searching".into(), None),
            Is::No(why) => (why.clone(), Some(Next::Again)),
            // Nobody can bring it now.
            Is::There if place.reach == Reach::Away => return None,
            Is::There if self.carry_differs(road) > 0 => return self.differs_says(it),
            Is::There => match self.carry_new(road) {
                new if !new.is_empty() => (words::and(new), Some(Next::Bring)),
                _ if it.pressed => ("Nothing new".into(), None),
                _ => return None,
            },
            Is::Comes if differs(&left) => {
                let words = format!("Syncing {} with {}", names(&left), it.from);
                return Some(Says { words, next: None, whole: true });
            }
            Is::Comes => (format!("Importing {}", names(&left)), None),
            Is::Waits => {
                let rest = it.of(of_engine);
                let (differs, rest) = (differs(&rest), format!("{} when {} is back online", names(&rest), it.from));
                let words = match (came.is_empty(), differs) {
                    (true, true) => format!("Syncing {rest}"),
                    (true, false) => format!("Importing {rest}"),
                    (false, true) => format!("Synced {}, syncing {rest}", names(&came)),
                    (false, false) => format!("Imported {}, importing {rest}", names(&came)),
                };
                return Some(Says { words, next: Some(Next::Cancel), whole: differs });
            }
            Is::Came if failed.is_empty() && differs(&came) => {
                let back = it.undoes.then_some(Next::Back);
                return Some(Says { words: Self::differs_came(it), next: back, whole: true });
            }
            Is::Came if failed.is_empty() => {
                (format!("Imported {}", names(&came)), self.carried(road).map(|_| Next::Back))
            }
            Is::Came if came.is_empty() => (wrong(&failed), Some(Next::Again)),
            Is::Came if differs(&came) => {
                let words = format!("{}. {}", Self::differs_came(it), wrong(&failed));
                return Some(Says { words, next: Some(Next::Again), whole: true });
            }
            Is::Came => (format!("Imported {}. {}", names(&came), wrong(&failed)), Some(Next::Again)),
        };
        Some(Says { words, next, whole: false })
    }

    /// What these lines say is in front of somebody, by a clock in seconds.
    pub fn carry_reads(&mut self, now: f64) {
        for it in self.carry.there.iter_mut().filter(|it| it.is == Is::Came) {
            it.read.get_or_insert(now);
        }
    }

    /// Nobody looks at it any more. What is on its way goes on, and what came while nobody looked is still to be read.
    pub fn carry_seen(&mut self, now: f64) {
        self.carry.there.retain(|it| match it.is {
            Is::Came => it.read.is_none_or(|since| now - since < READS),
            Is::No(_) => false,
            _ => true,
        });
        self.carry.there.iter_mut().for_each(|it| (it.pressed, it.read) = (false, None));
        self.show(Show::Control);
    }

    /// The person wants no more of what waits for this computer. It is offered as before. An extension comes from its maker, and
    /// goes on.
    pub fn carry_shut(&mut self, road: &str) {
        let Some(at) = self.carry.there.iter().position(|it| it.road == road && it.is == Is::Waits) else { return };
        let it = &mut self.carry.there[at];
        it.lines.iter_mut().filter(|it| of_engine(it)).for_each(|it| it.ticked = false);
        it.is = Is::Comes;
        self.carry_ends(at);
        let it = &mut self.carry.there[at];
        if it.is == Is::Came {
            it.is = Is::There;
        }
        self.show(Show::Control);
    }

    /// The person does not want these. No other computer offers them either. Of what both have each keeps its own.
    pub fn carry_leaves(&mut self, road: &str, all: Vec<Ticked>) {
        let (both, new): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.over.is_some());
        self.keeps_both(road, both);
        self.settles(new.into_iter().map(|it| (it.kind, it.key)));
        self.show(Show::Control);
    }

    fn settles(&mut self, all: impl IntoIterator<Item = Settled>) {
        let had = self.carry.settled.len();
        self.carry.settled.extend(all);
        if self.carry.settled.len() > had {
            let bytes = serde_json::to_vec(&self.carry.settled).unwrap_or_default();
            self.outs.push(Out::Keep { name: SETTLED.into(), bytes: Some(bytes), now: true });
        }
    }

    pub(crate) fn read_settled(&mut self, bytes: &[u8]) -> bool {
        serde_json::from_slice(bytes).map(|all| self.carry.settled = all).is_ok()
    }

    /// Another window of this computer settled these. Gives all of them.
    pub(crate) fn settled_too(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.carry.settled.extend(serde_json::from_slice::<BTreeSet<Settled>>(bytes).unwrap_or_default());
        self.show(Show::Control);
        serde_json::to_vec(&self.carry.settled).unwrap_or_default()
    }

    fn carry_one(&self, one: Coming, seen: &[Line]) -> Option<Line> {
        let Coming { mut it, mut beside, mut here, decided } = one;
        if beside == Beside::Same || seen.iter().any(|had| had.is(it.kind, &it.key)) {
            return None;
        }
        if beside == Beside::Missing && it.kind == Carries::Extension {
            let fits = &self.carry.fits;
            if !fits.extends {
                beside = Beside::Stays("Extensions don't work on this computer".into());
            } else if !fits.offers.contains(&it.name) {
                beside = Beside::Stays("Not offered in this version of Nova. Add it from its file".into());
            }
        }
        let mut more = false;
        if it.kind == Carries::Setting {
            let to = it.value.clone().unwrap_or_default();
            if let Some(own) = self.setting(&it.key).filter(|own| is_own(own.key)) {
                it.name = own.whole();
            }
            let knows = self.knows_setting(&it.key, &to);
            if !knows && !matches!(beside, Beside::Stays(_)) {
                beside = Beside::Stays("This version of Nova doesn't have this setting".into());
            }
            more = opens(&it.key, &to);
            // No press for many lets agents do more, on neither of the two.
            let may = |it: &Carried| opens(&it.key, it.value.as_deref().unwrap_or_default());
            here = here.filter(|here| knows && !more && !may(here));
        }
        let mut line = Line { it, beside, here, stays: Stays::Both, decided, ticked: false, more, came: None };
        line.stays = self.carry_proposes(&line);
        Some(line)
    }

    fn knows_setting(&self, key: &str, to: &str) -> bool {
        let own = self.setting(key).filter(|own| is_own(own.key));
        own.is_some_and(|own| {
            own.all.iter().any(|it| it.0 == to)
                || own.key == SEARCH && is_plain(to)
                || own.key == GLASS && crate::settings::tint(to).is_some()
        })
    }

    pub(crate) fn carry_got(&mut self, id: u64, got: Result<Got, No>) {
        let got = match got {
            Ok(Got::Carry(it)) => Ok(it),
            Ok(_) => Err("Update Nova on this computer first".into()),
            Err(no) => Err(no.words),
        };
        let all = &self.carry.there;
        if let Ok(GotCarry::Swaps(all)) = got {
            self.swaps_came(all);
        } else if let Some(at) = self.carry.undoes.iter().position(|it| it.0 == id) {
            let (_, road) = self.carry.undoes.remove(at);
            let got = got.and_then(|it| if let GotCarry::Undone(all) = it { Ok(all) } else { Err(MISSED.into()) });
            self.swaps_undone(&road, got);
        } else if let Some(it) = self.carry.compares.iter_mut().find(|it| it.asked == id) {
            it.got = Some(got.and_then(|it| if let GotCarry::Words(all) = it { Ok(all) } else { Err(MISSED.into()) }));
        } else if let Some(at) = all.iter().position(|it| it.looks == Some(id)) {
            self.carry_looked(at, got);
        } else if let Some(at) = all.iter().position(|it| it.is == Is::Comes && it.asked == id) {
            self.carry_answered(at, got);
        } else {
            return;
        }
        self.show(Show::Control);
    }

    fn carry_looked(&mut self, at: usize, got: Result<GotCarry, String>) {
        self.carry.there[at].looks = None;
        // The person pressed meanwhile, and what they read then is what comes.
        if !matches!(self.carry.there[at].is, Is::Looks | Is::There) {
            return;
        }
        let why = match got {
            Ok(GotCarry::There(all)) => {
                let here = all.iter().filter(|it| matches!(it.beside, Beside::Same | Beside::Other(_)));
                let here: Vec<_> = here.map(|it| (it.it.kind, it.it.key.clone())).collect();
                let mut lines: Vec<Line> = vec![];
                for one in all {
                    lines.extend(self.carry_one(one, &lines));
                }
                // The settings stand as on their page.
                lines.sort_by_cached_key(|it| {
                    let place = OWN.iter().position(|key| *key == it.it.key).unwrap_or(OWN.len());
                    let place = if it.it.kind == Carries::Setting { place } else { 0 };
                    (it.head(), place, it.it.name.to_lowercase())
                });
                let it = &mut self.carry.there[at];
                (it.is, it.lines) = (Is::There, lines);
                return self.settles(here);
            }
            Ok(_) => "Update Nova on this computer first".into(),
            Err(why) => why,
        };
        let it = &mut self.carry.there[at];
        // What was known stays true for somebody who did not ask.
        if it.pressed || it.is == Is::Looks {
            it.is = Is::No(why);
        }
    }

    fn carry_answered(&mut self, at: usize, got: Result<GotCarry, String>) {
        match got {
            Ok(GotCarry::Came(all)) => {
                let waits = all.iter().any(|it| it.waits);
                all.into_iter().filter(|it| !it.waits).for_each(|it| self.comes(at, it, None));
                let it = &mut self.carry.there[at];
                if waits && it.is == Is::Comes {
                    (it.is, it.gone, it.asked_at) = (Is::Waits, false, self.now);
                } else {
                    self.no_more_comes(at, MISSED);
                }
            }
            got => self.no_more_comes(at, &got.err().unwrap_or_else(|| MISSED.into())),
        }
        self.lists_again();
    }

    /// What came or went is in the lists of this computer now.
    fn lists_again(&mut self) {
        self.ask_server(AskServer::Plugins);
        let projects: Vec<_> = self.skills.keys().copied().collect();
        projects.into_iter().for_each(|it| self.refresh_skills(it));
    }

    /// The engine said all that it will say. What it was asked for and did not name is not here.
    fn no_more_comes(&mut self, at: usize, why: &str) {
        let all = self.carry.there[at].lines.iter_mut().filter(|it| of_engine(it));
        all.for_each(|it| it.came = Some(Err(why.into())));
        self.carry_ends(at);
    }

    /// Another engine is at this computer now, and it was not asked. The same one is asked again by the link.
    pub(crate) fn carry_lost(&mut self, h: usize) {
        if here(self) != Some(h) {
            return;
        }
        (self.carry.told, self.carry.news) = (None, true);
        self.carry.undoes.clear();
        self.carry.compares.iter_mut().for_each(|it| it.got = Some(Err(BROKE.into())));
        for at in 0..self.carry.there.len() {
            let it = &mut self.carry.there[at];
            if it.looks.take().is_some() && (it.pressed || it.is == Is::Looks) {
                it.is = Is::No(BROKE.into());
            }
            if it.is == Is::Comes && matches!(self.asked.get(&it.asked), Some((_, Asked::Carry))) {
                self.no_more_comes(at, BROKE);
            }
            self.show(Show::Control);
        }
    }

    /// What stands under the name of one of them, before it comes.
    pub fn carry_says(&self, of: &Carrying, line: &Line) -> String {
        let it = &line.it;
        let sets = |to: &str| {
            let setting = self.setting(&it.key);
            let says = |to: &str| setting.as_ref().map_or_else(String::new, |own| begins_large(own.says(to)));
            let now = setting.as_ref().map(|it| it.now.clone()).unwrap_or_default();
            format!("Here: {}. {}: {}.", says(&now), of.from, says(to))
        };
        match (&line.beside, it.value.as_deref()) {
            (Beside::Stays(why), _) => why.clone(),
            (_, Some(to)) => sets(to),
            (Beside::Missing, None) if !it.wants.is_empty() => "Needs its key here".into(),
            (Beside::Missing, None) if it.signs_in => "Sign in here afterwards".into(),
            (Beside::Missing, None) => nova_model::first_line(&it.about).into(),
            (Beside::Same | Beside::Other(_), None) => "Different here".into(),
        }
    }

    /// The one press: what is new there, or what the person `picked` as they saw it. Gives the extensions that the window gets
    /// from their makers, and whether each is on over there: the window says of each what came of it.
    pub fn carry_bring(&mut self, road: &str, picked: Option<&[Ticked]>) -> Vec<(String, bool)> {
        let Some(home) = here(self) else { return vec![] };
        let at = self.carry.there.iter().position(|it| it.road == road && matches!(it.is, Is::There | Is::Came));
        let Some(at) = at else { return vec![] };
        self.says_what_changed(at, picked.unwrap_or_default());
        // With which of the two stays, for what both have.
        let comes = |it: &Line| match picked {
            None => (self.carry_is_new(it) || it.differs()).then_some(it.stays),
            Some(all) => {
                let one = all.iter().find(|one| (it.can() || it.here.is_some()) && it.is_what(one))?;
                Some(one.over.as_ref().map_or(it.stays, |over| over.stays))
            }
        };
        let ticked: Vec<_> = self.carry.there[at].lines.iter().map(comes).collect();
        if ticked.iter().all(Option::is_none) {
            return vec![];
        }
        let from = (0..self.hosts.len()).find(|at| self.hosts[*at].road.as_deref() == Some(road));
        let from = from.and_then(|at| self.hosts[at].id).unwrap_or_else(|| HostId(Uuid::nil()));
        let it = &mut self.carry.there[at];
        (it.is, it.undoes) = (Is::Comes, false);
        it.press = Some(Brought { from, at: self.now, all: vec![] });
        for (it, stays) in it.lines.iter_mut().zip(ticked) {
            (it.ticked, it.came, it.stays) = (stays.is_some(), None, stays.unwrap_or(it.stays));
        }
        // Of what both have the engine sees to all.
        let ticked: Vec<_> =
            it.lines.iter().filter(|it| it.ticked && it.here.is_none()).map(|it| it.it.clone()).collect();
        let of = |kind: Carries| ticked.iter().filter(move |it| it.kind == kind);
        for it in of(Carries::Setting) {
            let (was, to) = (self.setting(&it.key).map(|it| it.now), it.value.clone().unwrap_or_default());
            let why = (!self.set(&it.key, &to)).then(|| "Couldn't change this setting here".into());
            let set = was.zip(self.setting(&it.key).map(|it| it.now));
            self.comes(at, arrives(it.kind, &it.key, None, why), set);
        }
        self.asks_to_bring(at, home);
        self.carry_ends(at);
        self.show(Show::Control);
        of(Carries::Extension).map(|it| (it.name.clone(), !it.off)).collect()
    }

    /// What is another one there by now is not what they said yes to. What is here since is no news.
    fn says_what_changed(&mut self, at: usize, picked: &[Ticked]) {
        let it = &self.carry.there[at];
        let other = |one: &&Ticked| {
            let now = it.lines.iter().find(|it| it.is(one.kind, &one.key));
            now.map_or_else(|| !self.carry.settled.contains(&(one.kind, one.key.clone())), |it| !it.is_what(one))
        };
        let name = |one: &Ticked| {
            let now = it.lines.iter().find(|it| it.is(one.kind, &one.key));
            now.map_or_else(|| one.key.clone(), |it| it.it.name.clone())
        };
        let all: Vec<_> = picked.iter().filter(other).map(name).collect();
        if !all.is_empty() {
            let were = if all.len() == 1 { "wasn't" } else { "weren't" };
            let says = format!("{} changed on {} since you looked and {were} imported.", named(all), it.from);
            self.say_note(&says);
        }
    }

    /// What of it has not come yet and is for the engine, each as the person saw it.
    fn asks_to_bring(&mut self, at: usize, home: usize) {
        let it = &self.carry.there[at];
        let all: Vec<_> = it.lines.iter().filter(|it| of_engine(it)).map(Line::tick).collect();
        if !all.is_empty() {
            let ask = AskCarry::Bring { road: it.road.clone(), all };
            self.carry.there[at].asked = self.ask(home, Asked::Carry, Get::Carry(ask));
        }
    }

    /// The yes stands for what waits. So it comes as soon as that computer is back.
    pub(crate) fn carry_goes_on(&mut self) {
        for at in 0..self.carry.there.len() {
            if self.carry.there[at].is == Is::Waits {
                self.carry_resumes(at);
            }
        }
    }

    fn carry_resumes(&mut self, at: usize) {
        let it = &self.carry.there[at];
        let h = self.hosts.iter().position(|host| host.road.as_deref() == Some(&it.road));
        // One that takes this computer no more is not away, and says why.
        let refuses = h.map_or(Some("That computer was removed from Nova".to_owned()), |h| {
            self.hosts[h].refused().then(|| nova_model::NO_ENTRY.to_owned())
        });
        if let Some(why) = refuses {
            self.no_more_comes(at, &why);
            return self.show(Show::Control);
        }
        match h.map(|h| self.hosts[h].reach == Reach::Here) {
            None => return,
            Some(false) => return self.carry.there[at].gone = true,
            Some(true) if it.gone || self.now - it.asked_at >= AGAIN => {}
            Some(true) => return,
        }
        let Some(home) = here(self).filter(|h| self.hosts[*h].reach == Reach::Here) else { return };
        self.carry.there[at].is = Is::Comes;
        self.asks_to_bring(at, home);
        self.show(Show::Control);
    }

    /// What came of one of them, for the press at this computer. The window says it of an extension.
    pub fn carry_came(&mut self, road: &str, kind: Carries, key: &str, id: Option<Uuid>, why: Option<String>) {
        let Some(at) = self.carry.there.iter().position(|it| it.road == road) else { return };
        self.comes(at, arrives(kind, key, id, why), None);
        self.carry_ends(at);
        self.show(Show::Control);
    }

    /// `set`: of a setting that only the other computer had.
    fn comes(&mut self, at: usize, came: Arrived, set: Option<(String, String)>) {
        let Arrived { kind, key, id, why, swap, .. } = came;
        let it = &mut self.carry.there[at];
        let Some(line) = it.lines.iter_mut().find(|it| it.is(kind, &key) && it.ticked && it.came.is_none()) else {
            return;
        };
        if let Some(why) = why {
            return line.came = Some(Err(why));
        }
        line.came = Some(Ok(()));
        if line.here.is_some() && line.stays == Stays::Both {
            line.decided = true;
            return;
        }
        line.beside = Beside::Same;
        let stamp = (kind == Carries::Skill).then_some(line.it.stamp);
        let swap = swap.map(|id| Swap { id, there: line.stays == Stays::Here });
        let one = One { kind, key: key.clone(), name: line.it.name.clone(), id, set, stamp, swap };
        // What was the same by then took the place of nothing.
        if line.here.is_none() || one.swap.is_some() {
            it.undoes = true;
            it.press.iter_mut().for_each(|press| press.all.push(one.clone()));
        }
        // At once, for the window can end before the last of them is here.
        self.keep_carried();
        self.settles([(kind, key)]);
    }

    fn carry_ends(&mut self, at: usize) {
        let it = &mut self.carry.there[at];
        if it.lines.iter().any(|it| it.ticked && it.came.is_none()) {
            return;
        }
        (it.is, it.read) = (Is::Came, None);
        self.carry.brought.extend(it.press.take().filter(|it| !it.all.is_empty()));
        self.keep_carried();
    }

    fn keep_carried(&mut self) {
        let since = self.now - KEPT;
        self.carry.brought.retain(|it| it.at > since);
        let comes = self.carry.there.iter().filter_map(|it| it.press.as_ref());
        let all: Vec<_> = self.carry.brought.iter().chain(comes).cloned().collect();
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

    /// Takes away what came with the last press. What the person made their own since stays, and says so. `extensions`: those that
    /// are here, for the window has them. Gives the ones that it has to take away.
    pub fn carry_back(&mut self, road: &str, extensions: &[Uuid]) -> Vec<Uuid> {
        let Some(home) = here(self).filter(|h| !self.away(*h)) else {
            self.say_note(&format!("{}. Try again", words::ENGINE_AWAY));
            return vec![];
        };
        let Some(at) = self.last_carried(road) else { return vec![] };
        // The engine takes skills away for a project, also those that all have. A new computer has none so far.
        let project = self.usual_space(home).unwrap_or(NOWHERE);
        let (mut gone, mut skills, mut stays, mut takes) = (vec![], vec![], vec![], vec![]);
        // What took the place of something stays written down until the engine has it back.
        let press = &mut self.carry.brought[at];
        let (swaps, new): (Vec<_>, Vec<_>) =
            std::mem::take(&mut press.all).into_iter().partition(|it| it.swap.is_some());
        let (there, own): (Vec<_>, Vec<_>) = swaps.iter().filter_map(|it| it.swap.clone()).partition(|it| it.there);
        if swaps.is_empty() {
            self.carry.brought.remove(at);
        } else {
            press.all = swaps;
            let ids = |all: Vec<Swap>| all.into_iter().map(|it| it.id).collect();
            self.takes_over_back(home, road.into(), ids(own), ids(there));
        }
        for One { kind, key, name, id, set, stamp, .. } in new {
            let why = match (kind, id) {
                (Carries::Extension, Some(id)) if extensions.contains(&id) => {
                    takes.push(id);
                    None
                }
                (Carries::Setting, _) => match set.filter(|it| self.setting(&key).is_some_and(|now| now.now == it.1)) {
                    Some((was, _)) => {
                        self.set(&key, &was);
                        None
                    }
                    None => Some("you changed it here".into()),
                },
                (Carries::Skill, _) => {
                    skills.push((self.takes_skill(home, project, SkillId::Home(key), name.clone(), stamp), name));
                    continue;
                }
                (Carries::Plugin, Some(id)) if !self.plugins_known || self.plugins.iter().any(|it| it.id == id) => {
                    let own = self.plugins.iter().find(|had| had.id == id).map_or(&[][..], |had| &had.servers);
                    let why = own.iter().filter_map(|it| self.server(*it)).find_map(given);
                    if why.is_none() {
                        self.ask_server(AskServer::RemovePlugin { id });
                    }
                    why
                }
                (Carries::Service, Some(id)) if let Some(why) = self.server(ServerId(id)).map(given) => {
                    if why.is_none() {
                        self.do_server(DoServer::Drop { id: ServerId(id) });
                    }
                    why
                }
                // The person took it away themselves since. One of that name that is here now is theirs.
                _ => continue,
            };
            match why {
                Some(why) => stays.push((name, why)),
                None => gone.push(name),
            }
        }
        for (name, why) in stays {
            self.say_note(&format!("{name} wasn't removed: {why}."));
        }
        let from = self.hosts.iter().position(|it| it.road.as_deref() == Some(road));
        let from = from.map(|at| self.nick(at)).unwrap_or_default();
        self.carry.goes.push(Goes { road: road.into(), from, gone, skills });
        self.says_what_went();
        self.keep_carried();
        // The next press is on its way, and has nothing to do with this one.
        self.carry.there.retain(|it| it.road != road || matches!(it.is, Is::Comes | Is::Waits));
        self.show(Show::Control);
        takes
    }

    /// The engine put it aside, or left it where it is. Why it did that it says itself.
    pub(crate) fn carry_put_aside(&mut self, id: SkillGoneId, done: bool) {
        for it in &mut self.carry.goes {
            if let Some(at) = it.skills.iter().position(|it| it.0 == id) {
                let (_, name) = it.skills.remove(at);
                it.gone.extend(done.then_some(name));
            }
        }
        let went: Vec<_> = self.carry.goes.iter().filter(|it| it.skills.is_empty()).map(|it| it.road.clone()).collect();
        self.says_what_went();
        // A look from before found it here still.
        for road in went {
            let knows = self.carrying(&road).filter(|it| matches!(it.is, Is::Looks | Is::There));
            if let Some(pressed) = knows.map(|it| it.pressed) {
                self.carry_from(&road, self.carry.fits.clone(), pressed);
            }
        }
    }

    fn says_what_went(&mut self) {
        let all = std::mem::take(&mut self.carry.goes).into_iter();
        let (whole, rest): (Vec<_>, Vec<_>) = all.partition(|it| it.skills.is_empty());
        self.carry.goes = rest;
        for Goes { from, gone, .. } in whole.into_iter().filter(|it| !it.gone.is_empty()) {
            let is = if gone.len() == 1 { "was" } else { "were" };
            self.say_note(&format!("{} {is} removed here. Still on {from}.", named(gone)));
        }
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
        if self.carry.told.is_none() {
            self.asks_swaps();
        }
        if self.carry.told.as_ref() != Some(&all) {
            self.ask(home, Asked::CarryTold, Get::Carry(AskCarry::Has(all.clone())));
            self.carry.told = Some(all);
        }
        self.says_it_is_set(home);
    }
}
