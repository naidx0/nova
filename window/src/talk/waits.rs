//! Pending messages share the conversation scroll and keep their place in delivery order.

use nova_desk::{Waits, words};
use nova_model::{ItemId, ThingId, first_line, parts::Back, waiting::Words};
use stencil_ui::gfx::Vec2;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ScrollBlock, ui};
use stencil_window::system::OpenDialog;

use super::given;
use crate::float::{self, Under};
use crate::glide;
use crate::nova::Nova;
use crate::press::{hand, in_groups, item as line, press, soon, taken, typing};
use crate::shown::{self, card};
use crate::start::Icon;

/// So far the pointer goes before a press is no press any more.
const FAR: f32 = 6.0;

/// The one that was pressed, where, and whether it is pulled.
struct Pull(ThingId, ItemId, f32, bool);

/// Offsets within the conversation, before a removal or a reorder.
#[derive(Default)]
pub(super) struct Stood {
    origin: f32,
    rows: Vec<(NodeId, f32)>,
}

fn field_id(thing: ThingId) -> String {
    format!("waits-field-{thing}")
}

pub(super) fn line_id(item: ItemId) -> String {
    format!("waits-{item}")
}

/// Its place, which is empty while nothing waits.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let all = nova.desk.said_waiting(thing);
    let several = nova.desk.moves_waiting(thing) && all.iter().filter(|it| !it.there).count() > 1;
    let late = nova.desk.changed_late(thing);
    let some = late.is_some() || !all.is_empty();
    let mut field = None;
    let place = ui!(retain doc, at =>
        <div class="waits-place">
            if some {
                <div class="waits-box talk-row" role="group" aria-label="Pending messages">
                    <div class="waits-all" on:pointermove={|doc: &mut Document, ev: &mut Event| pulls(doc, ev)}
                        on:pointerup={|doc: &mut Document, ev: &mut Event| _ = doc.take_state::<Pull>(ev.current)}
                        on:lostpointercapture={|doc: &mut Document, ev: &mut Event| _ = doc.take_state::<Pull>(ev.current)}>
                        if let Some(late) = late {
                            <div class="waits-one">{|doc: &mut Document, at| changed_late(doc, at, nova, thing, late)}</div>
                        }
                        for it in all.iter(), key = it.item.0 {
                            <div class="waits-one">
                                if let Some(edit) = it.edit {
                                    {|doc: &mut Document, at| { let (node, its) = changes(doc, at, nova, thing, it, edit); field = Some((its, edit.text.as_str())); node }}
                                } else {
                                    {|doc: &mut Document, at| one(doc, at, nova, thing, it, several && !it.there)}
                                }
                            </div>
                        }
                    </div>
                </div>
            }
        </div>
    );
    if let Some((field, text)) = field {
        doc.sync_input_value(field, FieldIdentity::Stable, text);
    }
    place
}

/// A minimised window may get no layout passes at all until it appears again.
pub fn uncovered(doc: &mut Document) {
    for list in doc.query_all(".waits-all").unwrap_or_default() {
        doc.take_state::<Stood>(list);
    }
}

/// Glide only the bubbles that move. The talk already follows a send and respects reading further up.
pub fn moves(doc: &mut Document, list: NodeId, scroll: NodeId) {
    if crate::pace::at_once(doc) {
        doc.take_state::<Stood>(list);
        return;
    }
    let lines = doc.query_all_in(list, ".waits-one").unwrap_or_default();
    let was = doc.take_state::<Stood>(list).unwrap_or_default();
    let now: Vec<_> = lines.into_iter().map(|node| (node, doc.offset_in(node, list).y)).collect();
    // Only an actual change of order or membership starts motion. Reflow can move the
    // entire conversation, and any movement taken up by scrolling is already accounted for.
    let origin = doc.offset_in(list, scroll).y - doc.node(scroll).scroll.y;
    if now.iter().map(|it| it.0).ne(was.rows.iter().map(|it| it.0)) {
        // An answer growing during a removal moves every remaining bubble, even the first.
        let shift = was.origin - origin;
        for &(node, y) in &now {
            if let Some((_, from)) = was.rows.iter().find(|it| it.0 == node) {
                let by = (from - y) + shift;
                if by.abs() <= 0.5 {
                    continue;
                }
                // The status line makes a bubble taller than a list row. Give longer moves
                // more time on the same curve, but keep a long reorder under a third of a second.
                let distance = (by + glide::off(doc, node).y).abs();
                let duration = (f64::from(distance) * 2.75).clamp(glide::SLIDES, 300.0);
                glide::goes(doc, node, Vec2::new(0.0, by), duration);
            }
        }
    }
    doc.set_state(list, Stood { origin, rows: now });
}

