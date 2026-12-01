//! Settings > Agents, the per-agent verbs the core already has (T69 to T72): a custom command run on an agent's own CLI
//! with its output in a card under the field, a handoff of the open thread to another agent, the failover chain, the
//! CLI's modes, and the models each installed CLI lists. Each draws only on the person's data (the agent programs
//! `clis` found) and calls the core's verb; nothing here keeps its own copy of what the core saves.

use gpui::prelude::FluentBuilder;
use gpui::{div, px, App, AppContext, Div, ElementId, Entity, Global, InteractiveElement, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, pill_host, Button, TextField};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_3};

use super::clis::{self, Cli};
use super::clis::SignIn;
use super::ui::{brand, choice_of, meta, row, open_section, Row};

/// The state the verbs on the Agents tab keep between draws (what the person typed, what a run printed).
pub struct AgentPage {
    /// The custom command's words.
    pub field: Entity<TextField>,
    /// The agent (core id) the custom command runs on; `None`: the first installed one.
    pub target: Option<String>,
    pub running: bool,
    /// What the last run printed: whether it exited 0, and its text.
    pub output: Option<(bool, String)>,
    pub folded: bool,
    pub scroll: ScrollHandle,
    /// The agent (core id) the Handoff pill hands the latest thread to; `None`: the first other installed one.
    pub handoff_to: Option<String>,
    /// Each agent's modes as its CLI listed them (read once, in the background).
    pub modes: std::collections::BTreeMap<String, Vec<String>>,
    asked_modes: std::collections::BTreeSet<String>,
    /// The models the CLIs listed, as the core's registry holds them (read on first use, again after a refresh).
    pub models: Option<nova_data::sequence_core::providers::Registry>,
}

struct Held(Entity<AgentPage>);

impl Global for Held {}

/// The page state, created on first use.
pub fn page(cx: &mut App) -> Entity<AgentPage> {
    if let Some(h) = cx.try_global::<Held>() {
        return h.0.clone();
    }
    let field = cx.new(|cx| TextField::new("Words to run on its CLI, like mcp list", Role::BODY, cx).pill());
    let e = cx.new(|_| AgentPage { field: field.clone(), target: None, running: false, output: None, folded: false, scroll: ScrollHandle::new(), handoff_to: None, modes: Default::default(), asked_modes: Default::default(), models: None });
    field.update(cx, |f, _| f.on_submit(|_, _, cx| run_custom(cx)));
    cx.set_global(Held(e.clone()));
    e
}

/// The agent programs installed on this computer, as the page checked them (empty without the person's data).
pub fn installed(cx: &mut App) -> Vec<Cli> {
    clis::clis(cx).map(|e| e.read(cx).list.iter().filter(|c| c.installed()).cloned().collect()).unwrap_or_default()
}

/// The agent a command runs on: the one picked, else the first installed.
pub fn target_of(page: &AgentPage, list: &[Cli]) -> Option<Cli> {
    page.target.as_ref().and_then(|k| list.iter().find(|c| c.kind == *k)).or(list.first()).cloned()
}

