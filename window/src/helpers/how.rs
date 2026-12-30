//! How a helper ran, under its name on its page.

use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

pub const SHEET: Sheet = sheet!("how.css");

/// The same for a hover, each time in a line of its own.
pub fn words(how: &[(Vec<String>, String)]) -> String {
    how.iter().map(|(says, _)| format!("\n{}", says.join(", "))).collect()
}

/// A line for each time, with its whole folder in the hover.
pub fn draw(doc: &mut Document, at: NodeId, how: &[(Vec<String>, String)]) -> NodeId {
    ui!(retain doc, at =>
        <div class="helpers-how" role="group" aria-label="How it ran">
            for (n, (says, folder)) in how.iter().enumerate(), key = n {
                <p title={folder.clone()}>for (n, it) in says.iter().enumerate(), key = n { <span class="fades">{it}</span> }</p>
            }
        </div>
    )
}
