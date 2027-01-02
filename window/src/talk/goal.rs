//! A goal at the box: what one can change before it begins, in the question, and how far it is, over the box.

use nova_desk::{Question, View, goals};
use nova_model::{AskId, Goal, ItemId, Stage, ThingId};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use crate::nova::Nova;
use crate::press::{hand, press, taken, typing};

/// What was written in the three fields of a question: the command, the turns, the share of the plan. The desk keeps it beside
/// the words of the box, so it is there when the question was put aside and opened again, also after a new start.
type Written = [Option<String>; 3];

/// It stands among what is filled in for that question, and is no answer on a card (that is the one before it).
const WRITTEN: usize = 1;

fn written(nova: &Nova, thing: ThingId, ask: AskId) -> Written {
    let is = nova.desk.in_cards(thing, ItemId(ask.0)).find(|it| it.0 == WRITTEN);
    is.and_then(|it| serde_json::from_str(it.1).ok()).unwrap_or_default()
}

/// Without the command, which has a field.
pub fn asks<'a>(nova: &Nova, thing: ThingId, q: &Question<'a>) -> &'a str {
    let command = nova.desk.begins(thing, q.id).map_or("", |it| &it.command);
    q.text.strip_suffix(command).unwrap_or(q.text)
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, q: &Question) -> NodeId {
    let Some(it) = nova.desk.begins(thing, q.id) else { return at };
    let (why, limits) = q.why.rsplit_once('\n').unwrap_or((q.why, ""));
    // Of a plan that says nothing of itself there is no share.
    let plan = limits.split_once("% of ").map(|(_, plan)| plan);
    let id = q.id;
    let [command, turns, share] = written(nova, thing, id);
    let command = command.unwrap_or_else(|| it.command.clone());
    let (turns, share) = (turns.unwrap_or(it.turns.to_string()), share.unwrap_or(it.share.to_string()));
    ui!(retain doc, at =>
        <div class="goal-begins">
            {|doc: &mut Document, at| field(doc, at, thing, id, (0, "The command that decides"), &command)}
            <p class="why">{why}</p>
            <p class="goal-limits">"Then the agent goes on by itself, at most"
                <span>{|doc: &mut Document, at| field(doc, at, thing, id, (1, "Turns at most"), &turns)}</span>
                <span>{if plan.is_some() { "turns and" } else { "turns." }}</span>
                if let Some(plan) = plan { <span>{|doc: &mut Document, at| field(doc, at, thing, id, (2, "Percent of the plan at most"), &share)}</span> <span>{format!("% of {plan}")}</span> }
            </p>
        </div>
    )
}

/// One can write in it. Enter begins.
fn field(
    doc: &mut Document,
    at: NodeId,
    thing: ThingId,
    ask: AskId,
    (which, name): (usize, &str),
    begins: &str,
) -> NodeId {
    let id = format!("goal-{which}-{}", ask.0);
    let fresh = doc.get_element_by_id(&id).is_none();
    let node = ui!(retain doc, at =>
        <input id={id} class="types" class:goal-command={which == 0} class:goal-limit={which > 0} type="text" autocomplete="off" aria-label={name}
            on:click={|_: &mut Document, ev: &mut Event| ev.stop()}
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| {
                let mut all = written(n, thing, ask);
                all[which] = Some(text);
                n.act(|d| d.fills_card(thing, ItemId(ask.0), WRITTEN, serde_json::to_string(&all).ok()));
            })}
            on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) {
                taken(ev);
                hand(doc, move |n| _ = self::begins(n, thing, ask));
            }}/>
    );
    if fresh {
        doc.sync_input_value(node, FieldIdentity::Stable, begins);
    }
    node
}

/// It begins with what stands in the fields. False: this question begins no goal.
pub fn begins(nova: &mut Nova, thing: ThingId, ask: AskId) -> bool {
    let Some(it) = nova.desk.begins(thing, ask) else { return false };
    let (was, plain) = ([it.turns, it.share], it.command.clone());
    let [command, turns, share] = written(nova, thing, ask);
    let number = |it: Option<String>, was| it.map_or(Some(was), |it| it.trim().parse().ok().filter(|it| *it > 0));
    let (Some(turns), Some(share)) = (number(turns, was[0]), number(share, was[1])) else {
        nova.tell("Both limits have to be numbers from 1 on.");
        return true;
    };
    nova.act(|d| d.fills_card(thing, ItemId(ask.0), WRITTEN, None));
    nova.act_then_type(|d| d.begin_goal(thing, ask, command.unwrap_or(plain), turns, share));
    true
}

/// At the right over the box: what it works towards, its numbers and the turn that it is at. A press shows what changed.
pub fn line(doc: &mut Document, at: NodeId, thing: ThingId, it: &Goal) -> NodeId {
    let (numbers, wished) = (goals::numbers(it), it.is == Stage::Wished);
    let far = if wished { "looks for a check".into() } else { format!("{} of {}", it.turn, it.turns) };
    let heard = format!("Goal: {}, {numbers}, {far}. What it changed", it.words);
    ui!(retain doc, at =>
        <button class="step-now goal-now" aria-label={heard} on:click={press(move |n| n.act(|d| d.go(View::Changes(thing))))}>
            <span class="fades">{&it.words}</span>
            if !numbers.is_empty() { <span class="digits goal-numbers">{|doc: &mut Document, at| crate::count::bare(doc, at, &numbers)}</span> }
            <span class="digits of" style:--letters={if wished { 0 } else { 2 * it.turns.to_string().len() + 2 }}>{|doc: &mut Document, at| crate::count::bare(doc, at, &far)}</span>
        </button>
    )
}
