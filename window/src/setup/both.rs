//! One press here brings the other computers of the person to the newest Nova, too. Each fetches it by itself. This one goes
//! last, because its window closes for that. What is still to come lies on the disk: this window can close meanwhile, and a
//! computer that is away gets it when it is back.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use nova_desk::{HERE, Reach, words};
use nova_link::{Follows, Stands};
use nova_model::{Beside, HowNew, Ms, Newest, beside};
use nova_road::{Control, EndpointId};
use nova_setup::Version;
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, NodeId, ui};
use tokio::runtime::{Builder, Runtime};

use super::place::{self, Line, Look};
use super::{Said, change, checks};
use crate::nova::{Nova, Post, now};
use crate::over;
use crate::press::press;

/// The person wants it, and nothing is cut off.
pub(super) const PRESSED: Newest = Newest { begins: true, now: false };

pub(super) const FILE: &str = "update-all";

/// What the person pressed and what has not come yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Wish {
    /// By their roads.
    others: Vec<String>,
    /// This one goes when nothing moves at the others any more.
    this: bool,
}

/// One for the whole program, whichever window was pressed in.
#[derive(Default)]
pub(super) struct Both {
    /// Nothing before the file was read.
    wish: Option<Wish>,
    runs: Vec<Run>,
    work: Option<Runtime>,
    /// Those that show it.
    windows: Vec<Shows>,
    /// This computer goes with the next quiet moment.
    waits: bool,
    /// Somebody looks again when the last press is long enough ago.
    looks: bool,
}

/// One window of this program. All of them close when this computer changes over.
struct Shows {
    /// Which one, and whether it is the small one.
    is: (u32, bool),
    post: Post,
    /// Something is open over its talk.
    covered: bool,
    /// When somebody last pressed or typed there.
    hand: Ms,
}

/// So long nobody pressed or typed anywhere before this computer goes: it can be hours after the press, and a window does not
/// close in the middle of a word.
const QUIET: Ms = 10_000;

/// A look is as good as a new one for so long.
const LOOKED: Ms = 60_000;

static BOTH: Mutex<Both> =
    Mutex::new(Both { wish: None, runs: vec![], work: None, windows: vec![], waits: false, looks: false });

pub(super) fn both() -> MutexGuard<'static, Both> {
    BOTH.lock().unwrap_or_else(|e| e.into_inner())
}

/// One other computer after a press.
struct Run {
    road: String,
    /// Nothing once it is over there.
    follows: Option<Follows>,
    stands: Stands,
}

impl Run {
    /// This computer does not wait for it. One that is away can take days.
    fn rests(&self) -> bool {
        self.follows.is_none() || matches!(self.stands, Stands::Away | Stands::NotBack)
    }

    fn is_well(&self) -> bool {
        matches!(&self.stands, Stands::Says(it) if it.far == HowNew::Newest)
    }

    /// It goes on, or another press would change nothing there.
    fn is_told(&self) -> bool {
        let cannot = matches!(&self.stands, Stands::Says(it) if it.far == HowNew::Cannot);
        self.follows.is_some() || self.stands == Stands::Old || cannot || self.is_well()
    }
}

impl Wish {
    fn read(data: &Path) -> Self {
        std::fs::read(data.join(FILE)).ok().and_then(|it| serde_json::from_slice(&it).ok()).unwrap_or_default()
    }

    fn keep(&self, data: &Path) {
        let file = data.join(FILE);
        let kept = if *self == Self::default() {
            std::fs::remove_file(file)
                .or_else(|why| if why.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(why) })
        } else {
            serde_json::to_vec(self).map_err(Into::into).and_then(|it| nova_first::whole(&file, &it))
        };
        if let Err(why) = kept {
            eprintln!("{why}");
        }
    }
}

impl Both {
    fn tell(&self, does: fn(&mut Nova)) {
        self.windows.iter().for_each(|it| it.post.send(does));
    }

