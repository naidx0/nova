//! Who helps, wherever it stands: the icon of whoever makes the agent that it runs in, in the colour of that one and with nothing
//! round it. A small sign at its foot says how it stands. Of several one lies over the other, and an edge along its own shape, in
//! the colour of the row, parts the two.

use std::f32::consts::TAU;
use std::sync::LazyLock;

use nova_desk::{Absent, Far, Sign, words};
use nova_model::{Fares, ThingId};
use stencil_math::Affine2;
use stencil_ui::gfx::{FillRule, Paint, Path, PathBuilder, Vec2};
use stencil_ui::{Document, ExitTransition, NodeId, PaintCx, Painted, css::Property, ui};

use super::cells::{EARLY, LAP, next};
use super::{small, under};
use crate::marks;
use crate::start::Icon;

/// How one that helps stands, as far as its sign says that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Only its name is said, or its step is still to come.
    Named,
    Works,
    /// Nothing was heard of it for a while.
    Rests,
    /// For a command, for room or for its own helpers.
    Waits,
    Limit,
    /// For the person.
    Asks,
    /// And the person has not seen that yet.
    Done,
    Seen,
    Failed,
    Stopped,
    /// With its computer.
    Asleep,
    /// Its computer only does not answer. Nobody knows whether that sleeps, so it has no small sign.
    Silent,
}

/// The small sign at its foot.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Small {
    /// An arc that goes round.
    Runs,
    Is(Icon),
}

impl Stands {
    /// All that is different from one to the next: its class, the small sign with the class of that, and the words for it. Those
    /// stand under the pointer, and whoever hears a pile hears them.
    const fn looks(self) -> (&'static str, Option<(&'static str, Small)>, &'static str) {
        match self {
            Self::Named => ("who-named", None, ""),
            Self::Works => ("works", Some(("runs", Small::Runs)), words::AT_WORK),
            Self::Rests => ("rests", None, "Quiet"),
            Self::Waits => ("waits", Some(("held", Small::Is(Icon::SmallWaits))), "Waiting"),
            Self::Limit => ("limit", Some(("held", Small::Is(Icon::SmallLimit))), words::AT_ITS_LIMIT),
            Self::Asks => ("asks", Some(("needs", Small::Is(Icon::SmallAsks))), "Needs you"),
            Self::Done => ("done", Some(("sign-done", Small::Is(Icon::SmallDone))), "Done, unread"),
            Self::Seen => ("seen", Some(("sign-seen", Small::Is(Icon::SmallDone))), "Done"),
            Self::Failed => ("failed", Some(("sign-wrong", Small::Is(Icon::SmallWrong))), "Failed"),
            Self::Stopped => ("stopped", Some(("sign-stopped", Small::Is(Icon::SmallStopped))), "Stopped"),
            Self::Asleep => ("asleep", Some(("sleeps", Small::Is(Icon::Away))), words::COMPUTER_AWAY),
            Self::Silent => ("asleep", None, words::COMPUTER_SILENT),
        }
    }

    pub const fn says(self) -> &'static str {
        self.looks().2
    }

    /// With its computer, as far as anybody knows.
    pub fn gone(it: &Absent) -> Self {
        if it.silent { Self::Silent } else { Self::Asleep }
    }
}

impl From<Fares> for Stands {
    fn from(it: Fares) -> Self {
        match it {
            Fares::Needs => Self::Asks,
            Fares::Stopped { failed: true } => Self::Failed,
            Fares::Stopped { failed: false } | Fares::Aside => Self::Stopped,
            Fares::Quiet => Self::Rests,
            Fares::Works => Self::Works,
            Fares::Waits => Self::Waits,
            Fares::Done => Self::Seen,
        }
    }
}

impl Stands {
    /// As far as it is new to the person: a list of ten that are over is not ten green marks.
    pub fn told(self, new: bool) -> Self {
        match self {
            Self::Done | Self::Seen if new => Self::Done,
            Self::Done => Self::Seen,
            it => it,
        }
    }
}

