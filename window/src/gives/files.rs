//! Files in the hand: what lies in an answer or stands in a change, and what somebody brings from outside the window. In a box
//! they are what the plus puts there. Nothing is opened or run.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use nova_desk::words;
use nova_model::ThingId;
use stencil_math::Vec2;
use stencil_ui::{Document, NodeId, ui};

use super::{Below, GONE, HOLD_STILL, IN_ROOM, Over, Plate, To, is_over, is_settled, is_there, lies_there, refuses};
use super::{at_side, begins, in_pane, moving, opens_beside, says, says_row, talks};
use crate::files;
use crate::nova::Nova;
use crate::start::Icon;
use crate::table::{self, Does, Place, Taken, What};
use crate::talk::{given, projects};

pub struct Files {
    /// Empty as long as they are outside: a system says before only how many there are.
    all: RefCell<Vec<PathBuf>>,
    many: usize,
    /// On whose computer they are, when that is another one.
    far: Option<ThingId>,
    /// The session whose answer names it, and how. From outside: none.
    from: Option<(ThingId, String)>,
}

/// The same files for another window.
#[derive(Clone)]
pub struct Parcel {
    all: Vec<PathBuf>,
    far: Option<ThingId>,
    from: Option<(ThingId, String)>,
}

impl From<Parcel> for Files {
    fn from(it: Parcel) -> Self {
        Self { many: it.all.len(), all: it.all.into(), far: it.far, from: it.from }
    }
}

impl Files {
    /// What this link of that session names, when it is a file and there.
    pub fn of(nova: &Nova, from: ThingId, link: &str) -> Option<Self> {
        let here = nova.desk.is_here(from);
        let path = if here {
            // As the system writes it, or the same file by another way in would be a second one.
            files::find(nova, from, link).filter(|it| it.exists())?.components().collect()
        } else {
            let path = words::file_link(link).0;
            // As that computer writes it: what is whole on a PC is not on a Mac.
            let whole =
                path.starts_with('/') || matches!(path.as_bytes(), [d, b':', b'/', ..] if d.is_ascii_alphabetic());
            whole.then_some(path)?.into()
        };
        Some(Self { all: vec![path].into(), many: 1, far: (!here).then_some(from), from: Some((from, link.into())) })
    }

    /// So many that somebody brings from outside.
    pub fn outside(many: usize) -> Self {
        Self { all: RefCell::default(), many, far: None, from: None }
    }

    /// They are let go, and now one knows which.
    pub fn are(&self, all: Vec<PathBuf>) {
        *self.all.borrow_mut() = all;
    }

    /// The name of one that is known, else how many there are.
    fn what(&self) -> String {
        let all = self.all.borrow();
        match (&all[..], self.many) {
            ([one], _) => one.file_name().unwrap_or(one.as_os_str()).to_string_lossy().into_owned(),
            (_, many) => format!("{many} {}", if many == 1 { "item" } else { "items" }),
        }
    }

    fn new_session(&self) -> String {
        match (&self.all.borrow()[..], self.many) {
            ([one], _) if given::is_picture(&one.to_string_lossy()) => "New session with this picture".into(),
            ([_], _) => "New session with this file".into(),
            (_, 1) => "New session with this".into(),
            (_, many) => format!("New session with these {many}"),
        }
    }
}

impl Taken for Files {
    fn sign(&self, doc: &mut Document, at: NodeId, _: &Nova) -> NodeId {
        let all = self.all.borrow();
        let path = all.first().map(|it| it.to_string_lossy());
        let icon =
            path.map_or(Icon::FileText, |it| if given::is_picture(&it) { Icon::Image } else { given::icon(&it) });
        ui!(retain doc, at => <span class="logo"><i:{icon}/></span>)
    }

    fn name(&self) -> String {
        self.what()
    }

    fn many(&self) -> usize {
        self.many
    }

    fn parcel(&self) -> Option<super::Parcel> {
        let (all, far, from) = (self.all.borrow().clone(), self.far, self.from.clone());
        Some(super::Parcel::Files(Parcel { all, far, from })).filter(|_| self.many > 0)
    }

