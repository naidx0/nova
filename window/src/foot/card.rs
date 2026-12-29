//! What a number at the bottom is made of, over it as long as the pointer rests there or the keyboard is on it.

use nova_desk::{Fact, Meter, words};
use stencil_ui::placement::Side;
use stencil_ui::top_layer::{Anchor, AnchorPlacement, AnchorSizing, InputTrap, LayerTier};
use stencil_ui::{Document, ExitTransition, NodeId, PxRect, WindowPx, ui};

use super::{Busy, front};
use crate::clock;
use crate::nova::Nova;
use crate::press::soon;

/// The pointer rests for so many seconds before it comes.
const AFTER: f64 = 0.2;
/// So long after it went from one number it comes at the next at once.
const NEXT: f64 = 0.15;
const ID: &str = "foot-card";

/// The number that it is about, whose plan that is, and its key.
type On = (Fact, String, String);

/// When the card is due, and whether it is there. On none: since when.
#[derive(Default)]
pub struct Rests {
    on: Option<On>,
    due: f64,
    said: bool,
}

pub fn over(nova: &mut Nova, on: On) {
    let clock = nova.clock;
    let it = nova.my::<Rests>();
    it.said = it.said && (it.on.is_some() || clock - it.due < NEXT);
    (it.on, it.due) = (Some(on), clock + AFTER);
}

pub fn out(nova: &mut Nova, key: &str) {
    // The pointer may be on the next one already.
    if nova.see::<Rests>().on.as_ref().is_some_and(|it| it.2 == key) {
        let clock = nova.clock;
        let it = nova.my::<Rests>();
        (it.on, it.due) = (None, clock);
    }
}

/// Something was pressed: it goes, and comes with the next number.
pub fn away(nova: &mut Nova) {
    if nova.see::<Rests>().on.is_some() {
        *nova.my::<Rests>() = Rests::default();
    }
}

/// Brings it when it is due, but not beside a sheet or a menu.
pub fn beat(doc: &mut Document, nova: &Nova) -> Option<f64> {
    let it = nova.see::<Rests>();
    if it.said || it.on.is_none() {
        if !nova.unseen
            && it.on.is_some()
            && let Some(card) = doc.get_element_by_id(ID)
        {
            position(doc, card, nova);
        }
        return None;
    }
    if nova.clock + 0.001 < it.due {
        return Some(it.due);
    }
    let lies = doc.top_layer().is_some();
    soon(doc, move |n| if lies { away(n) } else { n.my::<Rests>().said = true });
    None
}

fn now(nova: &Nova) -> Option<&On> {
    let it = nova.see::<Rests>();
    it.on.as_ref().filter(|_| it.said && !nova.unseen)
}

/// The pointer is on a number whose card is there or comes in a moment.
pub fn nears(nova: &Nova) -> bool {
    nova.see::<Rests>().on.as_ref().is_some_and(|it| it.0 != Fact::Plans)
}

/// What it is about.
pub fn fact(nova: &Nova) -> Option<Fact> {
    now(nova).map(|it| it.0)
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) {
    let (road, busy) = (front(nova), nova.see::<Busy>());
    let about = now(nova).and_then(|(fact, agent, key)| {
        let lines = if *fact == Fact::Plans {
            let (plan, lines) = nova.desk.plan_card(agent)?;
            let head = Meter { words: plan.plan, name: plan.name, said: Some(plan.at), ..Meter::default() };
            [head].into_iter().chain(lines).collect()
        } else {
            nova.desk.foot_card(road, *fact, busy.of(road)?, busy.minute(road))
        };
        Some((key, lines, busy.plot(road, *fact, false)))
    });
    let number = about.as_ref().and_then(|it| doc.get_element_by_id(&format!("says-{}", it.0)));
    let last = doc.get_element_by_id(ID).and_then(|card| doc.state::<Over>(card).copied());
    let way = match last.zip(number) {
        Some((last, number)) if last.number != number && doc.contains(last.number) => {
            doc.rect(number).raw().x.total_cmp(&doc.rect(last.number).raw().x) as i8
        }
        _ => last.map_or(0, |it| it.way),
    };
    let mut card = None;
    ui!(retain doc, at =>
        <div class="foot-cards">
            for (key, lines, line) in about.iter(), key = ID {
                <div ref={&mut card} id={ID} class="foot-card digits" role="tooltip" exit={ExitTransition::class("bye")}>
                    <div class="foot-ground"><i class="glass foot-glass" aria-hidden="true"></i>
                    <div class="foot-slides" class:foot-ahead={way > 0} class:foot-back={way < 0}>
                    for _ in [()], key = key.to_string() {
                    <div class="foot-body foot-way" exit={ExitTransition::class("bye")}>
                    for (n, it) in lines.iter().enumerate(), key = n {
                        <div class="foot-says-one">
                            <p class:foot-whose={it.said.is_some()}>{|doc: &mut Document, at| crate::usage::called(doc, at, it.parts())}if let Some(under) = &it.under { <i>{under}</i> }<b>if let Some(then) = it.said { {|doc: &mut Document, at| { let plan = it.words.clone(); clock::tells(doc, at, then, move |ms| words::aged(ms, &plan)) }} } else { {|doc: &mut Document, at| crate::count::awake(doc, at, &it.words)} }</b></p>
                            if let Some(limit) = &it.limit { {|doc: &mut Document, at| crate::usage::pace::bar(doc, at, limit, "foot-line", false)} } else if let Some(part) = it.part { <div class="foot-line" aria-hidden="true"><div style={format!("width: {:.1}%", part.clamp(0.012, 1.0) * 100.0)}></div></div> }
                            if n == 0 && let Some(line) = line { <div class="foot-small">{|doc: &mut Document, at| crate::chart::draw(doc, at, line)}</div> }
                        </div>
                    }
                    </div>
                    }
                    </div>
                    </div>
                </div>
            }
        </div>
    );
    // It is still seen on its way out, and lies over nothing any more.
    if card.is_none()
        && let Some(last) = doc.get_element_by_id(ID)
    {
        doc.retire_top_layer(last);
    }
    if let Some((card, number)) = card.zip(number) {
        doc.set_state(card, Over { number, way });
        doc.show_top_layer(card, LayerTier::Tooltip, InputTrap::None);
        position(doc, card, nova);
    }
}

#[derive(Clone, Copy)]
struct Over {
    number: NodeId,
    /// Where its number stands from the one before: to the right is 1.
    way: i8,
}

/// It has its size and its place.
pub fn fit(doc: &mut Document, nova: &Nova) {
    if let Some(ground) = doc.get_element_by_id(ID).and_then(|card| doc.children(card).first().copied()) {
        super::ground::goes_along(doc, ground, nova.larger());
    }
}

/// Centre the card on its number. It stands there at once, and `ground` draws the way.
fn position(doc: &mut Document, card: NodeId, nova: &Nova) {
    let Some(number) = doc.state::<Over>(card).map(|it| it.number).filter(|it| doc.contains(*it)) else { return };
    let mut at = doc.rect(number).raw();
    let zoom = nova.larger();
    let margin = 8.0 * zoom;
    let width = 256.0 * zoom;
    at.x = (at.x + (at.w - width) * 0.5).clamp(margin, (doc.viewport.w - margin - width).max(margin)).round();
    let place = AnchorPlacement {
        anchor: Anchor::Rect(PxRect::<WindowPx>::new(at)),
        prefer: Side::Above,
        gap: 6.0 * zoom,
        margin,
    };
    doc.set_layer_anchor_sizing(card, Some(place), AnchorSizing::Fit);
}