/// The hand goes over the lines, and the one that it holds goes along.
fn pulls(doc: &mut Document, ev: &Event) {
    let list = ev.current;
    let Some(Pull(thing, item, from, pulled)) = doc.state_mut::<Pull>(list) else { return };
    if !*pulled && (ev.y - *from).abs() < FAR {
        return;
    }
    let (thing, item, first) = (*thing, *item, !std::mem::replace(pulled, true));
    if first {
        doc.deny_click();
        doc.set_pointer_capture(list);
    }
    // Those in the turn stand on top, and nothing goes before them. The one in the hand counts for none, and the others where
    // they will stand and not where they glide: else two that differ in height change their places again and again.
    let held = doc.get_element_by_id(&line_id(item)).and_then(|it| doc.closest(it, ".waits-line"));
    let hand = ev.y - doc.rect(list).raw().y;
    let others = doc.query_all_in(list, ".waits-moves").unwrap_or_default().into_iter().filter(|it| Some(*it) != held);
    let above = others.filter(|it| doc.offset_in(*it, list).y + doc.rect(*it).raw().h / 2.0 <= hand);
    let to = above.count();
    soon(doc, move |n| n.act(|d| d.place_waiting(thing, item, to)));
}

/// What was given to a card, or changed in the numbers of an answer, goes back there, and can be sent again as soon as this
/// waits no more. False: nothing there has it.
fn card_has(nova: &mut Nova, thing: ThingId, item: ItemId, writes: bool) -> bool {
    let all = nova.desk.said_waiting(thing);
    let Some(it) = all.iter().find(|it| it.item == item && it.changes) else { return false };
    let (text, files) = (it.text.to_owned(), it.files.to_vec());
    shown::comes_back(nova, thing, item, (&text, &files), [writes, true])
}

/// The person presses it, and writes in it.
fn edit(nova: &mut Nova, thing: ThingId, item: ItemId) {
    if card_has(nova, thing, item, true) {
        return goes(nova, thing, item);
    }
    if nova.act(|d| d.edit(thing, item)) {
        writes(nova, thing);
    } else if nova.desk.edits(thing).is_none() {
        nova.focus_box();
    }
}

fn writes(nova: &mut Nova, thing: ThingId) {
    // In somebody else's room its words come into the box.
    if nova.desk.edits(thing).is_none() {
        return nova.focus_box();
    }
    nova.later(move |doc, _| {
        let Some(field) = doc.get_element_by_id(&field_id(thing)) else { return };
        doc.focus(field);
        let end = doc.input_value(field).chars().count();
        doc.select_input_range(field, end, end);
        let edit = doc.closest(field, ".waits-edit").unwrap_or(field);
        doc.scroll_into_view(edit, ScrollBlock::Nearest);
        // The talk scrolls behind its dock. Keep the edit buttons above it too.
        if let Some(scroll) = doc.closest(edit, ".talk-scroll")
            && let Some(talk) = doc.closest(scroll, ".talk")
            && let Some(dock) = doc.query_all_in(talk, ".dock").ok().and_then(|nodes| nodes.first().copied())
        {
            let at = doc.rect(edit).raw();
            let by = at.y + at.h + 6.0 - doc.rect(dock).raw().y;
            if by > 0.0 {
                doc.set_scroll(scroll, 0.0, doc.node(scroll).scroll.y + by);
            }
        }
    });
}

/// With the up arrow out of the empty box to the last of them. Nothing waits: to what the person said before.
pub fn from_box(nova: &mut Nova, thing: ThingId, down: bool) {
    if !down && nova.desk.paper(thing).text.is_empty() && nova.act(|d| d.edit_next(thing, false)) {
        return writes(nova, thing);
    }
    if nova.act(|d| d.said_before(thing, down)) {
        at_its_end(nova, thing, down);
    }
}

/// The next press goes on: of several lines the first is where one goes up from.
fn at_its_end(nova: &mut Nova, thing: ThingId, down: bool) {
    nova.later(move |doc, _| {
        let Some(field) = doc.get_element_by_id(&crate::nova::box_id(thing)) else { return };
        let text = doc.input_value(field);
        let at = if down || !text.contains('\n') { text.chars().count() } else { 0 };
        doc.select_input_range(field, at, at);
    });
}

