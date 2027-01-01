//! Where every area of the window plugs in. A new area or a new kind of pane is one line here and a folder of its own.

use nova_desk::View;
use stencil_ui::{Document, NodeId, Sheet, sheet};

use crate::news::News;
use crate::nova::Nova;
use crate::{
    changes, chart, control, devices, drafts, elastic, files, find, first, float, foot, fresh, glide, helpers, left,
    moving, over, pages, panes, plans, plugs, reach, rooms, shown, talk, terminal, top, usage, windows,
};

/// A part of the window. It made its place when it was made, and that place goes with it.
pub trait Area {
    /// Something is different. Draws what has to be drawn again, and nothing when none of `news` is about it.
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News);

    /// Before each picture. For what goes on though nobody presses and no engine says anything. Gives at which second of
    /// `nova.clock` it wants to be asked again at the latest.
    fn beat(&mut self, _doc: &mut Document, _nova: &Nova) -> Option<f64> {
        None
    }

    /// All sizes are known and nothing is painted yet: the only place to measure and to scroll. When that changes a size it
    /// is asked again before the picture.
    fn fit(&mut self, _doc: &mut Document, _nova: &Nova) {}

    /// Its pane goes with the next picture, and it is still there: the last moment to take something along.
    fn leaves(&mut self, _doc: &mut Document, _nova: &Nova) {}
}

/// With more rows than this only so many are ready above and below those in sight. Else it is a whole window of them, all
/// new with each long push. In a short list what is around stays within reach of the keys.
pub const LONG: usize = 300;
const SPARE: usize = 4;

/// For a list of lines that can be very long, once it has its rows.
pub fn few_spare(doc: &mut Document, list: NodeId, rows: usize) {
    if rows > LONG {
        doc.set_item_overscan(list, SPARE);
    }
}

/// What a table, a card and a chart have in common with those in a small page, which reads the very same file.
const MEASURES: Sheet = sheet!("../../crates/nova-pages/src/kit/measures.css");

/// How each looks, after the look of the kit. Their order decides nothing: no area writes about the nodes of another.
const SHEETS: &[Sheet] = &[
    MEASURES,
    top::SHEET,
    left::SHEET,
    panes::SHEET,
    talk::SHEET,
    shown::SHEET,
    shown::card::SHEET,
    shown::SUMS,
    fresh::SHEET,
    first::SHEET,
    foot::SHEET,
    chart::SHEET,
    control::SHEET,
    control::bar::SHEET,
    helpers::SHEET,
    float::SHEET,
    find::SHEET,
    moving::SHEET,
    terminal::SHEET,
    changes::SHEET,
    pages::SHEET,
    files::SHEET,
    plans::SHEET,
    windows::SHEET,
    drafts::SHEET,
    rooms::SHEET,
    reach::SHEET,
    usage::SHEET,
    pages::vault::SHEET,
    usage::pace::SHEET,
    over::SHEET,
];

pub fn sheets() -> impl Iterator<Item = &'static Sheet> {
    SHEETS.iter().chain(plugs::PLUGS.iter().map(|it| &it.sheet))
}

/// The window, in the order in which it is drawn.
pub fn all(window: NodeId) -> Vec<Box<dyn Area>> {
    vec![
        Box::new(top::Top::new(window)),
        Box::new(left::Left::new(window, false)),
        Box::new(control::Control::beside_nova(window, false)),
        Box::new(panes::Panes::new(window)),
        Box::new(control::beside::Over::default()),
        Box::new(foot::Foot::new(window)),
        Box::new(float::Float::new(window)),
        Box::new(moving::Moving::new(window)),
        Box::new(devices::Watch::default()),
        Box::new(pages::Watch::new(window)),
        Box::new(elastic::Back),
        Box::new(glide::Settles),
    ]
}

/// What stands in a pane.
pub fn pane(doc: &mut Document, at: NodeId, view: View, nova: &Nova) -> Box<dyn Area> {
    if let Some(thing) = terminal::of(nova, view) {
        return Box::new(terminal::Terminal::new(doc, at, thing, nova));
    }
    if let Some(thing) = files::of(nova, view) {
        return Box::new(files::Pane::new(doc, at, thing, nova));
    }
    if let Some(thing) = pages::of(nova, view) {
        return Box::new(pages::Body::new(doc, at, thing, nova));
    }
    match view {
        View::New(thing) | View::Thing(thing) => Box::new(talk::Talk::new(doc, at, thing, nova)),
        View::Changes(thing) => Box::new(changes::Page::new(doc, at, thing, nova)),
        View::Windows(thing) => Box::new(windows::Pane::new(doc, at, thing, nova)),
        View::Plan(thing) => Box::new(plans::Page::new(doc, at, thing, nova)),
        View::Helpers(thing) => Box::new(helpers::Page::new(doc, at, thing)),
        View::Trace(thing) => Box::new(talk::trace::Page::new(doc, at, thing, nova)),
        View::Control => Box::new(control::Control::new(doc, at, nova)),
        View::Inbox(_) => Box::new(control::Control::small(at)),
        View::Usage => Box::new(usage::Page::new(at)),
        View::Connections => Box::new(control::Control::connections(at)),
        View::Vault => Box::new(pages::vault::Page::new(at)),
        View::Allow(id) => Box::new(pages::allow::Pane::new(at, id)),
    }
}
