//! The small box behind a sign, one kind for all of Nova. Its colour says what kind of thing it is and nothing else, so a list
//! of one kind has one colour.

// `ui!` takes for a sign what is called `Icon` here: that of any set, for a line of a menu knows its own no more by name.
use stencil_icons::{AnyIcon as Icon, IconSet};
use stencil_ui::{Document, NodeId, ui};

/// What kind of thing it is. `--of-…` in tokens.css has the colour of each.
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

/// A sign of Nova's own, white on the colour of its kind.
pub fn boxed(doc: &mut Document, at: NodeId, of: Of, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    ui!(retain doc, at => <i class="boxed" data-of={of.key()} style={format!("--of: var(--of-{})", of.key())} aria-hidden="true"><i:{sign}/></i>)
}

/// Nova's own sign on the colour of its kind. One without a kind is the sign of somebody else.
pub fn sign_of(doc: &mut Document, at: NodeId, of: Option<Of>, sign: impl IconSet) -> NodeId {
    let sign = sign.any();
    match of {
        Some(of) => boxed(doc, at, of, sign),
        None => theirs(doc, at, |doc, at| ui!(retain doc, at => <i:{sign}/>)),
    }
}

/// Room for what is somebody else's: its own sign on a quiet ground. What comes into it is 16 as well.
pub fn theirs(doc: &mut Document, at: NodeId, sign: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    ui!(retain doc, at => <i class="boxed theirs" aria-hidden="true">{|doc: &mut Document, at| sign(doc, at)}</i>)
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