    fn over(&self, nova: &Nova, at: &Below, was: Option<&Over>) -> Option<Over> {
        let row = "lands gives-light over-row";
        let (place, whose, light) = match at {
            Below::Box(thing, r) => (Place::Box, Some(*thing), *r),
            Below::Nova(r) => (Place::Row, nova.desk.nova(), *r),
            Below::Line(thing, r) => (Place::Row, Some(*thing), *r),
            Below::New(r) | Below::Empty(r) => (Place::Empty, None, *r),
            Below::Group(_, r) => (Place::Group, None, *r),
            Below::Fold(r) => return Some(is_over(nova, To::List, HOLD_STILL.into(), *r, row, was)),
            Below::Tabs(r) if self.from.is_some() => (Place::Tabs, None, *r),
            Below::Pane(id, x, r) => {
                let it = in_pane(nova, *id, *x, *r, self.from.is_some())?;
                // Its own talk is everywhere around it, and there only the box takes it.
                it.1.is_none_or(|thing| self.from.as_ref().is_none_or(|it| it.0 != thing)).then_some(it)?
            }
            Below::Tabs(_) | Below::Place(..) => return None,
        };
        match table::does(What::Page, place) {
            Does::Gives => {
                let thing = whose.filter(|it| talks(nova, *it))?;
                let away =
                    self.far.filter(|from| !nova.desk.on_one_computer(*from, thing)).map(|_| "On another computer");
                Some(match refuses(nova, thing).or(away) {
                    Some(why) => is_over(nova, To::No, why.into(), light, row, was),
                    None if place == Place::Box => {
                        is_over(nova, To::Box(thing), says(nova, thing), light, IN_ROOM, was)
                    }
                    None => is_over(nova, To::Line(thing), says_row(nova, thing), light, row, was),
                })
            }
            // A new session begins here, and what is elsewhere it could not read.
            Does::Begins if self.far.is_none() => {
                let (to, says) = match at {
                    Below::Group(name, _) => (To::New(Some(name.clone())), format!("New session in {name}")),
                    _ => (To::New(None), self.new_session()),
                };
                Some(Over { empty: matches!(at, Below::Empty(_)), ..is_over(nova, to, says, light, row, was) })
            }
            Does::Tab => Some(is_over(nova, To::Tab, "Open as a tab".into(), light, row, was)),
            Does::Beside => {
                let Below::Pane(id, x, r) = at else { return None };
                let (to, says) = at_side(*id, *x, *r);
                Some(is_over(nova, to, says, light, "lands gives-light in-pane", was))
            }
            Does::Begins | Does::Sorts => None,
        }
    }

    fn lands(self: Rc<Self>, nova: &mut Nova, to: To, plate: Vec2) -> bool {
        let mut all = self.all.borrow().clone();
        if all.is_empty() {
            return false;
        }
        // Somebody can have deleted it meanwhile. What lies on another computer says that one.
        all.retain(|it| self.far.is_some() || it.exists());
        if all.is_empty() {
            nova.tell(format!("{} {} not there any more.", self.what(), if self.many == 1 { "is" } else { "are" }));
            return false;
        }
        match to {
            To::Box(thing) | To::Line(thing) if !is_there(nova, thing) => {
                nova.tell(GONE);
                return false;
            }
            To::Box(thing) => self.puts(nova, thing, all, true, None, plate),
            To::Line(thing) => self.puts(nova, thing, all, false, None, plate),
            // As over the rest of the window: an empty tab in front works there from now on, whatever is written in it.
            To::New(None) if matches!(&all[..], [one] if one.is_dir()) => projects::tossed(nova, all),
            To::New(group) => {
                let Some((thing, began)) = begins(nova, group) else { return false };
                match &all[..] {
                    // A session with a folder works in it.
                    [one] if one.is_dir() => projects::begin(nova, thing, one),
                    _ => self.puts(nova, thing, all, true, began, plate),
                }
            }
            To::Tab => self.opens(nova, true),
            // From another computer it comes later, and then it opens beside its talk by itself.
            To::Beside(..) if self.far.is_some() => self.opens(nova, false),
            To::Beside(pane, side) => opens_beside(nova, pane, side, |n| self.opens(n, true)),
            To::List | To::No | To::Place(_) => return false,
        }
        true
    }
}

impl Files {
    fn opens(&self, nova: &mut Nova, alone: bool) {
        if let Some((from, link)) = &self.from {
            files::open(nova, *from, link, alone);
        }
    }

    fn puts(
        &self,
        nova: &mut Nova,
        thing: ThingId,
        all: Vec<PathBuf>,
        goes: bool,
        began: Option<super::Began>,
        plate: Vec2,
    ) {
        let had = nova.desk.paper(thing).files.len();
        if self.far.is_some() {
            given::lies_there(nova, thing, all)
        } else {
            given::put(nova, thing, all)
        }
        if nova.desk.paper(thing).files.len() == had && given::coming(nova, thing) > 0 {
            // They go to another computer first, or Nova looks into them.
            if !goes && is_settled(nova, thing) {
                nova.act(|d| d.settle(thing, false));
            }
            return nova.tell(says(nova, thing).replacen("Give", "Given", 1));
        }
        nova.my::<Plate>().0 = Some(plate).filter(|it| *it != Vec2::ZERO);
        lies_there(nova, thing, had, goes, began);
        nova.my::<Plate>().0 = None;
    }
}

/// The button went down on what names a file of this session.
pub fn takes(doc: &mut Document, ev: &stencil_ui::Event, node: NodeId, from: ThingId, link: String) {
    moving::taken_at(doc, ev, node, move |nova| Some(Rc::new(Files::of(nova, from, &link)?)));
}
