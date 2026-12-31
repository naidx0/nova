//! One press here brings the other computers of the person to the newest Nova, too. Each fetches it by itself. This one goes
//! last, because its window closes for that. What is still to come lies on the disk: this window can close meanwhile, and a
//! computer that is away gets it when it is back.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use nova_desk::{HERE, Reach, words};
use nova_link::{Follows, Stands};
use nova_model::{Beside, HowNew, beside};
use nova_road::{Control, EndpointId};
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, NodeId, ui};
use tokio::runtime::{Builder, Runtime};

use super::place::{self, Line, Look};
use super::{Said, change, checks};
use crate::nova::{Nova, Post};
use crate::press::press;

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
    windows: Vec<Post>,
}

static BOTH: Mutex<Both> = Mutex::new(Both { wish: None, runs: vec![], work: None, windows: vec![] });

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
        follows.brings(false);
        let mut stands = follows.stands.clone();
        work.spawn(async move {
            while stands.changed().await.is_ok() {
                both().windows.iter().for_each(|it| it.send(news));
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
    Some(nova_link::follow(control.road(road.parse().ok()?)))
}

/// In a test all other computers are made up.
#[cfg(test)]
use super::both_tests::follows;

/// From now on this window shows it.
pub fn shown(nova: &Nova) {
    both().windows.push(nova.post());
}

/// The computers that this one may use, by their roads. What was pressed before this window opened goes on, but not at one
/// that is no longer connected.
pub fn knows(nova: &Nova, control: &Control, mine: &[String]) {
    _ = (nova, control, mine);
}

/// Something is new at one of them, or here. Every window hears it, and only the first finds something to do.
pub fn news(nova: &mut Nova) {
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
        // Written before: the window that opens next must not go again.
        if goes && (ready || !looks) {
            both.wishes(&nova.data, |wish| wish.this = false);
        }
        // All is well, and then nothing is said.
        if both.wish.as_ref().is_none_or(|it| !it.this) && both.runs.iter().all(|it| it.follows.is_none()) {
            both.runs.retain(|it| !it.is_well());
        }
        goes && ready
    };
    // Whoever asks for it is drawn again.
    nova.my::<Said>();
    if goes {
        change(nova);
    }
}

/// Another computer that is not on the newest that is known.
pub(super) struct Behind {
    pub name: String,
    pub road: String,
    pub here: bool,
    /// It has an older one than this window, and not only than the one that is ready.
    pub older: bool,
    /// The two no longer understand each other.
    pub strange: bool,
}

fn behind(nova: &Nova) -> Vec<Behind> {
    let mine = place::mine();
    let newest = if let Line::Ready(ready) = nova.see::<Said>().line { ready.max(mine) } else { mine };
    let is_older = |it: &str, than: nova_setup::Version| beside(it, &than.whole()) == Beside::Older;
    let all = nova.desk.own_computers().into_iter();
    all.filter_map(|(_, it)| {
        let road = it.road.filter(|road| *road != HERE && road.parse::<EndpointId>().is_ok())?;
        let theirs = it.version?;
        (it.strange || is_older(theirs, newest)).then(|| Behind {
            name: it.name.into(),
            road: road.into(),
            here: it.reach != Reach::Away || it.strange,
            older: is_older(theirs, mine),
            strange: it.strange,
        })
    })
    .collect()
}

/// Whether a press changes this computer, too. Which of two that do not understand each other is the older one nobody knows.
fn takes_part(nova: &Nova, all: &[Behind]) -> bool {
    let ready = matches!(nova.see::<Said>().line, Line::Ready(_));
    place::looks() == Some(true) && (ready || all.iter().any(|it| it.strange))
}

/// The one press.
fn begins(nova: &mut Nova) {
    let all = behind(nova);
    let this = takes_part(nova, &all);
    let control = match Control::of(&nova.data) {
        Ok(control) => control,
        Err(why) => return nova.tell(format!("Nova could not ask them: {why}.")),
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

/// What stands there before the press: what is so, what happens where, and the button.
pub(super) struct Offer {
    pub words: String,
    pub under: String,
    pub button: &'static str,
}

pub(super) fn offer(all: &[Behind], this: bool, many: usize) -> Option<Offer> {
    _ = (all, this, many);
    None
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
            Self::Finish => "Finish now",
            Self::Cancel => "Cancel",
        }
    }
}

/// `here`: this window talks with it or just begins to, so it is not away, whatever the other line says.
pub(super) fn tells(stands: &Stands, here: bool) -> Tells {
    _ = (stands, here);
    Tells::default()
}

/// In the settings, under how this Nova stands. Nothing when all of them are on the newest.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    _ = (doc, nova);
    at
}
