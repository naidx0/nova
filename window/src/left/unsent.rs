//! At the end of a row: something lies in the box of that session and did not go yet. One given in passing would be forgotten
//! else. A draft is the same thing. Who has the box before the eyes sees that and no sign.

use nova_desk::View;
use nova_model::{
    Kind, Letter, ThingId,
    tools::{NAMED, ROUTINE},
};
use stencil_ui::{Document, NodeId, ui};

use crate::gives;
use crate::nova::Nova;
use crate::reach;
use crate::start::Icon;
use crate::talk::given;

pub struct Unsent {
    pub sign: Icon,
    pub says: String,
}

/// A box that one looks at is no news: its row is drawn again when one goes elsewhere.
pub fn is_seen(nova: &Nova, id: ThingId) -> bool {
    // Nova comes over any other place too.
    let own = || nova.desk.nova() == Some(id) && nova.is_open(reach::NAME);
    nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(id)).is_some()) || own()
}

/// One sign: that of a letter before that of anything else, and words only where nothing else lies.
pub fn of(nova: &Nova, id: ThingId) -> Option<Unsent> {
    let (text, files) = nova.desk.unsent(id).filter(|_| !is_seen(nova, id))?;
    let kind = |path: &String| {
        if let Some(it) = Letter::of(path) {
            return (Icon::Inbox, gives::what(nova, &[it]));
        }
        if given::is_picture(path) {
            return (Icon::Image, "picture");
        }
        let sign = given::of(nova, path);
        let named = path.strip_prefix(NAMED).and_then(|it| it.parse().ok()).map(ThingId);
        let thing = named.and_then(|it| nova.desk.thing(it));
        (sign, thing.map_or("file", |it| called(&it.kind)))
    };
    let all: Vec<_> = files.iter().filter(|it| *it != ROUTINE).map(kind).collect();
    let letters = all.iter().position(|it| it.0 == Icon::Inbox);
    let Some((sign, what)) = all.get(letters.unwrap_or(0)).copied() else {
        let says = "Words are not sent yet".into();
        return (!text.trim().is_empty()).then_some(Unsent { sign: Icon::Pencil, says });
    };
    let alike = all.iter().all(|it| it.1 == what);
    let says = match all.len() {
        1 if what.is_empty() => "Something from the Inbox is not sent yet".into(),
        1 => format!("A {what} is not sent yet"),
        many if alike && !what.is_empty() => format!("{many} {what}s are not sent yet"),
        many => format!("{many} things are not sent yet"),
    };
    Some(Unsent { sign, says })
}

fn called(kind: &Kind) -> &'static str {
    match kind {
        Kind::Thread { .. } => "session",
        Kind::Page { .. } => "page",
        Kind::Terminal { .. } => "terminal",
        _ => "file",
    }
}

pub fn draw(doc: &mut Document, at: NodeId, it: &Unsent) -> NodeId {
    ui!(retain doc, at => <span class="unsent" title={it.says.clone()}><i:{it.sign}/></span>)
}