fn keeps(nova: &mut Nova, thing: ThingId) {
    if !nova.act(|d| d.keep_edit(thing)) {
        gone(nova, thing);
    }
    nova.focus_box();
}

fn removes(nova: &mut Nova, thing: ThingId, item: ItemId) {
    card_has(nova, thing, item, false);
    goes(nova, thing, item);
    nova.focus_box();
}

fn goes(nova: &mut Nova, thing: ThingId, item: ItemId) {
    if nova.act(|d| d.remove(thing, item)) {
        gone(nova, thing);
    }
}

fn gone(nova: &mut Nova, thing: ThingId) {
    nova.tell_with("Removed", words::UNDO, move |n| n.act(|d| d.undo_removed(thing)));
}

fn now(nova: &mut Nova, thing: ThingId, item: ItemId) {
    nova.act_then_type(|d| {
        if d.edits(thing).is_some_and(|it| it.0 == item) {
            d.keep_edit(thing);
        }
        d.send_now(thing, item);
    });
}

/// What one can do with it, each with its key.
fn choices(nova: &mut Nova, thing: ThingId, item: ItemId, at: Under) {
    let all = nova.desk.said_waiting(thing);
    let Some(it) = all.iter().find(|it| it.item == item) else { return };
    let moves: Vec<_> = all.iter().filter(|it| !it.there).map(|it| it.item).collect();
    let place = moves.iter().position(|it| *it == item).filter(|_| nova.desk.moves_waiting(thing));
    let keys = |on_a_mac: &'static str, else_: &'static str| if cfg!(target_os = "macos") { on_a_mac } else { else_ };
    let step = |down| move |n: &mut Nova| n.act(|d| d.step_waiting(thing, item, down));
    let all = in_groups([
        vec![
            it.now.then(|| {
                line(Icon::ArrowUp, words::SEND_NOW, move |n| now(n, thing, item))
                    .keys(keys("\u{2325}\u{23ce}", "Alt+Enter"))
            }),
            it.changes
                .then(|| line(Icon::Pencil, "Change", move |n| edit(n, thing, item)).keys(keys("\u{23ce}", "Enter"))),
        ],
        vec![
            place
                .filter(|at| *at > 0)
                .map(|_| line(Icon::ChevronUp, "Up", step(false)).keys(keys("\u{2325}\u{2191}", "Alt+\u{2191}"))),
            place
                .filter(|at| at + 1 < moves.len())
                .map(|_| line(Icon::ChevronDown, "Down", step(true)).keys(keys("\u{2325}\u{2193}", "Alt+\u{2193}"))),
            nova.desk.joins(thing, item).map(|_| {
                let joins =
                    line(Icon::Plus, "Join with the one before", move |n| n.act(|d| d.join_waiting(thing, item)));
                joins.keys(keys("\u{2325}\u{21e7}\u{2191}", "Alt+Shift+\u{2191}"))
            }),
        ],
        vec![it.changes.then(|| {
            line(Icon::Trash, "Remove", move |n| removes(n, thing, item)).keys(keys("\u{232b}", "Backspace"))
        })],
    ]);
    if !all.is_empty() {
        nova.menu(at, "Message that waits", all);
    }
}

/// The same with a key, on the line and in its field. False: this key is none of them.
fn keys(doc: &mut Document, ev: &mut Event, thing: ThingId, item: ItemId) -> bool {
    let mods = ev.mods;
    match ev.key {
        Some(Key::Up) if mods.alt && mods.shift && !mods.primary => {
            hand(doc, move |n| n.act(|d| d.join_waiting(thing, item)))
        }
        Some(key @ (Key::Up | Key::Down)) if mods.alt && !mods.shift && !mods.primary => {
            hand(doc, move |n| n.act(|d| d.step_waiting(thing, item, key == Key::Down)));
        }
        // With Ctrl it is for when the agent is done, here as in the box, and that is what it waits for.
        Some(Key::Enter) if mods.alt && !mods.shift && !mods.primary => hand(doc, move |n| now(n, thing, item)),
        _ => return false,
    }
    taken(ev);
    true
}

fn says(nova: &Nova, text: &str, files: &[String]) -> String {
    match (first_line(text), files) {
        ("", [first, ..]) => nova.desk.is_called(first).to_string(),
        (line, _) => line.to_owned(),
    }
}

