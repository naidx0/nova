//! Draws [`State`] and turns what the person does into [`Input`]s, which bubble up to the window's root.

mod chat;
mod composer;
mod deck;
mod dots;
mod float;
mod hands;
mod icons;
mod left;
mod md;
mod panes;
mod top;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use stencil_ui::{Document, NodeId, css::TimingFunction, sheet};

use crate::{
    reveal::Reveals,
    state::{Dirty, Input, State},
};

/// How everything in the window moves: quick away, soft to rest.
const EASE: TimingFunction = TimingFunction::CubicBezier(0.22, 0.9, 0.24, 1.0);
/// The longest motion that belongs to one change.
pub const SETTLE: f64 = 360.0;

/// What only the window itself can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Minimize,
    Maximize,
    Close,
    Open(String),
}

/// What every part of the window reads. Rows of long lists are drawn later than the rest, so they hold on to it.
pub struct Shared {
    pub state: RefCell<State>,
    pub reveals: RefCell<Reveals>,
    /// Waiting to be handled, in order.
    pub inbox: RefCell<Vec<Input>>,
    pub wishes: RefCell<Vec<Do>>,
    /// The time of day when the window's own clock was 0.
    pub epoch_ms: i64,
    tip: left::Tip,
    scrolls: RefCell<Vec<chat::Scroll>>,
    /// What each pane showed when it was last drawn.
    drawn: RefCell<Vec<(u64, String)>>,
    /// What had the keyboard before something floated.
    before: Cell<Option<NodeId>>,
}

pub struct View {
    pub shared: Rc<Shared>,
    root: NodeId,
    /// The second a clock on screen showed last.
    second: Cell<u64>,
}

impl View {
    pub fn new(doc: &mut Document, state: State, epoch_ms: i64) -> Self {
        doc.add_style(sheet!("nova.css"));
        let shared = Rc::new(Shared {
            state: RefCell::new(state),
            reveals: RefCell::default(),
            inbox: RefCell::default(),
            wishes: RefCell::default(),
            epoch_ms,
            tip: left::Tip::default(),
            scrolls: RefCell::default(),
            drawn: RefCell::default(),
            before: Cell::default(),
        });
        let root = doc.create(stencil_ui::Tag::Div);
        doc.add_class(root, "win");
        let body = doc.body();
        doc.append(body, root);
        let to = Rc::clone(&shared);
        doc.on_action::<Input>(root, move |_, input| {
            to.inbox.borrow_mut().push(input.clone());
            true
        });
        let to = Rc::clone(&shared);
        doc.on_action::<Do>(root, move |_, wish| {
            to.wishes.borrow_mut().push(wish.clone());
            true
        });
        left::listen(doc, root, &shared);
        hands::listen(doc, root, &shared);
        float::listen(doc, root, &shared);
        Self { shared, root, second: Cell::default() }
    }

    /// Goes to the end of every chat, for someone who just said something.
    pub fn to_end(&self) {
        chat::to_end(&self.shared);
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Draws the parts that changed.
    pub fn draw(&self, doc: &mut Document) {
        let dirty = {
            let mut state = self.shared.state.borrow_mut();
            let pace = state.dirty.pace;
            std::mem::replace(&mut state.dirty, Dirty { pace, ..Dirty::default() })
        };
        let (root, shared) = (self.root, &self.shared);
        doc.toggle_class(root, "slim", shared.state.borrow().slim);
        if dirty.left {
            left::draw(doc, root, shared);
        }
        if dirty.top {
            top::draw(doc, root, &shared.state.borrow());
        }
        if dirty.panes {
            panes::draw(doc, root, shared);
        }
        if dirty.float {
            float::draw(doc, root, shared);
        }
    }

    /// Shows the newest pace in the graphs on screen, and nothing else.
    pub fn draw_pace(&self, doc: &mut Document) {
        let mut state = self.shared.state.borrow_mut();
        state.dirty.pace = false;
        for pane in state.panes() {
            let Some(session) = pane.show.chat() else { continue };
            if let Some(talk) = state.talk(session)
                && let Some(holder) = doc.get_element_by_id(&deck::graph_id(pane.key))
                && let Some(graph) = doc.children(holder).first().copied()
            {
                dots::Graph::of(&talk.pace, state.is_working(session)).show(doc, graph);
            }
        }
    }

    /// When a clock on screen shows its next second. Drawing it is asked for once that is here.
    pub fn next_second(&self, now: f64) -> Option<f64> {
        let mut state = self.shared.state.borrow_mut();
        let began = state.panes().iter().filter_map(|p| p.show.chat()).filter(|id| state.is_working(id));
        let began = began.filter_map(|id| state.talk(id)?.began_ms).min()?;
        let second = ((self.shared.epoch_ms - began) as f64 + now) / 1000.0;
        if self.second.replace(second as u64) != second as u64 {
            state.dirty.panes = true;
        }
        Some(now + (1.0 - second.fract()) * 1000.0 + 1.0)
    }

    /// Chats that show their end keep showing it while they grow.
    pub fn follow(&self, doc: &mut Document) {
        chat::follow(doc, &self.shared);
    }

    /// Puts the keyboard into a pane's message.
    pub fn focus(&self, doc: &mut Document, pane: u64) {
        if let Some(input) = doc.get_element_by_id(&composer::field_id(pane)) {
            doc.focus(input);
        }
    }

    pub fn maximize_button(&self, doc: &mut Document) -> Option<stencil_ui::gfx::Rect> {
        doc.get_element_by_id("maximize").map(|button| doc.rect(button).raw())
    }
}