/// Run: the words on the agent's CLI (`agent_custom_command`); its output lands in the card under the field.
pub fn run_custom(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let p = page(cx);
    if p.read(cx).running {
        return;
    }
    let list = installed(cx);
    let Some(cli) = target_of(p.read(cx), &list) else {
        p.update(cx, |p, _| p.output = Some((false, "No coding app is installed.".into())));
        cx.refresh_windows();
        return;
    };
    let command = p.read(cx).field.read(cx).text().to_string();
    p.update(cx, |p, _| p.running = true);
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.agent_custom_command(cli.kind.clone(), command)) });
    cx.spawn(async move |cx| {
        let done = task.await;
        let _ = cx.update(|cx| {
            p.update(cx, |p, _| {
                p.running = false;
                p.folded = false;
                p.output = Some(match done {
                    Ok(r) => (r.ok, r.output),
                    Err(e) => (false, e),
                });
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The output card under the field: a header with what it is and a fold control, then the text in mono, scrolling inside
/// the card past [`OUTPUT_CAP`] (the chat's code card, folded to its first line the same way).
pub const OUTPUT_CAP: f32 = 240.0;

fn output_card(ok: bool, text: &str, folded: bool, scroll: &ScrollHandle, window: &mut gpui::Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let code = text.replace("\r\n", "\n").trim_end_matches('\n').replace('\t', "    ");
    let first: String = code.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().to_string();
    let id = ElementId::Name("custom-fold".into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let fold = div()
        .id(id)
        .debug_selector(|| "custom-fold".into())
        .size(u(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(nova_kit::units::radius::BUTTON))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(|_, w, cx| {
            let p = page(cx);
            p.update(cx, |p, _| p.folded = !p.folded);
            w.refresh();
        })
        .child(nova_kit::icons::turned(icon("chevron-right", 12., mix(t.text3, t.text1, h)), 90. * nova_kit::controls::turn_mix("agent-output-turn", !folded, window, cx)));
    let head = div()
        .h(u(32.))
        .pl(u(12.))
        .pr(u(sp_3))
        .flex()
        .items_center()
        .gap(u(10.))
        .child(label(if ok { "Output" } else { "Failed" }, Role::META, if ok { t.text3 } else { t.bad_text }).flex_none())
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().when(folded, |d| d.child(mono(SharedString::from(first), 12.5, t.text2))))
        .child(fold);
    let body = (!folded).then(|| {
        div().relative().child(
            div()
                .id("custom-scroll")
                .debug_selector(|| "custom-scroll".into())
                .max_h(px(OUTPUT_CAP))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(div().px(u(12.)).pb(u(10.)).text_size(u(nova_kit::typeface::Role::CODE.size)).line_height(u(nova_kit::typeface::line_of(nova_kit::typeface::Role::CODE))).font_family(nova_kit::typeface::MONO).text_color(t.text1).debug_selector(|| "custom-output".into()).child(code)),
        )
    });
    div().debug_selector(|| "custom-card".into()).w_full().min_w(px(0.)).rounded(u(nova_kit::units::radius::CARD)).bg(t.fill).flex().flex_col().child(head).children(body)
}

/// The Custom command card: the agent it runs on, a pill field for the words, Run, and the output under them.
pub fn custom_card(window: &mut gpui::Window, cx: &mut App) -> Option<Div> {
    let list = installed(cx);
    if list.is_empty() {
        return None;
    }
    let p = page(cx);
    let (field, running, output, folded, scroll, target) = {
        let p = p.read(cx);
        (p.field.clone(), p.running, p.output.clone(), p.folded, p.scroll.clone(), target_of(p, &list))
    };
    let target = target?;
    let names: Vec<SharedString> = list.iter().map(|c| c.name.clone()).collect();
    let kinds = list.clone();
    let pick = choice_of("custom-agent", target.name.clone(), names).lead(brand(&target.kind, 12., cx)).on_pick(move |name, w, cx| {
        if let Some(c) = kinds.iter().find(|c| c.name == name) {
            let kind = c.kind.clone();
            page(cx).update(cx, |p, _| p.target = Some(kind));
        }
        w.refresh();
    });
    let run = if running { Button::setting("custom-run", "Running", nova_kit::controls::ButtonKind::Secondary).disabled() } else { Button::setting("custom-run", "Run", nova_kit::controls::ButtonKind::Secondary).on_click(|_, _, cx| run_custom(cx)) };
    let mut body = div().px(u(14.)).py(u(12.)).flex().flex_col().gap(u(10.)).child(
        div().flex().items_center().gap(u(8.)).child(pick).child(div().debug_selector(|| "custom-field".into()).flex_1().child(pill_host(&field, None, false, cx))).child(div().debug_selector(|| "custom-run".into()).child(run)),
    );
    body = body.child(meta("Runs on the coding app's own CLI; the words follow its name.", cx));
    if let Some((ok, text)) = output {
        body = body.child(output_card(ok, &text, folded, &scroll, window, cx));
    }
    Some(open_section("Custom command", None, cx).child(body))
}

/// Latest thread cached briefly per Api so Settings > Agents does not load all threads from SQLite on every frame.
fn latest_thread_cached(api: &std::sync::Arc<nova_data::Api>) -> Option<(i64, SharedString, String)> {
    use std::time::{Duration, Instant};
    type Entry = (usize, Instant, Option<(i64, SharedString, String)>);
    thread_local! {
        static CACHE: std::cell::RefCell<Option<Entry>> = const { std::cell::RefCell::new(None) };
    }
    let ptr = std::sync::Arc::as_ptr(api) as usize;
    if let Some(hit) = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(p, at, _)| *p == ptr && at.elapsed() < Duration::from_secs(3))
            .map(|(_, _, v)| v.clone())
    }) {
        return hit;
    }
    let val = api.list_threads().ok().and_then(|v| v.into_iter().next()).map(|t| (t.id, SharedString::from(t.title), t.agent));
    CACHE.with(|c| *c.borrow_mut() = Some((ptr, Instant::now(), val.clone())));
    val
}

/// Handoff (T70): the latest thread goes on with another agent (`thread_handoff` posts "Handed off to <agent>" in it and
/// the next turn runs on that agent). `None` when there is no thread or no one to hand it to.
fn handoff_of(cx: &mut App) -> Option<(i64, SharedString, Cli, Vec<Cli>)> {
    let api = nova_data::api(cx)?;
    let (id, title, agent) = latest_thread_cached(&api)?;
    let list = installed(cx);
    let chosen = page(cx).read(cx).handoff_to.clone();
    let to = chosen.and_then(|k| list.iter().find(|c| c.kind == k).cloned()).or_else(|| list.iter().find(|c| c.kind != agent).cloned())?;
    Some((id, title, to, list))
}

/// Hands thread `id` to `to`; a refusal shows as a toast.
pub fn handoff(id: i64, to: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if let Err(e) = api.thread_handoff(id, to.to_string()) {
        nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not hand off the thread").detail(e), cx);
    }
    cx.refresh_windows();
}

/// The Hand-offs card's row for the latest thread: who it goes to and the Handoff pill.
pub fn handoff_row(cx: &mut App) -> Option<Row> {
    let (id, title, to, list) = handoff_of(cx)?;
    let names: Vec<SharedString> = list.iter().map(|c| c.name.clone()).collect();
    let kinds = list.clone();
    let pick = choice_of("handoff-agent", to.name.clone(), names).lead(brand(&to.kind, 12., cx)).on_pick(move |name, w, cx| {
        if let Some(c) = kinds.iter().find(|c| c.name == name) {
            let kind = c.kind.clone();
            page(cx).update(cx, |p, _| p.handoff_to = Some(kind));
        }
        w.refresh();
    });
    let kind = to.kind.clone();
    let go = Button::setting("handoff-go", "Handoff", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| handoff(id, &kind, cx));
    Some(row("handoff-row", "Hand off the latest thread").flush().role(Role::BODY).sub(title).right(pick).right(div().debug_selector(|| "handoff-go".into()).child(go)).last(false))
}

/// The chain after picking `pick` (`None`: no agent) in slot `slot` of `chain`: the slots before it stay, a pick takes the
/// slot (the core drops repeats and the agent itself), no pick ends the chain there.
pub fn chain_with(chain: &[String], slot: usize, pick: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = chain.iter().take(slot).cloned().collect();
    if let Some(p) = pick {
        out.push(p.to_string());
        out.extend(chain.iter().skip(slot + 1).cloned());
    }
    out
}

/// `chain` with the agent in `slot` taken out.
pub fn chain_without(chain: &[String], slot: usize) -> Vec<String> {
    chain.iter().enumerate().filter(|(i, _)| *i != slot).map(|(_, k)| k.clone()).collect()
}

/// `chain` with the agents in `slot` and the slot after it swapped (later in the chain).
pub fn chain_swapped(chain: &[String], slot: usize) -> Vec<String> {
    let mut out = chain.to_vec();
    if slot + 1 < out.len() {
        out.swap(slot, slot + 1);
    }
    out
}

/// The loop with `id` moved to `onto`'s place (as a row dropped in the Automations list): from before it, it lands
/// after it; from after it, before it.
pub fn ring_moved(ring: &[String], id: &str, onto: &str) -> Vec<String> {
    let mut out = ring.to_vec();
    let (Some(from), Some(to)) = (out.iter().position(|k| k == id), out.iter().position(|k| k == onto)) else { return out };
    let k = out.remove(from);
    out.insert(to, k);
    out
}

/// A Failover node being dragged: its agent and the name its preview shows.
#[derive(Clone, Debug)]
pub struct LoopDrag {
    kind: String,
    name: SharedString,
}

thread_local! {
    /// The node in flight, so the others draw the drop line on the side it will land.
    static LOOP_DRAGGING: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The floating copy of a dragged node: its mark and name on a raised chip, as the app's other drags show.
struct NodePreview {
    drag: LoopDrag,
}

impl gpui::Render for NodePreview {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let t = cx.theme().clone();
        div()
            .h(u(NODE_H))
            .px(u(NODE_PAD))
            .flex()
            .items_center()
            .gap(u(6.))
            .rounded(u(NODE_R))
            .bg(t.raised)
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_popover)
            .shadow(t.shadow_popover())
            .opacity(0.94)
            .child(brand(&self.drag.kind, 12., cx))
            .child(label(self.drag.name.clone(), Role::SECONDARY, t.text1))
    }
}

type Save = std::rc::Rc<dyn Fn(&str, Vec<String>, &mut gpui::Window, &mut App)>;

fn api_save(api: std::sync::Arc<nova_data::Api>) -> Save {
    std::rc::Rc::new(move |kind, next, w, cx| {
        if let Err(e) = api.agent_failover_set(kind.to_string(), next) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save the failover chain").detail(e), cx);
        }
        w.refresh();
    })
}

/// A failover node's hover control: the 24 px quiet hit target, 4 apart (spacing pass, Nov 22 2026: they were 18 px, 2
/// apart, under the hit size the quiet buttons keep).
const MINI: f32 = 24.;
const MINI_GAP: f32 = 4.;

/// A small control that fades in (ease::HOVER) while its node is hovered: `shown` is the node's hover mix.
fn mini(id: String, shown: f32, name: &'static str, cx: &App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    div()
        .id(ElementId::Name(id.clone().into()))
        .debug_selector(move || id.clone())
        .flex_none()
        .size(u(MINI))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(nova_kit::units::radius::PILL_TAG))
        .cursor_pointer()
        .opacity(shown)
        .hover(move |s| s.bg(t.hover))
        .child(icon(name, 12., cx.theme().text3))
}

/// The Failover loop's sizes: a node is a select's height and corner and as wide as its name and controls (it gives way
/// only when the row is too narrow, its name cut with an ellipsis), an edge is the line and arrow between two nodes, and the return line runs RETURN_H under them,
/// round its two corners, from the last node back up into the first.
const NODE_H: f32 = 28.;
const NODE_R: f32 = 6.5;
const NODE_PAD: f32 = 10.;
const EDGE_W: f32 = 32.;
const EDGE_LINE: f32 = 1.;
/// The drop line a dragged node lands by: 2 wide (the Automations list's), set out into the edge's gap.
const DROP_LINE_W: f32 = 2.;
const DROP_LINE_OUT: f32 = 4.;
const RETURN_H: f32 = 14.;
const RETURN_R: f32 = 8.;
/// The return arrow sits on the line's top: up by its 4 of overhang, and left by half its 12 glyph so it centres there.
const RETURN_ARROW_UP: f32 = -4.;
const RETURN_ARROW_CENTRE: f32 = -6.;
/// The loop's room inside its card: 16 under the switch row's rule and 14 under, where the return line hangs.
const LOOP_PAD_TOP: f32 = 16.;
const LOOP_PAD_BOTTOM: f32 = 14.;

/// A Failover node's fill on its group card: the kit's pill, the filled chip a card holds (the chosen segment's), which
/// stands off the card in both themes where the plain fill matched the dark card.
fn node_fill(t: &nova_kit::Theme) -> gpui::Hsla {
    t.pill
}

/// An edge of the loop: a line from the node before, ending in an arrow at the node after.
fn edge(id: String, cx: &App) -> Div {
    let t = cx.theme().clone();
    div()
        .debug_selector(move || id)
        .flex_none()
        .w(u(EDGE_W))
        .h(u(NODE_H))
        .px(u(4.))
        .flex()
        .items_center()
        .child(div().flex_1().h(u(EDGE_LINE)).bg(t.text3))
        .child(div().flex_none().ml(u(-2.)).child(icon("arrow-right", 12., t.text3)))
}

/// Where a piece of the return line sits under a node or an edge.
#[derive(Clone, Copy, PartialEq)]
enum Return {
    /// Under the first node: up from the line into it, from its middle.
    Start,
    /// Under an edge or a node between: the line runs straight across.
    Across,
    /// Under the last node: down from it to the line, at its middle.
    End,
}

/// The return line's piece under a node or an edge: the loop is drawn as one line, round two soft corners.
fn return_piece(at: Return, id: Option<String>, cx: &App) -> Div {
    let t = cx.theme().clone();
    let line = div().absolute().top_0().h(u(RETURN_H)).border_color(t.text3).border_b(u(EDGE_LINE));
    let line = match at {
        Return::Start => line.left(gpui::relative(0.5)).right_0().border_l(u(EDGE_LINE)).rounded_bl(u(RETURN_R)),
        Return::Across => line.left_0().right_0(),
        Return::End => line.left_0().right(gpui::relative(0.5)).border_r(u(EDGE_LINE)).rounded_br(u(RETURN_R)),
    };
    let piece = div().relative().w_full().h(u(RETURN_H)).child(line);
    let piece = match id {
        Some(id) => piece.debug_selector(move || id),
        None => piece,
    };
    if at == Return::Start {
        // The arrow at the line's top, pointing back into the first agent: round again.
        piece.child(div().absolute().top(u(RETURN_ARROW_UP)).left(gpui::relative(0.5)).ml(u(RETURN_ARROW_CENTRE)).child(icon("arrow-up", 12., t.text3)))
    } else {
        piece
    }
}

/// The loop the chains hold: the first agent (in `kinds`' order) with a chain, then that chain, kept to agents in
/// `kinds`, each once. Chains saved from the loop all agree, so any agent in it gives the same loop.
pub fn ring_of(kinds: &[String], chains: &[Vec<String>]) -> Vec<String> {
    let Some((first, chain)) = kinds.iter().zip(chains).find(|(_, c)| !c.is_empty()) else { return vec![] };
    let mut ring = vec![first.clone()];
    for k in chain {
        if kinds.contains(k) && !ring.contains(k) {
            ring.push(k.clone());
        }
    }
    ring
}

/// Each agent's chain for `ring`: an agent in it falls over to every agent after it, round the loop; an agent outside
/// it, or alone in it, has none (its turn goes to any other signed-in agent).
pub fn chains_for_ring(kinds: &[String], ring: &[String]) -> Vec<(String, Vec<String>)> {
    kinds
        .iter()
        .map(|k| {
            let chain = match ring.iter().position(|r| r == k) {
                Some(p) if ring.len() > 1 => ring[p + 1..].iter().chain(&ring[..p]).cloned().collect(),
                _ => vec![],
            };
            (k.clone(), chain)
        })
        .collect()
}

/// The first agent added to an empty loop, held until a second closes it (one agent alone falls over to nobody, so it
/// is not saved).
#[derive(Default)]
struct LoopDraft(Option<String>);
impl Global for LoopDraft {}

fn draft(cx: &App) -> Option<String> {
    cx.try_global::<LoopDraft>().and_then(|d| d.0.clone())
}

/// The Failover loop: the agents a turn goes round when one stops, read left to right, then back along the line under
/// them to the first. Each node shows a remove (x) and a move-later arrow on hover; the dashed Add after the loop lists
/// the agents not in it. Every change saves each agent's chain round the loop (`agent_failover_set`).
pub fn failover_card(window: &mut gpui::Window, cx: &mut App) -> Option<Div> {
    let api = nova_data::api(cx)?;
    let list = installed(cx);
    let chains = list.iter().map(|c| api.agent_failover_get(c.kind.clone()).unwrap_or_default()).collect();
    let on = api.failover_default_get().unwrap_or(false);
    let flip = api.clone();
    let switch = nova_kit::controls::Toggle::new("failover-on-switch", on).on_change(move |on, w, cx| {
        if let Err(e) = flip.failover_default_set(on) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save the failover switch").detail(e), cx);
        }
        w.refresh();
    });
    failover_chart(list, chains, on, switch, api_save(api), window, cx)
}