/// What there is to know of it. The message itself has the room.
fn noted(doc: &mut Document, at: NodeId, it: &Waits) -> NodeId {
    let says = it.note.as_deref().unwrap_or_default();
    ui!(retain doc, at =>
        <span class="waits-note" role="status" title={if it.short.is_some() { says } else { "" }}><span class="fades">{it.short.unwrap_or(says)}</span></span>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Waits, moves: bool) -> NodeId {
    let (item, says) = (it.item, says(nova, it.text, it.files));
    let back = Back::read(it.text);
    let changes = it.changes;
    let many = it.files.len();
    ui!(retain doc, at =>
        <div class="waits-line" class:waits-moves={!it.there} class:waits-queued={!it.sent} class:waits-late={!changes}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                let list = doc.closest(ev.current, ".waits-all").filter(|_| moves && ev.button == PointerButton::Primary);
                if let Some(list) = list { doc.set_state(list, Pull(thing, item, ev.y, false)) }
                float::asks(doc, ev, move |n, at| choices(n, thing, item, at));
                // Else the box asks too, at the same place, and that closes this one.
                if ev.button == PointerButton::Secondary { ev.stop() }
            }}>
            <span class="waits-grip" class:none={!moves} aria-hidden="true"></span>
            <button id={line_id(item)} class="waits-says" title={if changes { "Change it" } else if it.there { words::TOO_LATE } else { "" }} aria-label={format!("Waits: {says}")} aria-disabled={(!changes).to_string()}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    if keys(doc, ev, thing, item) { return }
                    if let Some(Key::Backspace | Key::Delete) = ev.key && changes {
                        taken(ev);
                        hand(doc, move |n| removes(n, thing, item));
                    }
                }}
                on:click={press(move |n| edit(n, thing, item))}>
                if let Some(back) = &back { {|doc: &mut Document, at| card::bubble(doc, at, back)} }
                else { <span class="waits-words">{if it.text.trim().is_empty() { says.as_str() } else { it.text }}</span> }
            </button>
            <div class="waits-under">
                if many > 0 && !it.text.trim().is_empty() { <span class="waits-files" title={if many == 1 { "1 file".to_owned() } else { format!("{many} files") }}><i:{Icon::Paperclip} class="small"/>{many}</span> }
                if it.note.is_some() { {|doc: &mut Document, at| noted(doc, at, it)} }
                else if !it.there { <span class="waits-next" role="status">{words::QUEUED}</span> }
                <span class="waits-acts">
                    if it.now { <button class="act bare waits-now" title={words::WHAT_NOW} on:click={press(move |n| now(n, thing, item))}>{words::SEND_NOW}</button> }
                    <button id={format!("waits-more-{item}")} class="icon small waits-more" title="More" aria-label={format!("More for {says}")} aria-haspopup="menu"
                        on:click={press(move |n| choices(n, thing, item, Under::Node(format!("waits-more-{item}"))))}><i:more-horizontal/></button>
                    if changes { <button class="icon small waits-away" title="Remove" aria-label={format!("Remove {says}")} on:click={press(move |n| removes(n, thing, item))}><i:{Icon::X12} class="small"/></button> }
                </span>
            </div>
        </div>
    )
}

/// The old words were read before these could go, and the window that they were written in is gone.
fn changed_late(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, late: &Words) -> NodeId {
    let says = says(nova, &late.text, &late.files);
    ui!(retain doc, at =>
        <div class="waits-line waits-changed" role="status">
            <span class="waits-grip none" aria-hidden="true"></span>
            <span class="waits-says" title={late.text.clone()}><span class="waits-words">{&says}</span></span>
            <div class="waits-under">
                <span class="waits-note"><span class="fades">{words::CHANGED_LATE}</span></span>
                <span class="waits-acts">
                    <button class="act bare waits-goes-late" aria-label={format!("Send {says}")} on:click={press(move |n| n.act_then_type(|d| _ = d.late_goes(thing, true)))}>"Send"</button>
                    <button class="act bare waits-drops-late" aria-label={format!("Take away {says}")} on:click={press(move |n| {
                        if let Some(words) = n.act(|d| d.late_goes(thing, false)) {
                            n.tell_with("Removed", words::UNDO, move |n| n.act(|d| d.late_back(thing, &words)));
                        }
                        n.focus_box();
                    })}>"Take away"</button>
                </span>
            </div>
        </div>
    )
}