    /// How long it still takes until the moment is quiet. Nothing while something is open over a talk.
    fn quiet_in(&self, open: &[u32]) -> Option<Ms> {
        let covers = |it: &Shows| it.covered && !it.is.1 && open.contains(&it.is.0);
        let last = self.windows.iter().map(|it| it.hand).max().unwrap_or_default();
        // A clock that was put back makes nobody wait for longer than that.
        (!self.windows.iter().any(covers)).then(|| (last + QUIET - now()).clamp(0, QUIET))
    }

    /// As after a start of the program.
    #[cfg(test)]
    pub fn forgets(&mut self) {
        (self.wish, self.runs) = (None, vec![]);
    }

    /// Nothing moves at the others any more.
    #[cfg(test)]
    pub fn others_rest(&self) -> bool {
        self.runs.iter().all(Run::rests)
    }

    /// Changes what is still to come, and keeps it.
    fn wishes(&mut self, data: &Path, change: impl FnOnce(&mut Wish)) {
        let had = self.wish.get_or_insert_with(|| Wish::read(data));
        let mut new = had.clone();
        change(&mut new);
        if new != *had {
            new.keep(data);
            *had = new;
        }
    }

    /// Tells this computer, or tells it once more.
    fn starts(&mut self, control: &Control, road: &str) {
        let run = self.runs.iter_mut().find(|it| it.road == road);
        if let Some(Run { follows: Some(follows), .. }) = &run {
            return follows.brings(false);
        }
        if self.work.is_none() {
            self.work = Builder::new_multi_thread().worker_threads(1).enable_all().build().ok();
        }
        let Some(work) = &self.work else { return };
        let _here = work.enter();
        let Some(follows) = follows(control, road) else { return };
        let mut stands = follows.stands.clone();
        work.spawn(async move {
            while stands.changed().await.is_ok() {
                both().tell(news);
            }
        });
        let new = Run { road: road.into(), follows: Some(follows), stands: Stands::Dials };
        match run {
            Some(run) => *run = new,
            None => self.runs.push(new),
        }
    }
}

#[cfg(not(test))]
fn follows(control: &Control, road: &str) -> Option<Follows> {
    Some(nova_link::follow(control.road(road.parse().ok()?), PRESSED))
}

/// In a test all other computers are made up.
#[cfg(test)]
use super::both_tests::follows;

/// From now on this window shows it.
pub fn shown(nova: &Nova) {
    let is = (nova.no, nova.small);
    let mut both = both();
    both.windows.retain(|it| it.is != is);
    both.windows.push(Shows { is, post: nova.post(), covered: nova.is_covered(), hand: hand(nova) });
}

/// When somebody last pressed or typed in this window. What is typed in a web page no window hears, so while one has the
/// keyboard it counts when anybody last touched this computer.
fn hand(nova: &Nova) -> Ms {
    if nova.desk.is_in_page() { nova.hand.max(now() - crate::alerts::idle()) } else { nova.hand }
}

/// Before each picture, and when nobody sees the window: whether this computer can go now.
pub fn turn(nova: &mut Nova) {
    let is = (nova.no, nova.small);
    let quiet = {
        let mut both = both();
        if let Some(it) = both.windows.iter_mut().find(|it| it.is == is) {
            (it.covered, it.hand) = (nova.is_covered(), hand(nova));
        }
        if !both.waits {
            return;
        }
        let left = both.quiet_in(&open(nova));
        // What is open is closed with a press, and that looks again.
        if let Some(left) = left.filter(|it| *it > 0 && !both.looks) {
            both.looks = true;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(left.unsigned_abs()));
                let mut both = self::both();
                both.looks = false;
                both.tell(turn);
            });
        }
        left == Some(0)
    };
    if quiet {
        news(nova);
    }
}

