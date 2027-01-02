//! What the line at the bottom shows, each with a tick, and in which order. A right press anywhere on the line opens it.

use nova_desk::{Fact, Show};
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, soon, taken};
use crate::start::Icon;

const NAME: &str = "Show in status bar";

pub fn show(nova: &mut Nova, at: Under) {
    super::card::away(nova);
    nova.sheet(at, NAME, |_, at, _| Box::new(List { at }));
}

/// So far the pointer goes before a press is no press any more.
const FAR: f32 = 6.0;

/// The one that was pressed, where, and whether it is pulled.
struct Pull(Fact, f32, bool);

/// The hand goes over the lines, and what it holds goes along.
fn pulls(doc: &mut Document, ev: &Event) {
    let list = ev.current;
    let Some(Pull(fact, from, pulled)) = doc.state_mut::<Pull>(list) else { return };
    if !*pulled && (ev.y - *from).abs() < FAR {
        return;
    }
    let (fact, first) = (*fact, !std::mem::replace(pulled, true));
    if first {
        doc.deny_click();
        doc.set_pointer_capture(list);
    }
    let lines = doc.query_all_in(list, ".foot-shows").unwrap_or_default();
    let to = lines
        .into_iter()
        .filter(|it| {
            let r = doc.rect(*it).raw();
            r.y + r.h <= ev.y
        })
        .count();
    soon(doc, move |n| n.act(|d| d.put_in_foot(fact, to)));
}

struct List {
    at: NodeId,
}

impl Area for List {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Computers | Show::Tabs | Show::List)) {
            return;
        }
        let all = nova.desk.foot();
        ui!(retain doc, self.at =>
            <div class="foot-more foot-list" role="group" aria-label={NAME}
                on:pointermove={|doc: &mut Document, ev: &mut Event| pulls(doc, ev)}
                on:pointerup={|doc: &mut Document, ev: &mut Event| _ = doc.take_state::<Pull>(ev.current)}
                on:lostpointercapture={|doc: &mut Document, ev: &mut Event| _ = doc.take_state::<Pull>(ev.current)}>
                for (n, (fact, key, name)) in all.into_iter().enumerate(), key = key {
                    <button id={format!("shows-{}", key.trim_start_matches("line-"))} class="row foot-shows" role="switch"
                        aria-checked={nova.desk.says(fact).to_string()} aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                        on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                            let list = doc.closest(ev.current, ".foot-list").filter(|_| ev.button == PointerButton::Primary);
                            if let Some(list) = list { doc.set_state(list, Pull(fact, ev.y, false)) }
                        }}
                        on:keydown={move |doc: &mut Document, ev: &mut Event| {
                            let to = match ev.key { Some(Key::Up) if ev.mods.alt => n.checked_sub(1), Some(Key::Down) if ev.mods.alt => Some(n + 1), _ => return };
                            taken(ev);
                            hand(doc, move |n| if let Some(to) = to { n.act(|d| d.put_in_foot(fact, to)) });
                        }}
                        on:click={press(move |n| n.act(|d| d.say_or_not(fact)))}>
                        <span class="ticks">if nova.desk.says(fact) { <i:check/> }</span><span class="fades">{name}</span>
                    </button>
                }
            </div>
        );
    }
}
