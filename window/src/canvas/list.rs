//! All keys of the drawing in one list, as the window has its own. It stands in the pane, so that one can try them beside it.

use stencil_canvas::editor::{Command, Tool};
use stencil_canvas::model::Form;
use stencil_canvas::view::CanvasView;
use stencil_ui::{Document, NodeId, ui};

use super::bar::on;
use super::hand_of;
use crate::control::settings::caps;
use crate::press::Press;
use crate::start::Icon;
use nova_model::ThingId;

/// A line: what it does, its keys, and the command behind them when it is one.
type Line = (&'static str, &'static str, Option<Command>);

const fn tool(name: &'static str, keys: &'static str, tool: Tool) -> Line {
    (name, keys, Some(Command::Tool(tool)))
}

const fn does(name: &'static str, keys: &'static str, command: Command) -> Line {
    (name, keys, Some(command))
}

/// No key that the window has for something else.
pub const ALL: [(&str, &[Line]); 3] = [
    (
        "To draw with",
        &[
            tool("Choose", "V", Tool::Select),
            tool("Box", "R", Tool::Geo(Form::Rect)),
            tool("Circle", "O", Tool::Geo(Form::Ellipse)),
            tool("Note", "N", Tool::Geo(Form::Note)),
            ("Frame", "F", None),
            tool("Arrow", "A", Tool::Arrow),
            tool("Line", "L", Tool::Line),
            tool("Words", "T", Tool::Text),
            tool("Pen, or P", "D", Tool::Draw),
            tool("Marker", "Shift+D", Tool::Highlight),
            tool("Eraser", "E", Tool::Eraser),
        ],
    ),
    (
        "What is chosen",
        &[
            ("Write in it", "Enter", None),
            ("Move it", "Arrows", None),
            ("Move it farther", "Shift+Arrows", None),
            ("A second one", "Alt+Drag", None),
            ("Delete it", "Delete", None),
            does("Together as one", "Ctrl+G", Command::Group),
            does("Apart again", "Ctrl+Shift+G", Command::Ungroup),
            does("One to the front", "]", Command::BringForward),
            does("One to the back", "[", Command::SendBackward),
            does("Lock it", "Shift+L", Command::ToggleLock),
        ],
    ),
    (
        "The drawing",
        &[
            does("One step back", "Ctrl+Z", Command::Undo),
            if cfg!(target_os = "macos") {
                does("The step again", "Ctrl+Shift+Z", Command::Redo)
            } else {
                does("The step again, or Ctrl+Shift+Z", "Ctrl+Y", Command::Redo)
            },
            does("Choose all", "Ctrl+A", Command::SelectAll),
            ("Copy as picture", "Ctrl+Shift+C", None),
            ("Move the paper", "Space+Drag", None),
            does("All of it", "Shift+1", Command::ZoomToFit),
            does("Only what is chosen", "Shift+2", Command::ZoomToSelection),
            ("The next frame", "PageDown", None),
            ("The frame before", "PageUp", None),
            does("As large as it is", "Shift+0", Command::ZoomReset),
            does("Larger", "=", Command::ZoomIn),
            does("Smaller", "-", Command::ZoomOut),
            ("This list", "?", None),
        ],
    ),
];

/// It opens, or it goes when it is there.
pub fn turns(doc: &mut Document, view: &CanvasView) {
    let is = hand_of(doc, view).is_some_and(|it| it.keys.get());
    shows(doc, view, !is);
}

/// Whether anything is different now.
pub fn shows(doc: &mut Document, view: &CanvasView, open: bool) -> bool {
    let was = hand_of(doc, view).is_some_and(|it| it.keys.replace(open) != open);
    if was {
        doc.mark_paint(view.root());
    }
    was
}

pub fn draw(doc: &mut Document, at: NodeId, thing: ThingId) -> NodeId {
    // Option by itself goes only by its name on a Mac.
    let caps =
        |keys: &str| caps(&if cfg!(target_os = "macos") { keys.replace("Alt", "Option") } else { keys.to_owned() });
    ui!(retain doc, at =>
        <div class="canvas-list">
            <button class="icon canvas-shut" title="Close" aria-label="Close" on:click={Press::clone(&on(thing, |doc, view| {
                shows(doc, view, false);
                view.focus(doc);
            }))}><i:x/></button>
            for (title, lines) in ALL.into_iter(), key = title {
                <section>
                    <h3 class="head centre-head">{title}</h3>
                    for (name, keys, _) in lines.iter().copied(), key = name {
                        <div class="settings-line canvas-line"><span>{name}</span>
                            <span class="settings-caps">for (i, key) in caps(keys).into_iter().enumerate(), key = i { <kbd class="settings-cap">{key}</kbd> }</span>
                        </div>
                    }
                </section>
            }
        </div>
    )
}