/// The large windows that are there.
fn open(nova: &Nova) -> Vec<u32> {
    over::there(nova).1.into_iter().chain([nova.no]).collect()
}

/// The computers that this one may use, by their roads. What was pressed before this window opened goes on, but not at one
/// that is no longer connected.
pub fn knows(nova: &Nova, control: &Control, mine: &[String]) {
    let mut both = both();
    both.wishes(&nova.data, |wish| wish.others.retain(|it| mine.contains(it)));
    both.runs.retain(|it| mine.contains(&it.road));
    let others = both.wish.as_ref().map(|it| it.others.clone()).unwrap_or_default();
    for road in others {
        if !both.runs.iter().any(|it| it.road == road) {
            both.starts(control, &road);
        }
    }
}

/// Something is new at one of them, or here. Every window hears it, and only the first finds something to do.
pub fn news(nova: &mut Nova) {
    let still = behind(nova);
    let goes = {
        let mut both = both();
        let mut over = vec![];
        for run in &mut both.runs {
            let Some(follows) = &run.follows else { continue };
            run.stands = follows.stands.borrow().clone();
            let ends = match &run.stands {
                Stands::Says(it) => it.far.is_over(),
                Stands::Old => true,
                _ => false,
            };
            if ends {
                run.follows = None;
                over.push(run.road.clone());
            }
        }
        both.wishes(&nova.data, |wish| wish.others.retain(|it| !over.contains(it)));
        let goes = both.wish.as_ref().is_some_and(|it| it.this) && both.runs.iter().all(Run::rests);
        let said = nova.see::<Said>();
        // Nothing before the first look, which comes by itself.
        let looks = place::looks() == Some(true) && matches!(said.look, Look::Not | Look::Looks | Look::Comes(..));
        let ready = matches!(said.line, Line::Ready(_));
        let goes_now = goes && ready && both.quiet_in(&open(nova)) == Some(0);
        both.waits = goes && ready && !goes_now;
        // Written before: the window that opens next must not go again.
        if goes_now || goes && !ready && !looks {
            both.wishes(&nova.data, |wish| wish.this = false);
        }
        // All is well, and then nothing is said. One that has the newest there is and is older than this one keeps its line.
        if both.wish.as_ref().is_none_or(|it| !it.this) && both.runs.iter().all(|it| it.follows.is_none()) {
            both.runs.retain(|run| !run.is_well() || still.iter().any(|it| it.road == run.road));
        }
        goes_now
    };
    // Whoever asks for it is drawn again.
    nova.my::<Said>();
    if goes {
        change(nova);
    }
}

/// The newest that is known: what one of the computers of the person has, or what is ready here.
pub(super) fn newest(nova: &Nova) -> Version {
    let ready = if let Line::Ready(ready) = nova.see::<Said>().line { Some(ready) } else { None };
    let all = nova.desk.own_computers().into_iter().filter_map(|(_, it)| it.version?.parse::<Version>().ok());
    all.chain(ready).fold(place::mine(), Version::max)
}

/// Another computer that is not on the newest that is known.
pub(super) struct Behind {
    pub name: String,
    pub road: String,
    pub here: bool,
    /// The two no longer understand each other.
    pub strange: bool,
}

fn behind(nova: &Nova) -> Vec<Behind> {
    let newest = newest(nova);
    let is_older = |it: &str, than: Version| beside(it, &than.whole()) == Beside::Older;
    let all = nova.desk.own_computers().into_iter();
    all.filter_map(|(_, it)| {
        let road = it.road.filter(|road| *road != HERE && road.parse::<EndpointId>().is_ok())?;
        let theirs = it.version?;
        (it.strange || is_older(theirs, newest)).then(|| Behind {
            name: it.name.into(),
            road: road.into(),
            here: it.reach != Reach::Away || it.strange,
            strange: it.strange,
        })
    })
    .collect()
}

