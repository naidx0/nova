//! The mockup's icons, each one path on a 16 by 16 grid.

use nova_model::Kind as Work;
use stencil_ui::{Document, NodeId, RetainedComponent, SvgElement, Tag};

macro_rules! icons {
    ($($name:ident $width:literal $path:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            /// Its stroke width, or 0 when it is filled, and its path.
            fn drawing(self) -> (f32, &'static str) {
                match self { $(Self::$name => ($width, $path)),* }
            }
        }
    };
}

icons! {
    Plus 1.35 "M8 3v10M3 8h10"
    Pen 1.35 "M13 8.5V12c0 .8-.7 1.5-1.5 1.5H4c-.8 0-1.5-.7-1.5-1.5V4.5C2.5 3.7 3.2 3 4 3h3.5M7 9l.4-1.9 5-5 1.5 1.5-5 5z"
    X 1.6 "M4 4l8 8M12 4l-8 8"
    Down 1.8 "M4 6l4 4 4-4"
    Right 1.7 "M6 4l4 4-4 4"
    Left 1.35 "M4.6 3h6.8a2.6 2.6 0 0 1 2.6 2.6v4.8a2.6 2.6 0 0 1-2.6 2.6H4.6A2.6 2.6 0 0 1 2 10.4V5.6A2.6 2.6 0 0 1 4.6 3zM6.2 3v10"
    Beside 1.35 "M4.6 3h6.8a2.6 2.6 0 0 1 2.6 2.6v4.8a2.6 2.6 0 0 1-2.6 2.6H4.6A2.6 2.6 0 0 1 2 10.4V5.6A2.6 2.6 0 0 1 4.6 3zM9.8 3v10"
    Check 1.5 "M4 8.5l2.7 2.7L12 5.5"
    Todo 1.2 "M12.3 8a4.3 4.3 0 1 1-8.6 0a4.3 4.3 0 1 1 8.6 0z"
    Up 1.9 "M8 12.5V4M4.3 7.5L8 3.8l3.7 3.7"
    Stop 0.0 "M6.2 4.4h3.6a1.8 1.8 0 0 1 1.8 1.8v3.6a1.8 1.8 0 0 1-1.8 1.8H6.2a1.8 1.8 0 0 1-1.8-1.8V6.2a1.8 1.8 0 0 1 1.8-1.8z"
    Tab 1.35 "M9.5 3H13v3.5M13 3L8.5 7.5M11.5 9.5V12c0 .6-.4 1-1 1H4c-.6 0-1-.4-1-1V5.5c0-.6.4-1 1-1h2.5"
    Changes 1.35 "M8 3v6M5 6h6M5 12.6h6"
    Terminal 1.35 "M3 4.5L6.5 8L3 11.5M8.5 12H13"
    Browser 1.35 "M13.6 8a5.6 5.6 0 1 1-11.2 0a5.6 5.6 0 1 1 11.2 0zM2.4 8h11.2M8 2.4c2 1.7 2 9.5 0 11.2M8 2.4c-2 1.7-2 9.5 0 11.2"
    Files 1.35 "M2.5 4.5c0-.6.4-1 1-1h3l1.3 1.5h4.7c.6 0 1 .4 1 1v5.5c0 .6-.4 1-1 1h-9c-.6 0-1-.4-1-1z"
    Plan 1.35 "M7 4.2h6.5M7 8h6.5M7 11.8h6.5M2.6 4.2l.9.9 1.6-1.8M2.6 8l.9.9 1.6-1.8"
    Think 1.35 "M8 2.5v3M8 10.5v3M2.5 8h3M10.5 8h3M4.3 4.3L6 6M10 10l1.7 1.7M11.7 4.3L10 6M6 10l-1.7 1.7"
    Read 1.35 "M2.2 8S4.3 4 8 4s5.8 4 5.8 4-2.1 4-5.8 4-5.8-4-5.8-4zM9.7 8a1.7 1.7 0 1 1-3.4 0a1.7 1.7 0 1 1 3.4 0z"
    Edit 1.35 "M3 13l.6-2.7 7-7 2.1 2.1-7 7z"
    Run 1.35 "M5 3.5L12 8l-7 4.5z"
    Ask 1.4 "M8 2.5L14 13.2H2zM8 6.8v2.7M8 11.3v.1"
    Minimize 1.2 "M4 8h8"
    Maximize 1.2 "M4.5 4.5h7v7h-7z"
}

/// The star's eight corners, on a 100 by 100 grid.
pub const STAR: &str = "M18.86 50L50 18.86L34.37 4zM50 18.86L65.63 4L73.12 21.14zM50 18.86L81.14 50L96 34.37zM81.14 50L96 65.63L78.86 73.12zM81.14 50L50 81.14L65.63 96zM50 81.14L34.37 96L26.88 78.86zM50 81.14L18.86 50L4 65.63zM18.86 50L4 34.37L21.14 26.88z";

impl RetainedComponent for Icon {
    type Action = ();
    type Props<'a> = Self;
    type State = (NodeId, Self);

    fn mount(doc: &mut Document, parent: NodeId, icon: Self) -> (NodeId, Self::State) {
        let svg = doc.create(Tag::Svg);
        let path = doc.create(Tag::SvgElement(SvgElement::Path));
        doc.add_class(svg, "i");
        doc.set_attr(svg, "viewBox", "0 0 16 16");
        doc.set_attr(svg, "aria-hidden", "true");
        doc.append(svg, path);
        doc.append(parent, svg);
        icon.draw(doc, path);
        (svg, (path, icon))
    }

    fn patch(doc: &mut Document, _: NodeId, state: &mut Self::State, icon: Self) {
        if state.1 != icon {
            state.1 = icon;
            icon.draw(doc, state.0);
        }
    }
}

impl From<Work> for Icon {
    fn from(kind: Work) -> Self {
        match kind {
            Work::Think => Self::Think,
            Work::Read => Self::Read,
            Work::Edit => Self::Edit,
            Work::Run => Self::Run,
        }
    }
}

impl Icon {
    fn draw(self, doc: &mut Document, path: NodeId) {
        let (width, d) = self.drawing();
        doc.set_attr(path, "d", d);
        doc.set_attr(path, "stroke-width", width.to_string());
        doc.toggle_class(path, "solid", width == 0.0);
    }
}