/// It is written in, where it stands.
fn changes(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Waits, edit: &Words) -> (NodeId, NodeId) {
    let (item, mut field) = (it.item, NodeId::default());
    let (model, effort) = nova.desk.pick_words_of(thing, edit.pick.as_ref());
    let whole = ui!(retain doc, at =>
        <div class="waits-edit" class:waits-moves={!it.there}>
            <textarea ref={&mut field} id={field_id(thing)} class="waits-field" rows="1" aria-label="Message that waits"
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| n.act(|d| d.edited(thing, |it| it.text = text)))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| written(doc, ev, thing, item)}></textarea>
            <div class="waits-with">
                <button class="icon small" title="Add files" aria-label="Add files" on:click={press(move |n| adds(n, thing))}><i:plus/></button>
                for (i, path) in edit.files.iter().enumerate(), key = path.clone() {
                    <button class="act chip" title={given::title(nova, path)} aria-label={format!("{}, take away", nova.desk.is_called(path))}
                        on:click={press(move |n| { n.act(|d| d.edited(thing, |it| if i < it.files.len() { it.files.remove(i); })); writes(n, thing); })}><i:{given::of(nova, path)}/><span class="fades">{nova.desk.is_called(path)}</span><i:{Icon::X12} class="small"/></button>
                }
                if !it.there {
                    <button id={format!("waits-model-{thing}")} class="act bare waits-model" aria-haspopup="dialog" aria-label={format!("Model {model} {effort}")}
                        on:click={press(move |n| super::models::open_waiting(n, thing))}><span class="fades">{&model}</span>if !effort.is_empty() { <span class="effort">{&effort}</span> }</button>
                }
                <span class="with-grows"></span>
                if it.note.is_some() { {|doc: &mut Document, at| noted(doc, at, it)} }
                <span class="waits-ends">
                    <button class="act bare waits-cancel" title="Escape" on:click={press(move |n| n.act_then_type(|d| d.let_go(thing)))}>{words::CANCEL}</button>
                    <button class="act pill waits-keep" title="Enter" on:click={press(move |n| keeps(n, thing))}>"Keep"</button>
                </span>
            </div>
        </div>
    );
    (whole, field)
}

fn written(doc: &mut Document, ev: &mut Event, thing: ThingId, item: ItemId) {
    if keys(doc, ev, thing, item) {
        return;
    }
    let alone = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
    let (caret, text) = (doc.node(ev.current).input().caret(), doc.input_value(ev.current));
    let single = !text.contains('\n');
    let (first, last) = (caret == 0 || single, single || caret >= text.len());
    match ev.key {
        Some(Key::Enter) if !ev.mods.shift && !ev.mods.alt => {
            ev.prevent();
            hand(doc, move |n| keeps(n, thing));
        }
        Some(Key::Escape) if alone => {
            taken(ev);
            hand(doc, move |n| n.act_then_type(|d| d.let_go(thing)));
        }
        Some(Key::Up) if alone && first => {
            ev.prevent();
            hand(doc, move |n| {
                if n.act(|d| d.edit_next(thing, false)) {
                    writes(n, thing)
                } else if n.desk.edits(thing).is_none() {
                    n.focus_box()
                } else if n.desk.paper(thing).text.is_empty() && n.act(|d| d.said_before(thing, false)) {
                    // Before the first that waits is what was said last.
                    keeps(n, thing);
                    at_its_end(n, thing, false);
                }
            });
        }
        // Behind the last of them is the box.
        Some(Key::Down) if alone && last => {
            ev.prevent();
            hand(doc, move |n| if n.act(|d| d.edit_next(thing, true)) { writes(n, thing) } else { keeps(n, thing) });
        }
        _ => {}
    }
}

fn adds(nova: &mut Nova, thing: ThingId) {
    if nova.desk.is_far(thing) {
        // They go there with the box, which waits for them.
        return nova.tell("Add files in the box. Those of a message that waits on another computer stay as they are.");
    }
    let dialog = OpenDialog { multiple: true, ..OpenDialog::default() };
    nova.choose(dialog, move |n, all| {
        n.act(|d| {
            d.edited(thing, |it| {
                for path in all.into_iter().map(|it| it.to_string_lossy().into_owned()) {
                    if !it.files.contains(&path) {
                        it.files.push(path);
                    }
                }
            });
        });
        writes(n, thing);
    });
}