/// Another one is newer than this one, and a look can bring that here. Who just looked and found nothing is asked for no more.
fn is_behind(nova: &Nova) -> bool {
    let said = nova.see::<Said>();
    let looked = matches!(said.look, Look::Looked(then) if now() - then < LOOKED);
    newest(nova) > place::mine() && !matches!(said.line, Line::Ready(_)) && !looked
}

/// Whether a press changes this computer, too. Which of two that do not understand each other is the older one nobody knows.
fn takes_part(nova: &Nova, all: &[Behind]) -> bool {
    let ready = matches!(nova.see::<Said>().line, Line::Ready(_));
    place::looks() == Some(true) && (ready || is_behind(nova) || all.iter().any(|it| it.strange))
}

/// The one press.
fn begins(nova: &mut Nova) {
    let all = behind(nova);
    let this = takes_part(nova, &all);
    let control = match Control::of(&nova.data) {
        Ok(control) => control,
        Err(why) => return nova.tell(format!("Nova couldn't reach them: {why}.")),
    };
    {
        let mut both = both();
        both.wishes(&nova.data, |wish| {
            wish.this |= this;
            wish.others.extend(
                all.iter().filter(|it| !wish.others.contains(&it.road)).map(|it| it.road.clone()).collect::<Vec<_>>(),
            );
        });
        both.runs.retain(|it| it.follows.is_some());
        all.iter().for_each(|it| both.starts(&control, &it.road));
    }
    if this && !matches!(nova.see::<Said>().line, Line::Ready(_)) {
        checks(nova);
    }
    news(nova);
}

fn does(nova: &mut Nova, road: &str, what: Does) {
    {
        let mut both = both();
        match what {
            Does::Finish => {
                if let Some(Run { follows: Some(follows), .. }) = both.runs.iter().find(|it| it.road == road) {
                    follows.hurries();
                }
            }
            Does::Cancel => {
                both.runs.retain(|it| it.road != road);
                both.wishes(&nova.data, |wish| wish.others.retain(|it| it != road));
            }
        }
    }
    news(nova);
}

/// What stands over the lines of two or more before the press: what is so, what happens, and the button.
pub(super) struct Offer {
    pub words: String,
    pub under: String,
    pub button: &'static str,
}

/// Which they are is said in the line of each.
pub(super) fn offer(all: &[Behind], this: bool, many: usize) -> Offer {
    let older = all.len() + usize::from(this);
    let strange: Vec<_> = all.iter().filter(|it| it.strange).map(|it| it.name.clone()).collect();
    let (who, button) = match (older == many, many) {
        (true, 2) => ("Both".into(), "Update both"),
        (true, _) => ("All".into(), "Update all"),
        _ => (older.to_string(), "Update them"),
    };
    let words = if strange.is_empty() {
        format!("{who} computers have an older version of Nova")
    } else {
        format!("Nova on {} has an incompatible version", words::and(strange))
    };
    let later = all.iter().filter(|it| !it.here).count();
    let mut under = match later {
        0 => "They will be updated now".to_owned(),
        later if later == older => "They will be updated when they're back online".into(),
        _ => "They will be updated now, or when they're back online".into(),
    };
    if this {
        under += ". This computer is updated last";
    }
    Offer { words, under, button }
}

/// Of the one that is older, in its own line: what its press cannot do at once.
fn alone(it: &Behind) -> Option<&'static str> {
    match (it.here, it.strange) {
        (false, _) => Some("Updates when it's back online"),
        (_, true) => Some("Incompatible version"),
        _ => None,
    }
}

/// The same press in the line of this computer, when only this one is older than another of them.
pub(super) fn is_for_this(nova: &Nova) -> bool {
    let all = behind(nova);
    all.is_empty() && is_behind(nova) && takes_part(nova, &all)
}

pub(super) fn button(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    ui!(retain doc, at => <button id="update-all" class="act" on:click={press(begins)}>{words}</button>)
}

