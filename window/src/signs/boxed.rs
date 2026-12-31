//! The kinds of things that a sign can stand for. Each place says the kind of its sign, and today that changes nothing in how it
//! looks: the coloured box behind it is gone, and what comes in its place is drawn here, once for all of them.

// `ui!` takes for a sign what is called `Icon` here: that of any set, for a line of a menu knows its own no more by name.
use stencil_icons::{AnyIcon as Icon, IconSet};
use stencil_ui::{Document, NodeId, ui};

/// What kind of thing it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// Pages, sites and services.
    Web,
    /// Files, folders and the library.
    Files,
    /// Passwords and sign-ins.
    Keys,
    /// Computers, phones and the windows on them.
    Computers,
    /// Agents, their helpers, plans and plugins.
    Agents,
    /// What Nova knows.
    Memory,
    /// How Nova looks.
    Looks,
    /// Letters, messages and what calls.
    Letters,
}

impl Of {
    pub const ALL: [Self; 8] =
        [Self::Web, Self::Files, Self::Keys, Self::Computers, Self::Agents, Self::Memory, Self::Looks, Self::Letters];

    pub fn key(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Files => "files",
            Self::Keys => "keys",
            Self::Computers => "computers",
            Self::Agents => "agents",
            Self::Memory => "memory",
            Self::Looks => "looks",
            Self::Letters => "letters",
        }
    }
}

/// The head of a group is a word alone.
pub const AT_HEADS: bool = false;

/// A sign of Nova's own.
pub fn boxed(doc: &mut Document, at: NodeId, of: Of, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    ui!(retain doc, at => <i:{sign} data-of={of.key()}/>)
}

/// Nova's own sign, or without a kind that of somebody else.
pub fn sign_of(doc: &mut Document, at: NodeId, of: Option<Of>, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    match of {
        Some(of) => boxed(doc, at, of, sign),
        None => theirs(doc, at, |doc, at| ui!(retain doc, at => <i:{sign}/>)),
    }
}

/// What is somebody else's: its own sign.
pub fn theirs(doc: &mut Document, at: NodeId, sign: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    sign(doc, at)
}

#[cfg(test)]
mod tests {
    use stencil_ui::Tag;

    use super::*;
    use crate::start::Icon;
    use crate::tests::Screen;

    /// Something else comes in there later, so each place keeps saying the kind.
    #[test]
    fn a_sign_keeps_its_kind_and_is_drawn_without_a_box() {
        let mut s = Screen::new();
        let doc = &mut s.window.ui;
        let (body, at) = (doc.body(), doc.create(Tag::Div));
        doc.append(body, at);
        for of in Of::ALL {
            let sign = boxed(doc, at, of, Icon::Globe);
            assert!(doc.matches(sign, &format!(".ico[data-of={}]", of.key())), "{of:?}");
        }
        for of in [None, Some(Of::Web)] {
            let sign = sign_of(doc, at, of, Icon::Globe);
            assert!(doc.matches(sign, ".ico"), "{of:?}");
        }
        let sign = theirs(doc, at, |doc, at| ui!(retain doc, at => <i class="site-mark"></i>));
        assert!(doc.matches(sign, ".site-mark"));
    }
}