impl From<Far> for Stands {
    fn from(it: Far) -> Self {
        match it {
            Far::ToCome => Self::Named,
            Far::Works => Self::Works,
            Far::Waits => Self::Asks,
            Far::Done => Self::Done,
            Far::Stopped => Self::Failed,
            Far::Limit => Self::Limit,
        }
    }
}

impl From<Sign> for Stands {
    fn from(it: Sign) -> Self {
        match it {
            Sign::Works(_) => Self::Works,
            Sign::NeedsYou => Self::Asks,
            Sign::New => Self::Done,
            Sign::Stopped => Self::Failed,
            Sign::Waits => Self::Waits,
            Sign::Limit => Self::Limit,
            Sign::None | Sign::Seen => Self::Named,
        }
    }
}

/// How it stood when it was drawn last, and whether that changed while it stood there.
struct Stood(Stands, bool);

/// The sign of one that runs in this agent. Of one that nobody makes an icon for here, or that is not known yet, it is that of a
/// session. Nobody hears it: who it is and how it stands say the words beside it.
pub fn helps(doc: &mut Document, at: NodeId, agent: &str, stands: impl Into<Stands>) -> NodeId {
    named(doc, at, agent, stands, "")
}

/// The same where nothing beside it says the model. `name`: what stands under the pointer before how it stands.
pub fn named(doc: &mut Document, at: NodeId, agent: &str, stands: impl Into<Stands>, name: &str) -> NodeId {
    let stands = stands.into();
    let title = marks::listed(&[name, stands.says()]);
    sign(doc, at, agent, stands, Some(&*title).filter(|it| !it.is_empty()), false)
}

/// `over`: it lies over the next one, so its shape has an edge, and that of its small sign too.
fn sign(doc: &mut Document, at: NodeId, agent: &str, stands: Stands, title: Option<&str>, over: bool) -> NodeId {
    let ((class, small, _), is) = (stands.looks(), marks::agent(agent));
    let edge = |it| marks::edge(it).filter(|_| over);
    let node = ui!(retain doc, at =>
        <i class={format!("who {class}")} data-agent={agent.to_owned()} title={title.map(str::to_owned)} aria-hidden="true">
            if let Some(edge) = edge(is) { <i:{edge} class="who-edge"/> }
            <i:{is} class="who-is" style={marks::colour(agent)}/>
            if let Some((class, small)) = small {
                <span class={format!("who-mark {class}")}>
                    if let Small::Is(icon) = small {
                        if let Some(edge) = edge(icon) { <i:{edge} class="who-edge"/> }
                        <i:{icon} class="who-sign"/>
                    } else { {|doc: &mut Document, at| runs(doc, at)} }
                </span>
            }
        </i>
    );
    // Nobody sees that of one that comes with it.
    let turned = doc
        .take_state::<Stood>(node)
        .is_some_and(|Stood(was, turned)| turned || was.looks().1.map(|it| it.1) != small.map(|it| it.1));
    doc.toggle_class(node, "who-turned", turned);
    doc.set_state(node, Stood(stands, turned));
    node
}

/// At the foot of one at work: three quarters of a ring that go round. The sign of a session, with its corners and its cell, looks like a
/// hexagon there, and nothing else. All have one clock, so many cost the pictures of one, and those are few. With less motion it
/// stays and gets brighter and darker, as every other sign does.
pub struct Runs;

/// Milliseconds that one picture of it stays at least.
const STAYS: f64 = 1000.0 / 12.0;

/// The ring round 0, in the width of its place.
static RING: LazyLock<Option<Path>> = LazyLock::new(|| {
    const LAST: usize = 36;
    let at = |n: usize, far: f32| Vec2::from_angle(n as f32 / LAST as f32 * 0.75 * TAU) * far;
    let edge: Vec<_> = (0..=LAST).map(|n| at(n, 0.46)).chain((0..=LAST).rev().map(|n| at(n, 0.28))).collect();
    let mut path = PathBuilder::with_capacity(edge.len());
    path.push_polyline(&edge, true);
    path.finish()
});