/// What another computer has: "Nova 0.0.13", and behind it how that is beside the newest, when they differ.
fn has(theirs: Option<&str>, away: bool, newest: Version, looked: bool, alike: bool) -> String {
    let Some(theirs) = theirs else { return "Version unknown".into() };
    let short = theirs.parse::<Version>().map_or_else(|()| theirs.to_owned(), |it| it.to_string());
    let seen = if away { " when last online" } else { "" };
    let is = match beside(theirs, &newest.whole()) {
        _ if alike => "",
        Beside::Older => ", older",
        // Without a look nobody knows whether there is a newer one still.
        _ if looked => ", up to date",
        _ if newest > place::mine() => ", newer than here",
        _ => "",
    };
    format!("Nova {short}{seen}{is}")
}

/// How it stands at one of them.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Tells {
    pub words: String,
    /// The whole of it, under the pointer.
    pub tip: Option<String>,
    pub does: Option<Does>,
}

/// The one press beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Does {
    /// What it waits for is cut off.
    Finish,
    /// It is still to come, and does not come any more.
    Cancel,
}

impl Does {
    pub fn word(self) -> &'static str {
        match self {
            Self::Finish => "Update now",
            Self::Cancel => "Cancel",
        }
    }
}

/// `here`: this window talks with it or just begins to, so it is not away, whatever the other line says.
pub(super) fn tells(stands: &Stands, here: bool) -> Tells {
    let say = |words: &str| Tells { words: words.into(), ..Tells::default() };
    let far = match stands {
        Stands::Dials => return say("Connecting"),
        Stands::Away if here => return say("Connecting"),
        Stands::Away => return Tells { does: Some(Does::Cancel), ..say("Updates when it's back online") },
        Stands::NotBack => return say("Restarting to update"),
        Stands::Old => return say("Nova is too old there to update from here. Update it on that computer once"),
        Stands::Says(it) => &it.far,
    };
    // As it stands everywhere else.
    let short = |it: &str| it.parse::<Version>().map_or_else(|()| it.to_owned(), |it| it.to_string());
    match far {
        HowNew::Rests | HowNew::Looks => say("Checking"),
        HowNew::Getting { version, percent } => say(&format!("Downloading {}, {percent}%", short(version))),
        HowNew::Waits { sessions, terminals, .. } => {
            let many = |n: usize, one: &str| match n {
                0 => None,
                1 => Some(format!("1 {one}")),
                n => Some(format!("{n} {one}s")),
            };
            let terminals = many(*terminals as usize, "terminal");
            let named = if sessions.len() > 2 { 1 } else { sessions.len() };
            let more = (sessions.len() > named).then(|| format!("{} more", sessions.len() - named));
            let all: Vec<_> = sessions[..named].iter().cloned().chain(more).chain(terminals.clone()).collect();
            if all.is_empty() {
                return say("Finishing the update");
            }
            let whole = words::and(sessions.iter().cloned().chain(terminals).collect());
            let tip = Some(format!("Waiting for {whole}. Updating now stops that."));
            Tells { words: format!("Waiting for {}", words::and(all)), tip, does: Some(Does::Finish) }
        }
        HowNew::Changes { version } | HowNew::Opens { version } => say(&format!("Updating to {}", short(version))),
        HowNew::Newest => say("Up to date"),
        HowNew::Bad { version } => {
            say(&format!("{} didn't start there, so the previous version is back", short(version)))
        }
        HowNew::Unread { version } => {
            say(&format!("{} can't open the data there. Nothing was stopped", short(version)))
        }
        HowNew::NoRoom => say("The disk there is full. Free up space, then try again"),
        HowNew::Away => say("Couldn't check for updates there. Nova tries again automatically"),
        HowNew::Refused { why } => {
            Tells { tip: Some(why.clone()), ..say("The update failed there. Nova tries again automatically") }
        }
        HowNew::Off => say("Updates are off there. Turn them on in its settings"),
        HowNew::Cannot => say("That copy can't update itself. Download the latest version there"),
        HowNew::Other => say("Continues there"),
    }
}

