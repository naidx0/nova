//! A link to a repository, a pull request or an issue that somebody put into a box: one line over it says what that would be
//! here, and one press gets it. That one is on its way says its act, and how far it is the engine, so both are there after a
//! start of the window too.

use crate::{Asked, Desk, Reach, Show, View, words};
use nova_model::{
    Act, Get, Got, Ms, No, NoCode, Outcome, ThingId, WorkspaceId,
    repos::{RepoGoes, RepoLink, RepoPart, RepoPlace},
};
use std::collections::HashMap;

/// How often it is asked how far one is that is on its way.
const LOOKS: Ms = 500;

/// All by the link as it stands in the box.
#[derive(Default)]
pub(crate) struct Repos {
    places: HashMap<String, RepoPlace>,
    /// Why it did not come, the last time.
    no: HashMap<String, String>,
    looks: Option<Ms>,
}

/// What the line over a box says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoLine {
    /// "acme/shop"
    pub name: String,
    pub says: String,
    pub is: RepoIs,
    /// It did not work, and `says` is why.
    pub failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoIs {
    /// It cannot be had where this box is.
    Not,
    /// Nobody said yet where such projects go.
    Asks,
    /// It is known where it goes.
    Ready,
    /// It lies here already.
    There,
    /// So much of it is here, of a hundred.
    Goes(u8),
}

impl Desk {
    /// The box holds a link to one and nothing else.
    fn repo_in(&self, thing: ThingId) -> Option<(String, RepoLink)> {
        let paper = self.paper(thing);
        let link = RepoLink::of(paper.text).filter(|_| paper.files.is_empty())?;
        let own = self.company(thing).is_none() && !self.is_for_page(thing);
        own.then(|| (paper.text.trim().to_owned(), link))
    }

    /// The act that nobody answered yet.
    fn repo_goes(&self, link: &str) -> Option<WorkspaceId> {
        self.slips.values().flat_map(|it| &it.acts).filter(|it| !it.done).find_map(|it| match &it.act {
            Act::BringRepo { id, link: of, .. } if of == link => Some(*id),
            _ => None,
        })
    }

    pub fn repo_line(&self, thing: ThingId) -> Option<RepoLine> {
        let (text, link) = self.repo_in(thing)?;
        let whole = link.address.strip_suffix(".git").unwrap_or(&link.address);
        let name = whole.rsplit([':', '/']).take(2).collect::<Vec<_>>();
        let name = name.into_iter().rev().collect::<Vec<_>>().join("/");
        let line = |says: String, is| Some(RepoLine { name: name.clone(), says, is, failed: false });
        if self.host_for(thing) != self.home() {
            return line("Only on this computer yet".into(), RepoIs::Not);
        }
        let place = self.repos.places.get(&text);
        let going = self.repo_goes(&text).is_some();
        // Another window may have begun it. Then it is on its way in this one too.
        if let Some(far) = place.and_then(|it| it.goes).map(|it| it.far).or(going.then_some(0)) {
            let says = if far > 0 { format!("On its way, {far}%") } else { "On its way".into() };
            return line(says, RepoIs::Goes(far));
        }
        let place = place?;
        let what = match link.part {
            RepoPart::Whole => String::new(),
            RepoPart::Pull(it) => format!("Pull request {it}, "),
            RepoPart::Issue(it) => format!("Issue {it}, "),
        };
        let folder = place.folder.as_deref().map(words::short_path);
        let (says, is) = match (folder, place.there) {
            (Some(at), true) => (format!("{what}is in {at}"), RepoIs::There),
            (Some(at), false) => (format!("{what}goes into {at}"), RepoIs::Ready),
            (None, _) => (format!("{what}as a project of yours"), RepoIs::Asks),
        };
        let says = says[..1].to_uppercase() + &says[1..];
        match self.repos.no.get(&text) {
            Some(why) => Some(RepoLine { name, says: why.clone(), is, failed: true }),
            None => line(says, is),
        }
    }

    /// Asks this computer where it lies or would lie. That only looks at the disk.
    pub(crate) fn ask_repo(&mut self, thing: ThingId) {
        let h = self.home();
        let Some((link, _)) = self.repo_in(thing).filter(|_| self.host_for(thing) == h) else { return };
        self.ask_link(link);
    }

    fn ask_link(&mut self, link: String) {
        let h = self.home();
        let asks = self.asked.values().any(|(_, it)| matches!(it, Asked::Repo(of) if *of == link));
        if !asks && self.hosts.get(h).is_some_and(|it| it.reach == Reach::Here) {
            let into = self.taste.repos_in.clone();
            self.ask(h, Asked::Repo(link.clone()), Get::Repo { link, into });
        }
    }

    pub(crate) fn repo_came(&mut self, link: String, got: Result<Got, No>) {
        match got {
            Ok(Got::Repo(it)) => {
                if it.goes.is_some() {
                    self.repos.looks = Some(self.now + LOOKS);
                }
                self.repos.places.insert(link.clone(), it);
            }
            // The folder for them is gone, so it is asked for again.
            Err(no) if no.code == NoCode::Invalid && self.taste.repos_in.take().is_some() => {
                self.stale = true;
                self.ask_link(link.clone());
            }
            _ => _ = self.repos.places.remove(&link),
        }
        self.show_repo(&link);
    }