impl Painted for Runs {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if !cx.in_view(cx.content) {
            return;
        }
        let (calm, held, place) = (cx.doc.reduced_motion, under::holds(cx), cx.content.raw());
        let breath = if calm { small::breathes(cx, held) } else { 1.0 };
        let t = if calm { 0.0 } else { (held.unwrap_or(crate::pace::clock(cx.doc)) + EARLY) / 1000.0 };
        let turn = (t.rem_euclid(LAP) / LAP) as f32 * TAU;
        let middle = Vec2::new(place.x + place.w / 2.0, place.y + place.h / 2.0);
        let to = Affine2::from_scale_angle_translation(Vec2::splat(place.w), turn, middle);
        if let Some(ring) = &*RING {
            let ink = cx.style.color(Property::Color).with_alpha(breath as f32);
            cx.scene.fill_path(ring, FillRule::NonZero, to, &Paint::Solid(ink));
        }
        if !calm && !cx.doc.occluded() && held.is_none() {
            let signs = crate::pace::signs(cx.doc);
            cx.request_frame_at(next(t, signs / 1000.0, (STAYS / signs - 1e-3).ceil().max(1.0)) * 1000.0 - EARLY);
        }
    }
}

fn runs(doc: &mut Document, at: NodeId) -> NodeId {
    let node = ui!(retain doc, at => <i class="glyph" aria-hidden="true"></i>);
    if doc.painted::<Runs>(node).is_none() {
        doc.set_painted(node, Runs);
    }
    node
}

/// So many stand beside each other at most. Of more there are two, and the number of the others.
pub const MOST: usize = 3;

/// How many of so many one sees, and how many more there are.
pub fn split(all: usize) -> (usize, usize) {
    let seen = if all > MOST { MOST - 1 } else { all };
    (seen, all - seen)
}

/// One of several who help.
pub struct One<'a> {
    pub key: String,
    /// The program that it runs in.
    pub agent: &'a str,
    pub stands: Stands,
    /// What stands under the pointer before how it stands.
    pub name: String,
    pub thing: Option<ThingId>,
}

/// Where they stand, by the classes there: of all, of their signs, of each and of the number.
pub type Place = [&'static str; 4];
/// In the row of a session.
pub const ROW: Place = ["crew", "", "crew-one", "crew-more"];
/// Over the box.
pub const BOX: Place = ["", "stack-signs", "waits-one", "stack-more"];
/// In the head of a job in a talk that is folded.
pub const HEAD: Place = ["", "job-pile", "", ""];

/// All who help in one sign, for one, two, three and more of them. The small sign of each lies over the next, with an edge
/// along its own shape. The first is on top: whoever needs the person stands there, and the sign at its foot is never covered.
/// `more`: those that are not among `seen`, see `split`.
pub fn together(doc: &mut Document, at: NodeId, [all, signs, one, number]: Place, seen: &[One], more: usize) -> NodeId {
    let many = seen.len();
    ui!(retain doc, at =>
        <span class={format!("together {all}")}>
            <span class={format!("pile {signs}")} style={format!("--of: {many}")}>
                for (n, it) in seen.iter().enumerate(), key = it.key.clone() {
                    <span class={format!("pile-one {one}")} style={format!("--n: {n}; z-index: {}", 9usize.saturating_sub(n))} title={marks::listed(&[&it.name, it.stands.says()])} data-tab-thing={it.thing.map(|id| id.to_string())} exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| sign(doc, at, it.agent, it.stands, None, n + 1 < many)}</span>
                }
            </span>
            if more > 0 { <span class={format!("pile-more digits {number}")}>{|doc: &mut Document, at| crate::count::bare(doc, at, &format!("+{more}"))}</span> }
        </span>
    )
}

/// A step that nobody has yet, in a list that an agent keeps for itself: an open cell.
pub fn nobody(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <i class="nobody to-come" aria-hidden="true"><svg viewBox="0 0 24 24"><path class="helper-ground" d="M12 3 19.8 7.5V16.5L12 21 4.2 16.5V7.5Z"/></svg></i>)
}