/// In the settings: which Nova each of the other computers has, how it stands there after a press, and the one press that makes
/// them all the same.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = behind(nova);
    let here = nova_desk::connected::here(&nova.desk);
    let others: Vec<_> = nova.desk.own_computers().into_iter().filter(|it| Some(it.0) != here).map(|it| it.1).collect();
    let (runs, last): (Vec<_>, _) = {
        let both = both();
        let moves = both.runs.iter().any(|it| it.follows.is_some());
        let shown = both.runs.iter().filter(|run| moves || !run.is_well() || all.iter().any(|it| it.road == run.road));
        let lines = shown.filter_map(|run| {
            let it = others.iter().find(|it| it.road == Some(run.road.as_str()))?;
            Some((run.road.clone(), tells(&run.stands, it.reach != Reach::Away), run.is_told()))
        });
        (lines.collect(), both.wish.as_ref().is_some_and(|it| it.this))
    };
    let (mine, newest) = (place::mine(), newest(nova));
    let same = |it: &&str| beside(it, &mine.whole()) == Beside::Same;
    let alike = others.iter().all(|it| it.version.as_ref().is_some_and(same));
    let said = nova.see::<Said>();
    let looked = matches!(said.look, Look::Looked(_)) || matches!(said.line, Line::Ready(_));
    // One that cannot be told is not offered once more.
    let left: Vec<_> = all.into_iter().filter(|it| !runs.iter().any(|run| run.0 == it.road && run.2)).collect();
    let this = takes_part(nova, &left);
    let one = if let ([one], false) = (&left[..], this || last) { Some(one) } else { None };
    let offer =
        (left.len() + usize::from(this) > 1 && !left.is_empty() && !last).then(|| offer(&left, this, others.len() + 1));
    let well = alike && left.is_empty() && !others.is_empty() && newest == mine;
    let lines: Vec<_> = others
        .iter()
        .enumerate()
        .map(|(n, it)| {
            let run = runs.iter().find(|run| Some(run.0.as_str()) == it.road);
            let away = it.reach == Reach::Away && !it.strange;
            (
                it.road.map_or_else(|| n.to_string(), Into::into),
                it.name,
                has(it.version, away, newest, looked, alike),
                one.filter(|one| it.road == Some(one.road.as_str())),
                run,
            )
        })
        .collect();
    ui!(retain doc, at =>
        <div class="update-others" role="status">
            if well { <div class="settings-line settings-told update-well"><span>{format!("All on {mine}{}", if looked { ", up to date" } else { "" })}</span></div> }
            for it in offer, key = it.button {
                <div class="settings-line settings-told">
                    <span>{&it.words}<span class="settings-about">{&it.under}</span></span>
                    {|doc: &mut Document, at| button(doc, at, it.button)}
                </div>
            }
            for (road, name, has, older, run) in lines, key = road.clone() {
                <div class="settings-line settings-told update-one" class:update-runs={run.is_some()}>
                    <span>{name}<span class="settings-about update-has">{&has}</span>
                        if let Some(words) = older.and_then(alone) { <span class="settings-about update-then">{words}</span> }
                        if let Some((_, it, _)) = run { <span class="settings-about update-state" title={it.tip.clone()}>{&it.words}</span> }
                    </span>
                    for what in run.and_then(|it| it.1.does), key = what.word() { <button class="act update-other" on:click={press({ let road = road.clone(); move |n| does(n, &road, what) })}>{what.word()}</button> }
                    if older.is_some() { {|doc: &mut Document, at| button(doc, at, "Update")} }
                </div>
            }
            if last { <div class="settings-line settings-told update-last"><span>"This computer"<span class="settings-about">"Updated last"</span></span></div> }
        </div>
    )
}