/// The Failover card's switch row. Review 10 (Nov 20 2026, "just one loop ... remove all this extra little banter"): the
/// row is its title alone and the loop follows it with no line over it; it had a sub line under the title and "When one
/// stops, the turn goes on to the next in the loop." over the loop.
pub const FAILOVER_TITLE: &str = "Carry on with another coding app";

/// The chart on a listing and the chains it holds (`save` is told every agent's chain on each change). The first row is
/// the app's one failover switch (`failover_default_get`, off until the person turns it on): a turn fails over only
/// while it is on, so the loop draws only then.
pub fn failover_chart(list: Vec<Cli>, chains: Vec<Vec<String>>, on: bool, switch: nova_kit::controls::Toggle, save: Save, window: &mut gpui::Window, cx: &mut App) -> Option<Div> {
    if list.len() < 2 {
        return None;
    }
    let t = cx.theme().clone();
    let mut card = open_section("Failover", None, cx).child(
        row("failover-on", FAILOVER_TITLE).flush().role(Role::BODY).right(div().debug_selector(|| "failover-on".into()).child(switch)).last(!on),
    );
    if !on {
        return Some(card);
    }
    let kinds: Vec<String> = list.iter().map(|c| c.kind.clone()).collect();
    let saved = ring_of(&kinds, &chains);
    // A first agent waits for a second; once the loop is saved, the draft has done its work.
    let ring = match (saved.is_empty(), draft(cx)) {
        (true, Some(d)) if kinds.contains(&d) => vec![d],
        _ => saved,
    };
    let commit: std::rc::Rc<dyn Fn(Vec<String>, &mut gpui::Window, &mut App)> = {
        let kinds = kinds.clone();
        std::rc::Rc::new(move |ring: Vec<String>, w, cx| {
            cx.set_global(LoopDraft((ring.len() == 1).then(|| ring[0].clone())));
            for (k, c) in chains_for_ring(&kinds, &ring) {
                save(&k, c, w, cx);
            }
            w.refresh();
        })
    };
    let name_of = |k: &str| list.iter().find(|c| c.kind == k).map(|c| c.name.clone()).unwrap_or_else(|| k.to_string().into());
    let closed = ring.len() > 1;
    let mut graph = div().w_full().flex().items_start();
    for (i, kind) in ring.iter().enumerate() {
        if i > 0 {
            let mut e = div().flex_none().flex().flex_col().child(edge(format!("failover-edge-{i}"), cx));
            if closed {
                e = e.child(return_piece(Return::Across, None, cx));
            }
            graph = graph.child(e);
        }
        let group = format!("failover-group-{kind}");
        let hs = hover_state(ElementId::Name(format!("{group}-hover").into()), window, cx);
        let shown = hover_mix(&hs, window, cx);
        // The node's own controls sit inside it, at its end, and fade in with the hover (Max's walk, Nov 22: the x that
        // floated over the node's corner "looks a little bit weird"): move later, then remove.
        let mut controls = div().flex_none().flex().items_center().gap(u(MINI_GAP)).mr(u(-4.));
        if i + 1 < ring.len() {
            let (mv, r_mv) = (commit.clone(), ring.clone());
            controls = controls.child(mini(format!("failover-later-{kind}"), shown, "chevron-right", cx).on_click(move |_, w, cx| mv(chain_swapped(&r_mv, i), w, cx)));
        }
        let (rm, r_rm, k_rm) = (commit.clone(), ring.clone(), kind.clone());
        controls = controls.child(
            mini(format!("failover-remove-{kind}"), shown, "x", cx).on_click(move |_, w, cx| rm(r_rm.iter().filter(|k| **k != k_rm).cloned().collect(), w, cx)),
        );
        let node_sel = format!("failover-node-{kind}");
        let node = div()
            .debug_selector(move || node_sel)
            .w_full()
            .h(u(NODE_H))
            .px(u(NODE_PAD))
            .flex()
            .items_center()
            .gap(u(6.))
            .rounded(u(NODE_R))
            .bg(node_fill(&t))
            .child(brand(kind, 12., cx))
            .child({
                let sel = format!("failover-name-{kind}");
                label(name_of(kind), Role::SECONDARY, t.text1).flex_1().min_w_0().overflow_hidden().text_ellipsis().debug_selector(move || sel)
            })
            .child(controls);
        // Drag onto another node to move there; the drop line runs along the side it will land.
        let zone: SharedString = format!("failover-zone-{kind}").into();
        let line = LOOP_DRAGGING.with(|d| d.borrow().clone()).filter(|d| cx.has_active_drag() && d != kind).map(|d| {
            let after = ring.iter().position(|k| *k == d) < Some(i);
            let (c, sel) = (t.primary, format!("failover-drop-{kind}"));
            let l = div().debug_selector(move || sel).absolute().top_0().h(u(NODE_H)).w(u(DROP_LINE_W)).rounded_full().group_drag_over::<LoopDrag>(zone.clone(), move |s| s.bg(c));
            if after { l.right(u(-DROP_LINE_OUT)) } else { l.left(u(-DROP_LINE_OUT)) }
        });
        let (drop, r_drop, onto) = (commit.clone(), ring.clone(), kind.clone());
        let mut col = div()
            .id(ElementId::Name(group.into()))
            .group(zone)
            .on_hover(fade_listener(hs))
            .on_drag(LoopDrag { kind: kind.clone(), name: name_of(kind) }, |d, _, _, cx| {
                LOOP_DRAGGING.with(|x| *x.borrow_mut() = Some(d.kind.clone()));
                let drag = d.clone();
                cx.new(|_| NodePreview { drag })
            })
            .on_drop(move |d: &LoopDrag, w, cx| {
                LOOP_DRAGGING.with(|x| *x.borrow_mut() = None);
                if d.kind != onto {
                    drop(ring_moved(&r_drop, &d.kind, &onto), w, cx);
                }
            })
            .relative()
            .flex_initial()
            .min_w_0()
            .flex()
            .flex_col()
            .child(node)
            .children(line);
        if closed {
            let at = if i == 0 { Return::Start } else if i + 1 == ring.len() { Return::End } else { Return::Across };
            let id = match at {
                Return::Start => Some("failover-return-start".to_string()),
                Return::End => Some("failover-return-end".to_string()),
                Return::Across => None,
            };
            col = col.child(return_piece(at, id, cx));
        }
        graph = graph.child(col);
    }
    let left: Vec<&Cli> = list.iter().filter(|c| !ring.contains(&c.kind)).collect();
    if !left.is_empty() {
        let names: Vec<SharedString> = left.iter().map(|c| c.name.clone()).collect();
        let (add, r_add, kinds_add) = (commit.clone(), ring.clone(), list.clone());
        let pick = choice_of("failover-add-btn", "Add", names).adds().on_pick(move |name, w, cx| {
            if let Some(next) = kinds_add.iter().find(|c| c.name == name).map(|c| c.kind.clone()) {
                add([r_add.clone(), vec![next]].concat(), w, cx);
            }
        });
        graph = graph.child(div().debug_selector(|| "failover-add".into()).flex_none().when(!ring.is_empty(), |d| d.ml(u(16.))).child(pick));
    }
    Some(card.child(div().debug_selector(|| "failover-loop".into()).px(u(super::ui::ROW_PAD)).pt(u(LOOP_PAD_TOP)).pb(u(LOOP_PAD_BOTTOM)).child(graph)))
}

