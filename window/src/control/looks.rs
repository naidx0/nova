//! How Nova looks: a press on its face opens the colours and the shapes, and one press chooses. The Nova of each own computer
//! keeps it, so it looks the same everywhere.

use nova_desk::Show;
use stencil_ui::{Document, NodeId, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::signs::{self, COLOURS, Form, Mood};

const NAME: &str = "How Nova looks";
const FACE: &str = "nova-looks";

/// Its face, large, and with a press what can be chosen.
pub fn face(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    ui!(retain doc, at =>
        <button id={FACE} class="look-face" title={NAME} aria-label={NAME} aria-haspopup="dialog" aria-expanded={nova.is_open(NAME).to_string()}
            on:click={press(|n| if n.is_open(NAME) { n.shut() } else { n.sheet(Under::Node(FACE.into()), NAME, |_, at, _| Box::new(Looks { at })) })}>
            {|doc: &mut Document, at| signs::nova(doc, at, nova, 64)}
        </button>
    )
}

struct Looks {
    at: NodeId,
}

fn choose(nova: &mut Nova, colour: &str, form: Form) {
    let shape = Form::ALL.into_iter().find(|it| it.0 == form).map_or("", |it| it.1).to_lowercase();
    nova.act(|d| d.look_like(colour, &shape));
}

impl Area for Looks {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::List | Show::Control)) {
            return;
        }
        let (colour, form) = signs::looks(nova);
        ui!(retain doc, self.at =>
            <div class="looks">
                <div class="looks-row" role="radiogroup" aria-label="Colour">
                    for (key, name) in COLOURS, key = key {
                        <button id={format!("face-{key}")} class="icon look-one" class:on={key == colour} role="radio" aria-checked={(key == colour).to_string()} title={name} aria-label={name}
                            on:click={press(move |n| choose(n, key, signs::looks(n).1))}><i class="look-colour" style={format!("background: var(--face-{key})")}></i></button>
                    }
                </div>
                <div class="looks-row" role="radiogroup" aria-label="Shape">
                    for (one, name) in Form::ALL, key = name {
                        <button id={format!("face-{}", name.to_lowercase())} class="icon look-one" class:on={one == form} role="radio" aria-checked={(one == form).to_string()} title={name} aria-label={name}
                            on:click={press(move |n| choose(n, signs::looks(n).0, one))}>{|doc: &mut Document, at| signs::face(doc, at, Mood::Rest, (colour, one), 24)}</button>
                    }
                </div>
            </div>
        );
    }
}
