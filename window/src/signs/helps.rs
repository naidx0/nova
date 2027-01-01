//! Who helps, wherever it stands: the icon of whoever makes the agent that it runs in. At work it is as bright as the words beside
//! it, and dimmed while it has nothing in hand. Once something happened, a small mark at its foot says what.

use nova_desk::{Far, Sign};
use nova_model::Fares;
use stencil_ui::{Document, NodeId, ui};

use crate::marks;
use crate::start::Icon;

/// How one that helps stands, as far as its sign says that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Also where only its name is said.
    Works,
    /// Nothing was heard of it for a while, its computer is away, or its step is still to come.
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
}

impl Stands {
    /// Its class, and the class of the mark with that.
    fn looks(self) -> (&'static str, Option<(&'static str, Icon)>) {
        match self {
            Self::Works => ("works", None),
            Self::Rests => ("rests", None),
            Self::Waits => ("rests waits", Some(("held", Icon::Waits))),
            Self::Limit => ("rests limit", Some(("held", Icon::Limit))),
            Self::Asks => ("asks", Some(("needs", Icon::Asks))),
            Self::Done => ("done", Some(("sign-done", Icon::Done))),
            Self::Seen => ("rests seen", Some(("held", Icon::Done))),
            Self::Failed => ("failed", Some(("sign-wrong", Icon::Wrong))),
            Self::Stopped => ("rests stopped", Some(("sign-stopped", Icon::Stopped))),
        }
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
            Far::ToCome => Self::Rests,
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
            Sign::None | Sign::Seen => Self::Rests,
        }
    }
}

/// How it stood when it was drawn last, and whether that changed while it stood there.
struct Stood(Stands, bool);

/// The sign of one that runs in this agent. Of one that nobody makes an icon for here, or that is not known yet, it is that of a
/// session. Nobody hears it: who it is and how it stands say the words beside it.
pub fn helps(doc: &mut Document, at: NodeId, agent: &str, stands: impl Into<Stands>) -> NodeId {
    let stands = stands.into();
    let (class, mark) = stands.looks();
    let node = ui!(retain doc, at =>
        <i class={format!("who {class}")} data-agent={agent.to_owned()} aria-hidden="true">
            <i:{marks::agent(agent)} class="who-is"/>
            if let Some((class, mark)) = mark { <i:{mark} class={format!("who-mark {class}")}/> }
        </i>
    );
    // Nobody sees that of one that comes with it.
    let turned = doc
        .take_state::<Stood>(node)
        .is_some_and(|Stood(was, turned)| turned || was.looks().1.map(|it| it.1) != mark.map(|it| it.1));
    doc.toggle_class(node, "who-turned", turned);
    doc.set_state(node, Stood(stands, turned));
    node
}

/// One of several, each with a ground of its own, so that one can lie over the other. The first is on top: whoever needs the
/// person stands there, and the mark at its foot is never covered.
pub fn piled(n: usize) -> String {
    format!("--n: {n}; z-index: {}", 9usize.saturating_sub(n))
}

/// A step that nobody has yet, in a list that an agent keeps for itself: an open cell.
pub fn nobody(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <i class="nobody to-come" aria-hidden="true"><svg viewBox="0 0 24 24"><path class="helper-ground" d="M12 3 19.8 7.5V16.5L12 21 4.2 16.5V7.5Z"/></svg></i>)
}