    /// The boxes in which this link stands.
    fn boxes_with(&self, link: &str) -> Vec<ThingId> {
        self.slips.iter().filter(|(_, it)| it.text.trim() == link).map(|(about, _)| ThingId(*about)).collect()
    }

    fn show_repo(&mut self, link: &str) {
        self.boxes_with(link).into_iter().for_each(|it| self.show(Show::Box(it)));
    }

    pub(crate) fn repos_due(&self) -> Option<Ms> {
        self.repos.looks
    }

    /// How far are those that are on their way?
    pub(crate) fn look_at_repos(&mut self) {
        if self.repos.looks.take_if(|at| *at <= self.now).is_none() {
            return;
        }
        let goes = |(link, it): &(&String, &RepoPlace)| it.goes.is_some() || self.repo_goes(link).is_some();
        let all: Vec<_> = self.repos.places.iter().filter(goes).map(|it| it.0.clone()).collect();
        all.into_iter().for_each(|it| self.ask_link(it));
    }

    /// Where projects that come by a link go from now on.
    pub fn repos_go_into(&mut self, folder: &str) {
        self.taste.repos_in = Some(folder.into());
        self.stale = true;
        let all: Vec<_> = self.repos.places.keys().cloned().collect();
        all.into_iter().for_each(|it| self.ask_link(it));
    }

    /// The folder in which they go, once somebody chose it.
    pub fn repos_in(&self) -> Option<&str> {
        self.taste.repos_in.as_deref()
    }

    /// The person pressed. The engine gets it, or opens what is there.
    pub fn bring_repo(&mut self, thing: ThingId) {
        let Some((link, _)) = self.repo_in(thing) else { return };
        let into = self.taste.repos_in.clone();
        if self.repo_goes(&link).is_some() || self.host_for(thing) != self.home() {
            return;
        }
        // One that is a project already needs no folder. The one above it is as good as any.
        let there = self.repos.places.get(&link).filter(|it| it.there).and_then(|it| it.folder.as_deref());
        let above = || Some(std::path::Path::new(there?).parent()?.to_string_lossy().into_owned());
        let Some(into) = into.or_else(above) else { return };
        let (id, new, pick) =
            (WorkspaceId(self.luck.id(self.now)), ThingId(self.luck.id(self.now)), self.pick_of(thing));
        self.repos.no.remove(&link);
        self.repos.looks = Some(self.now + LOOKS);
        self.act_on(self.home(), id.0, Act::BringRepo { id, thing: new, pick, link: link.clone(), into });
        self.show_repo(&link);
    }

    pub fn stop_repo(&mut self, thing: ThingId) {
        let Some((link, _)) = self.repo_in(thing) else { return };
        let there = self.repos.places.get(&link).and_then(|it| it.goes);
        if let Some(id) = self.repo_goes(&link).or_else(|| there.map(|RepoGoes { id, .. }| id)) {
            self.act_on(self.home(), id.0, Act::StopRepo { id });
        }
    }

    /// The new session stands where the link was, or in a tab of its own when that box is one of a session.
    pub(crate) fn repo_done(&mut self, new: ThingId, link: String, outcome: Outcome) {
        if let Some(it) = self.repos.places.get_mut(&link) {
            it.goes = None;
        }
        let boxes = self.boxes_with(&link);
        match outcome {
            Outcome::Ok => {
                self.repos.places.remove(&link);
                let empty = boxes.iter().copied().find(|it| self.places.holds(View::New(*it)));
                if let Some(it) = empty {
                    let slip = self.slip(it);
                    let (group, rights) = (slip.group.take(), slip.rights.take());
                    self.throw_away(it);
                    self.places.becomes(View::New(it), View::Thing(new));
                    if group.is_some() {
                        self.act_on(self.home(), new.0, Act::Group { id: new, group });
                    }
                    if rights.is_some() {
                        self.act_on(self.home(), new.0, Act::RightsHere { thing: new, rights });
                    }
                } else if !boxes.is_empty() {
                    self.go(View::Thing(new));
                }
                boxes.iter().filter(|it| Some(**it) != empty).for_each(|it| self.typed(*it, ""));
                if boxes.is_empty() {
                    // They went on to something else meanwhile, so nothing comes in front of that.
                    let name = RepoLink::of(&link).map_or_else(|| link.clone(), |it| it.name);
                    self.say_note(&format!("{name} is a project now"));
                } else if RepoLink::of(&link).is_some_and(|it| matches!(it.part, RepoPart::Pull(_))) {
                    self.go(View::Changes(new));
                    self.go(View::Thing(new));
                }
            }
            // The person stopped it, and knows that.
            Outcome::No(no) if no.code == NoCode::Late => self.ask_link(link.clone()),
            Outcome::No(no) => {
                self.ask_link(link.clone());
                self.repos.no.insert(link.clone(), no.words);
            }
        }
        self.show_repo(&link);
    }
}