/// What the first mode says: the CLI runs as it does with no flag.
pub const DEFAULT_MODE: &str = "Follow the chat";

/// What a mode is called on the page, in T3 Code's words; a name it does not know shows as itself.
pub fn mode_label(name: &str) -> String {
    nova_data::seq_shell::agents::level_named(name).map_or(name, |l| l.word).to_string()
}

/// The options of an agent's mode list: following the chat first, then the modes `agent_modes` offers.
pub fn mode_options(listed: &[String]) -> Vec<String> {
    std::iter::once(DEFAULT_MODE.to_string()).chain(listed.iter().map(|m| mode_label(m))).collect()
}

/// Reads `kind`'s modes the first time they are wanted (`agent_modes`, off the foreground).
fn ask_modes(kind: &str, cx: &mut App) {
    let (Some(api), p) = (nova_data::api(cx), page(cx)) else { return };
    if !p.update(cx, |p, _| p.asked_modes.insert(kind.to_string())) {
        return;
    }
    let kind = kind.to_string();
    let k = kind.clone();
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.agent_modes(k)).unwrap_or_default() });
    cx.spawn(async move |cx| {
        let listed = task.await;
        let _ = cx.update(|cx| {
            p.update(cx, |p, _| p.modes.insert(kind, listed));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The CLI modes card: one row per installed agent with a picker over "Follow the chat" and Full access, Auto and Accept
/// edits; a pick saves with `agent_mode_set` and that agent's next turns run in it.
pub fn cli_modes_card(cx: &mut App) -> Option<Div> {
    let api = nova_data::api(cx)?;
    let list = installed(cx);
    if list.is_empty() {
        return None;
    }
    let mut card = open_section("CLI modes", None, cx);
    let n = list.len();
    for (ix, me) in list.iter().enumerate() {
        ask_modes(&me.kind, cx);
        let listed = page(cx).read(cx).modes.get(&me.kind).cloned();
        let options = mode_options(listed.as_deref().unwrap_or_default());
        let current = api.agent_mode_get(me.kind.clone()).ok().flatten().filter(|m| !m.is_empty());
        let value = current.as_deref().map_or_else(|| DEFAULT_MODE.to_string(), mode_label);
        // A saved mode the CLI no longer lists still shows, so the row never claims a mode it is not in.
        let mut shown = options.clone();
        if !shown.contains(&value) {
            shown.push(value.clone());
        }
        let (api, kind, names) = (api.clone(), me.kind.clone(), listed.unwrap_or_default());
        let sel = format!("mode-{}", me.kind);
        let pick = choice_of(format!("cli-mode-{}", me.kind), value, shown.into_iter().map(SharedString::from).collect()).on_pick(move |m, w, cx| {
            let mode = names.iter().find(|n| mode_label(n) == m.as_ref()).cloned();
            if let Err(e) = api.agent_mode_set(kind.clone(), mode) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save the mode").detail(e), cx);
            }
            w.refresh();
        });
        card = card.child(
            row(ElementId::Name(format!("cli-mode-row-{ix}").into()), me.name.clone()).flush()
                .lead(brand(&me.kind, super::developer::AGENT_LOGO, cx), super::developer::AGENT_LOGO_X, super::developer::AGENT_TITLE_X)
                .role(Role::BODY)
                .height(super::developer::AGENT_ROW)
                .right(div().debug_selector(move || sel.clone()).child(pick))
                .last(ix + 1 == n),
        );
    }
    Some(card)
}

/// Who names a new thread, said in one row (Max, Nov 30 19:28: "Make sure Agent's also configured the title"): each
/// thread's own agent on its cheapest model, or one agent the person picks of those found that name
/// (`Api::thread_namers`). The sample, with no store, shows the default over the sample's two.
pub const OWN_NAMER: &str = "Each thread's coding app";

pub fn naming_card(cx: &mut App) -> Div {
    let api = nova_data::api(cx);
    let namers = api.as_ref().map_or_else(|| vec!["claude".to_string(), "codex".to_string()], |a| a.thread_namers());
    let picked = api.as_ref().and_then(|a| a.thread_namer());
    let name_of = |k: &str| SharedString::from(super::providers::provider_name(k));
    let value = picked.as_deref().map_or_else(|| SharedString::from(OWN_NAMER), name_of);
    let options: Vec<SharedString> = std::iter::once(SharedString::from(OWN_NAMER)).chain(namers.iter().map(|k| name_of(k))).collect();
    let pick = choice_of("thread-namer", value, options).on_pick(move |name, w, cx| {
        let agent = namers.iter().find(|k| super::providers::provider_name(k) == name.as_ref()).cloned();
        if let Some(api) = nova_data::api(cx) {
            if let Err(e) = api.set_thread_namer(agent.as_deref()) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save who names threads").detail(e), cx);
            }
        }
        w.refresh();
    });
    open_section("Thread names", None, cx).child(row("thread-namer-row", "Named by").flush().role(Role::BODY).right(div().debug_selector(|| "thread-namer".into()).child(pick)).last(true))
}

/// The registry as the picker shows it (the CLIs' own lists where they reported), read once and kept.
pub fn registry(cx: &mut App) -> nova_data::sequence_core::providers::Registry {
    let p = page(cx);
    if let Some(r) = p.read(cx).models.clone() {
        return r;
    }
    let r = nova_data::Api::list_models();
    p.update(cx, |p, _| p.models = Some(r.clone()));
    r
}

/// Asks every installed CLI for its models (`models_refresh`, off the foreground); the Models tab lists what came back.
/// Connect on Providers calls it once the sign-in ends, so the account's models show without a restart.
pub fn refresh_models(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let p = page(cx);
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.models_refresh(Some(true))) });
    cx.spawn(async move |cx| {
        let done = task.await;
        let _ = cx.update(|cx| {
            match done {
                Ok(r) => p.update(cx, |p, _| p.models = Some(r)),
                Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not read the models").detail(e), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// A context window as the table says it: "200K", "1M".
pub fn context_label(tokens: u64) -> String {
    match tokens {
        0 => "-".into(),
        t if t >= 1_000_000 && t % 1_000_000 == 0 => format!("{}M", t / 1_000_000),
        t if t >= 1_000 => format!("{}K", t / 1_000),
        t => t.to_string(),
    }
}

/// The Models tab on the person's data: the models each installed agent program lists (the core's registry, the CLI's
/// own list where it reported), with its logo; a model its agent cannot run yet says why on its right.
pub fn models_table(window: &mut gpui::Window, cx: &mut App) -> Option<Div> {
    nova_data::api(cx)?;
    let list = installed(cx);
    let reg = registry(cx);
    let mut rows = vec![];
    for prov in &reg.providers {
        let Some(cli) = list.iter().find(|c| c.kind == prov.id) else { continue };
        for m in &prov.models {
            let name = m.label.clone().unwrap_or_else(|| m.name.clone());
            let flag = if cli.sign_in == SignIn::SignedOut {
                Some("Sign in to use")
            } else if !nova_data::sequence_core::providers::safe_model_id(&m.id) {
                Some("Can't be used")
            } else {
                None
            };
            rows.push((prov.id.clone(), name, cli.name.clone(), m.context, flag, effort_line(m, &reg.effort_labels)));
        }
    }
    Some(listed_models(rows, window, cx))
}

/// A model as the Models tab lists it: its program's kind, its name, the program's name, its context, why it cannot run.
pub type Listed = (String, String, SharedString, u64, Option<&'static str>, Option<String>);

/// The line under a model naming the effort levels its agent offers and the one it recommends ("Effort low, medium,
/// high. Recommended high."); `None` for a model with no levels.
pub fn effort_line(m: &nova_data::sequence_core::providers::Model, labels: &std::collections::BTreeMap<String, String>) -> Option<String> {
    if m.efforts.is_empty() {
        return None;
    }
    let name = |e: &String| labels.get(e).unwrap_or(e).to_lowercase();
    let levels = m.efforts.iter().map(name).collect::<Vec<_>>().join(", ");
    Some(match &m.recommended {
        Some(r) => format!("Effort {levels}. Recommended {}.", name(r)),
        None => format!("Effort {levels}."),
    })
}

/// The Models card for `rows` (the person's, or the fixed listing scene 610f draws).
pub fn listed_models(rows: Vec<Listed>, window: &mut gpui::Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // The reference's columns (the sample's, #613) while the card holds them and, right of Context, the widest flag (a
    // flag is wider than the reference's switch: at 760 "Sign in to use" sat over Context).
    let room = |s: &str, role| super::ui::text_w(s, role, window);
    let context_end = super::developer::CONTEXT_X + rows.iter().map(|r| room(&context_label(r.3), Role::MONO_META)).fold(0., f32::max);
    let flag_w = rows.iter().filter_map(|r| r.4).map(|f| room(f, Role::META) + 20.).fold(0., f32::max);
    let wide = super::reference_columns(super::Sub::Models) && super::card_w(super::Sub::Models) >= context_end + 12. + flag_w + 14.;
    let card = super::developer::models_card(wide, cx);
    // No models: the card's head, with Add a model under it (walk r6: no empty-state filler).
    if rows.is_empty() {
        return card;
    }
    let n = rows.len();
    let mut card = card;
    for (i, (kind, name, provider, context, flag, efforts)) in rows.into_iter().enumerate() {
        let sel = format!("model-{i}");
        // The narrow layout already carries "<program>, <context>" as its line: the levels follow it there.
        let line = efforts.map(|e| if wide { e } else { format!("{provider}, {}. {e}", context_label(context)) });
        let mut r = super::developer::model_row(i, &kind, name.into(), provider, context_label(context).into(), wide, cx).last(i + 1 == n);
        if let Some(e) = line {
            r = r.sub(e);
        }
        if let Some(f) = flag {
            r = r.right(div().mr(u(20.)).child(label(f, Role::META, t.bad_text)));
        }
        card = card.child(div().debug_selector(move || sel.clone()).child(r));
    }
    card
}

/// Add local agent (#1238, T3 Code's "Local ACP command"): any ACP agent on this computer, by a name, its program
/// (picked in the file dialog or typed as a full path) and its arguments, split on spaces into argv. No shell runs it.
pub struct LocalForm {
    pub name: Entity<TextField>,
    pub command: Entity<TextField>,
    pub args: Entity<TextField>,
    /// What the last Add said: whether it worked, and its words.
    pub said: Option<(bool, String)>,
    /// Add is checking the program (`agent_check_local`) off the UI thread; a second Add waits for it.
    pub checking: bool,
}

struct HeldForm(Entity<LocalForm>);

thread_local! {
    /// A scene's pose for the form (the `i-agent-new-*` stages), taken when the form is made.
    static POSE: std::cell::RefCell<Option<LocalPose>> = const { std::cell::RefCell::new(None) };
}

/// What a scene shows the Custom coding app form in, set before its window opens.
pub struct LocalPose {
    pub name: &'static str,
    pub program: &'static str,
    pub checking: bool,
    pub said: (bool, &'static str),
}

/// Pose the form for a scene; the form takes it when it is made.
pub fn pose_local(pose: LocalPose) {
    POSE.with(|p| *p.borrow_mut() = Some(pose));
}

impl Global for HeldForm {}

/// The form's state, created on first use.
pub fn local_form(cx: &mut App) -> Entity<LocalForm> {
    if let Some(h) = cx.try_global::<HeldForm>() {
        return h.0.clone();
    }
    let field = |hint: &'static str, cx: &mut App| cx.new(|cx| TextField::new(hint, Role::BODY, cx));
    let (name, command, args) = (field("My coding app", cx), field("Full path", cx), field("acp", cx));
    for f in [&name, &command, &args] {
        f.update(cx, |f, _| f.on_submit(|_, _, cx| add_local(cx)));
    }
    let pose = POSE.with(|p| p.borrow_mut().take());
    let (said, checking) = match &pose {
        Some(p) => {
            name.update(cx, |f, cx| f.set_text(p.name, cx));
            command.update(cx, |f, cx| f.set_text(p.program, cx));
            (Some((p.said.0, p.said.1.to_string())), p.checking)
        }
        None => (None, false),
    };
    let e = cx.new(|_| LocalForm { name, command, args, said, checking });
    cx.set_global(HeldForm(e.clone()));
    e
}

/// Add: the program is started as an ACP agent first (`agent_check_local`, off the UI thread: initialize, then a
/// session with no tools in a scratch folder), so a program that asks a question and quits says so here, in its own
/// words, before anything is saved. Then the core saves it (`agent_add_local`); the form says in words what stopped it.
pub fn add_local(cx: &mut App) {
    let f = local_form(cx);
    let (name, command, args, checking) = {
        let f = f.read(cx);
        (f.name.clone(), f.command.clone(), f.args.clone(), f.checking)
    };
    if checking {
        return;
    }
    let words = |e: &Entity<TextField>, cx: &App| e.read(cx).text().to_string();
    if nova_data::api(cx).is_none() {
        f.update(cx, |f, _| f.said = Some((false, "Coding apps are added on your own data.".to_string())));
        cx.refresh_windows();
        return;
    }
    let (label, program) = (words(&name, cx), words(&command, cx));
    let argv: Vec<String> = words(&args, cx).split_whitespace().map(String::from).collect();
    // Brand rule 13: what is happening and why, in one line.
    let waiting = format!("Checking that {} starts", label.trim());
    f.update(cx, |f, _| (f.checking, f.said) = (true, Some((true, waiting))));
    cx.refresh_windows();
    let check = (program.clone(), argv.clone());
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(nova_data::Api::agent_check_local(check.0, check.1)) });
    cx.spawn(async move |cx| {
        let checked = task.await;
        cx.update(|cx| {
            let said = checked.and_then(|_| nova_data::Api::agent_add_local(label.clone(), program, argv)).map(|_| format!("Added {}. Pick it in Runs on.", label.trim()));
            settle_add(said, cx);
        });
    })
    .detach();
}

/// What Add ended with: the fields clear and the agent list reloads after a save; any failure keeps its own words.
pub fn settle_add(said: Result<String, String>, cx: &mut App) {
    let f = local_form(cx);
    let (name, command, args) = {
        let f = f.read(cx);
        (f.name.clone(), f.command.clone(), f.args.clone())
    };
    let said = match said {
        Ok(w) => (true, w),
        Err(e) => (false, e),
    };
    if said.0 {
        for e in [&name, &command, &args] {
            e.update(cx, |e, cx| e.set_text("", cx));
        }
        clis::refresh(cx);
    }
    f.update(cx, |f, _| (f.checking, f.said) = (false, Some(said)));
    cx.refresh_windows();
}

/// Choose: the system's file dialog; the program picked fills the field.
fn choose_program(cx: &mut App) {
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = cx.update(|cx| {
            let field = local_form(cx).read(cx).command.clone();
            field.update(cx, |f, cx| f.set_text(path.display().to_string(), cx));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The widest a field in the Custom coding app card grows; on a narrow card it gives way before the row's title does.
pub const LOCAL_FIELD_W: f32 = 160.0;

/// The Custom coding app card on Add coding app: name, program and arguments, then what Add said and Add. At 720 the
/// program's field shrinks before its title is cut and keeps the end of a long path in view (the caret sits at its
/// end), and the words under the rows wrap beside Add instead of running under it.
pub fn local_agent_card(cx: &mut App) -> Div {
    use nova_kit::controls::ButtonKind;
    use nova_kit::units::{sp_4, sp_6, sp_7};
    let t = cx.theme().clone();
    let f = local_form(cx);
    let (name, command, args, said, checking) = {
        let f = f.read(cx);
        (f.name.clone(), f.command.clone(), f.args.clone(), f.said.clone(), f.checking)
    };
    let field = |field: &Entity<TextField>, sel: &'static str, cx: &App| div().debug_selector(move || sel.into()).flex_1().min_w_0().max_w(u(LOCAL_FIELD_W)).child(pill_host(field, None, false, cx));
    let choose = div().debug_selector(|| "local-agent-choose".into()).flex_none().child(Button::setting("local-agent-choose", "Choose", ButtonKind::Secondary).icon("folder").on_click(|_, _, cx| choose_program(cx)));
    let words = match said {
        Some((_, w)) if checking => label(w, Role::SECONDARY, t.text3),
        Some((true, w)) => label(w, Role::SECONDARY, t.ok),
        Some((false, w)) => label(w, Role::SECONDARY, t.bad_text),
        None => label("Any coding app on this computer. Nova starts it directly, never through a shell.", Role::SECONDARY, t.text3),
    };
    let add = div().debug_selector(|| "local-agent-add".into()).flex_none().child(Button::setting("local-agent-add", "Add", ButtonKind::Secondary).icon("plus").on_click(|_, _, cx| add_local(cx)));
    open_section("Custom coding app", None, cx)
        .child(row("local-agent-name", "Name").flush().fill().right(field(&name, "local-agent-name", cx)))
        .child(row("local-agent-command", "Program").flush().fill().right(field(&command, "local-agent-command", cx)).right(choose))
        .child(row("local-agent-args", "Arguments").flush().fill().right(field(&args, "local-agent-args", cx)))
        .child(
            div()
                .px(u(sp_7))
                .py(u(sp_6))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(div().debug_selector(|| "local-agent-said".into()).flex_1().min_w_0().child(words.whitespace_normal().flex_shrink(1.).debug_selector(|| "local-agent-said-text".into())))
                .child(add),
        )
}

#[cfg(test)]
mod effort_tests {
    use super::effort_line;
    use nova_data::sequence_core::providers::Model;

    #[test]
    fn a_model_names_its_effort_levels_and_the_recommended_one() {
        let m = |efforts: &[&str], rec: Option<&str>| Model { id: "m".into(), name: "M".into(), desc: String::new(), context: 0, efforts: efforts.iter().map(|e| e.to_string()).collect(), recommended: rec.map(String::from), label: None };
        let labels = [("xhigh".to_string(), "Extra high".to_string())].into();
        assert_eq!(effort_line(&m(&["low", "high"], Some("high")), &labels).as_deref(), Some("Effort low, high. Recommended high."));
        assert_eq!(effort_line(&m(&["low", "xhigh"], None), &labels).as_deref(), Some("Effort low, extra high."));
        assert_eq!(effort_line(&m(&[], None), &labels), None);
    }
}

#[cfg(all(test, unix))]
mod local_check_tests {
    use super::*;

    /// Nov 20: `devin` added without its `acp` switch asked "Trust <folder>?" and quit, and nothing said so. Add starts
    /// the program as an ACP agent before saving it: one that quits before answering leaves its own words on the form,
    /// the form is free for the next Add, and nothing is saved.
    #[gpui::test]
    fn add_says_what_a_program_that_is_no_acp_agent_printed(cx: &mut gpui::TestAppContext) {
        use std::os::unix::fs::PermissionsExt;
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("local-check"), cx);
        });
        let dir = nova_data::testing::TestDir::new(format!("local-check-{}", std::process::id()));
        let program = dir.join("asks");
        std::fs::write(
            &program,
            "#!/bin/sh\necho 'Trust /work/project?' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        cx.update(|cx| {
            let f = local_form(cx);
            let (name, command) = {
                let f = f.read(cx);
                (f.name.clone(), f.command.clone())
            };
            name.update(cx, |e, cx| e.set_text("Asks", cx));
            command.update(cx, |e, cx| e.set_text(program.display().to_string(), cx));
            add_local(cx);
            assert!(
                local_form(cx).read(cx).checking,
                "the check runs off the UI thread"
            );
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while cx.update(|cx| local_form(cx).read(cx).checking) {
            assert!(std::time::Instant::now() < deadline, "the check settled");
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let said = cx.update(|cx| local_form(cx).read(cx).said.clone());
        let (ok, words) = said.expect("the form says something");
        assert!(!ok, "a failure: {words}");
        assert!(
            words.contains("Trust /work/project?"),
            "its own words: {words}"
        );
        let kept = cx.update(|cx| local_form(cx).read(cx).command.read(cx).text().to_string());
        assert_eq!(
            kept,
            program.display().to_string(),
            "a failure keeps the fields for a fix"
        );
    }

    /// The Failover node reads on its card in both themes: in dark the card (raised) and the old fill were both
    /// #1f1f1f, and the node vanished.
    #[test]
    fn a_failover_node_reads_on_its_card_in_both_themes() {
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let (node, card) = (super::node_fill(&t), super::super::ui::group_fill(&t));
            assert!((node.l - card.l).abs() >= 0.02, "{:?}: the node {node:?} on the card {card:?}", t.mode);
        }
    }
}
