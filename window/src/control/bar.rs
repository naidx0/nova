//! The line on top of a page with much in it: what one sees of it, and what narrows it down, each behind one button.

use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("bar.css");

/// By one thing a page is narrowed down. The button says that thing, or what was chosen, and `opens` its menu.
pub fn drop_down(
    doc: &mut Document,
    at: NodeId,
    id: &str,
    name: &str,
    chosen: Option<&str>,
    opens: impl Fn(&mut Nova) + 'static,
) -> NodeId {
    let heard = chosen.map_or_else(|| name.to_owned(), |it| format!("{name}, {it}"));
    ui!(retain doc, at =>
        <button id={id} class="act bare drop-down" class:on={chosen.is_some()} title={&heard} aria-label={&heard} aria-haspopup="menu" on:click={press(opens)}>
            <span class="drop-says">{chosen.unwrap_or(name)}</span><i:{Icon::ChevronDown12} class="caret"/>
        </button>
    )
}
