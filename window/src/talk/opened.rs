//! What one sees of the work of a turn. While it goes on each step and each thought stands where it was, with an open place under
//! the newest step that says something. Over: a sentence for each thing that it set out to do, what it thought, the services it used,
//! the lines it changed, and one quiet line for all else. Raw commands lie only behind that, in one block.

use nova_desk::{CARD, Line, Now, RowId, Uses, words};
use nova_model::{Changes, ThingId, Tool};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, NodeId, ui};

use super::rows::{lacks, lines, unfold};
use super::there::{self, Leads};
use super::thinks;
use crate::clock;
use crate::nova::Nova;
use crate::press::{self, made, made_in};
use crate::signs;
use crate::start::Icon;

type At = (ThingId, RowId);

/// How high one line of what goes on is.
pub const LINE: f32 = 30.0;
/// So long the newest line of a command stands there, or nobody could read it.
const READS: nova_model::Ms = 1_000;
/// What began so long ago came just now.
const LATELY: f64 = 2_000.0;
/// So long the open place takes to open or to close: `--place`.
pub const PLACE: f64 = 250.0;
/// So high are the six lines of a thought that is over, and so much longer it has to be to be cut.
const SIX: f32 = 6.0 * 22.0;
const CUT: f32 = 4.0;

/// A press goes there instead of opening it. The file that it is about, which another button opens as a tab. And its sign.
#[derive(Clone)]
struct Way {
    leads: Option<Leads>,
    file: Option<String>,
    sign: Icon,
}

/// A step as it stands there: whose it is, and from when on what it says is under it.
struct Step {
    of: At,
    it: Now,
    under: f64,
    way: Way,
    /// What is said of its lines that are not here.
    lacks: Option<String>,
}

/// The open place goes on from one step to the next, or closes: since when.
/// And the step whose place opens.
struct GoesOn(f64, Option<NodeId>);
/// What stood last in the talk in the picture before.
struct Last(Option<NodeId>);

/// Whether it does so now. The one that closes may be higher than the one that opens.
pub fn goes_on(doc: &Document) -> bool {
    doc.state::<GoesOn>(doc.root()).is_some_and(|it| doc.now - it.0 < ROLLS)
}

/// What the clock of this computer said in this picture. The steps of one picture are drawn one after the other, and the place
/// that closes and the one that opens go by the same time.
struct Wall(f64, nova_model::Ms);

fn wall(doc: &mut Document) -> nova_model::Ms {
    let (root, now) = (doc.root(), doc.now);
    if let Some(it) = doc.state::<Wall>(root).filter(|it| it.0 == now) {
        return it.1;
    }
    let it = crate::nova::now();
    doc.set_state(root, Wall(now, it));
    it
}

/// A time by the clock of the document. That of its computer may be another one than ours.
fn here(at: nova_model::Ms, now: f64, wall: nova_model::Ms) -> f64 {
    now + ((at - wall) as f64).clamp(-LATELY, CARD as f64)
}

/// From when on what a step says is under it, by the clock of the document. `was`: as it was until now. Why it failed stands there
/// at once, and what a command says only when it runs on.
fn under(it: &Now, was: Option<f64>, now: f64, wall: nova_model::Ms) -> f64 {
    if it.open.is_some() || it.last.is_empty() {
        return f64::INFINITY;
    }
    let from = if it.runs { here(it.since + CARD, now, wall) } else { now };
    was.filter(|it| it.is_finite()).map_or(from, |was| was.min(from))
}

/// A step stands where it was done, and stays there.
pub fn live(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    of: At,
    it: Now,
    (leads, file): (Option<Leads>, Option<String>),
    lacks: Option<String>,
) {
    let now = doc.now;
    let was = doc.take_state::<Step>(node).filter(|was| was.of == of);
    let (wall, way) = (wall(doc), Way { leads, file, sign: icon(nova, &it) });
    // What a command said stood for a second after its end. The next step under it goes up into its room: `takes-room`.
    let over = was.as_ref().is_some_and(|was| !was.it.runs && was.it.wrong.is_empty() && !was.it.last.is_empty());
    let over = over && it.last.is_empty() && it.open.is_none();
    let (since, under) = (it.since, under(&it, was.as_ref().map(|it| it.under), now, wall));
    doc.set_state(node, Step { of, it, under, way, lacks });
    if under.is_finite() && under > now {
        doc.after_for(node, under - now, move |doc| draws(doc, node));
    }
    draws(doc, node);
    if over {
        doc.add_class(node, "told-there");
    }
    let came = was.is_none() && crate::nova::now() - since < LATELY as nova_model::Ms;
    comes(doc, node, came);
}

/// Whether what a step says is under it now. A timer comes a little early at times.
fn shows(under: f64, now: f64) -> bool {
    under <= now + 1.0
}

/// How high a step is with what it says under it: its line, and for each of those one, in the air around them.
pub fn high(it: &Now) -> f32 {
    LINE + if it.last.is_empty() || it.open.is_some() { 0.0 } else { says_high(it.last.len()) }
}

/// So high are as many lines of what a command says, with the air around them: `.told-says` in `.told-room`.
pub fn says_high(many: usize) -> f32 {
    18.0 + 19.0 * many as f32
}

/// This step goes into the line above, or did with others: all over it stays where it is.
pub fn joins(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    doc.set_state(root, GoesOn(now, None));
}

/// It came just now, and not with the talk.
fn comes(doc: &mut Document, node: NodeId, came: bool) {
    if came && let Some(line) = doc.children(node).first().copied() {
        let turn = doc.state::<Turn>(doc.root()).is_some_and(|it| it.0 == doc.now);
        doc.add_class(line, if turn { "told-turns" } else { "told-comes" });
    }
}

/// In this picture the one before it went into the line over both. The next one takes its place, and nothing moves for that.
struct Turn(f64);

pub fn takes_turn(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    doc.set_state(root, Turn(now));
}

fn icon(nova: &Nova, it: &Now) -> Icon {
    match it.sign {
        Uses::Service(key) => crate::control::connect::mark_of(key),
        Uses::Read => Icon::FileText,
        Uses::Write => Icon::Pencil,
        Uses::Run => Icon::Terminal,
        Uses::Search => Icon::Search,
        Uses::Web => Icon::Globe,
        Uses::Deed(did) => super::rows::deed(nova, it, did),
    }
}

/// With what came of it at its end. A press opens it, also while it runs.
fn draws(doc: &mut Document, node: NodeId) {
    let now = doc.now;
    let step = doc.state::<Step>(node).map(|it| (it.of, it.it.clone(), it.under, it.way.clone(), it.lacks.clone()));
    let Some((of, it, under, way, lacks)) = step else { return };
    let it = &it;
    let shows = shows(under, now);
    if doc.query_all_in(node, ".told-place > .rolls.opens").is_ok_and(|it| it.is_empty() == shows) {
        let root = doc.root();
        doc.remove_class(node, "told-there");
        doc.set_state(root, GoesOn(now, shows.then_some(node)));
    }
    // Each of the two that roll has a node around it: beside each other the kit takes the second one for the first.
    ui!(retain doc, node =>
        <div class="told-now" class:told-open={it.open.is_some()} class:told-runs={it.runs}>
            {|doc: &mut Document, at| line(doc, at, (of, it), way.clone())}
            <div class="told-place">{|doc: &mut Document, at| crate::unroll::rolls(doc, at, shows, |doc, at| room(doc, at, |doc, at| says(doc, at, it)))}</div>
            <div>{|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open.is_some(), |doc, at| room(doc, at, |doc, at| whole(doc, at, it, lacks.as_deref())))}</div>
        </div>
    );
}

/// With the air under it, which comes and goes with it: a margin would be there at once.
fn room(doc: &mut Document, at: NodeId, draws: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    ui!(retain doc, at => <div class="told-room">{|doc: &mut Document, at| draws(doc, at)}</div>)
}

fn line(doc: &mut Document, at: NodeId, ((of, id), it): (At, &Now), way: Way) -> NodeId {
    let (Way { leads, file, sign }, open) = (way, it.open.is_some());
    let changes = it.changes.filter(|_| !it.runs && it.wrong.is_empty());
    let came = if it.wrong.is_empty() && changes.is_none() { &*it.came } else { "" };
    let mut lit = None;
    // The command stands among these words in the letters of code.
    let (before, after) = match it.words().split_once(&*it.code) {
        Some(parts) if !it.code.is_empty() => parts,
        _ => (it.words(), ""),
    };
    let opens = leads.is_none() && !it.bare;
    let node = ui!(retain doc, at =>
        <button class="told-does" title={Some(it.whole.clone()).filter(|it| !it.is_empty())} disabled={leads.is_none() && it.bare} data-tab-file={file} aria-expanded={opens.then(|| open.to_string())} on:click={move |doc: &mut Document, ev: &mut Event| match leads.clone() {
            Some(to) => press::open(doc, move |n| there::follow(n, of, to)),
            None => unfold(doc, ev, of, id),
        }}>
            if it.wrong.is_empty() { <i:{sign}/> } else { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
            if !it.who.is_empty() { <span class="told-who">{&it.who}</span> }
            // What runs is one step, and so all of its words are the command or none.
            if it.runs { <span ref={&mut lit} class="fades told-what step-lit told-lit" class:told-command={!it.code.is_empty()}>{it.words()}</span> }
            else { <span class="fades told-what">{before}if !it.code.is_empty() { <span class="told-command">{&it.code}</span> }{after}</span> }
            if opens { <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span> }
            <span class="told-figure digits">
                if let Some(c) = changes { {|doc: &mut Document, at| lines(doc, at, c.added, c.removed)} }
                if !it.wrong.is_empty() { <span class="told-result told-wrong">{&it.wrong}</span> } else if !came.is_empty() { <span class="told-result">{came}</span> }
            </span>
        </button>
    );
    clock::shine(doc, lit, clock::Light::Words);
    node
}

/// The newest line of what it says, as it comes: with the picture that its clock needs, however much it says. Of one that failed
/// the last lines.
fn says(doc: &mut Document, at: NodeId, it: &Now) -> NodeId {
    let of = |n: usize| &**it.inked.get(n).unwrap_or(&it.last[n]);
    let now = !it.runs;
    ui!(retain doc, at =>
        <div class="told-says" class:wrong={!it.wrong.is_empty()}>
            for n in 0..it.last.len(), key = n { <div>{|doc: &mut Document, at| clock::holds(doc, at, of(n), READS, now)}</div> }
        </div>
    )
}

/// All of it: what it ran or which file, and what came out until now.
fn whole(doc: &mut Document, at: NodeId, it: &Now, lacks: Option<&str>) -> NodeId {
    let Some(open) = &it.open else { return ui!(retain doc, at => <div class="told-came"></div>) };
    let change = it.changes.is_some();
    let none = open.out.is_empty();
    ui!(retain doc, at =>
        <div class="told-came">
            if !open.whole.is_empty() { <pre class="told-ran scrolls">{&open.whole}</pre> }
            if let Some(lacks) = lacks { <p>{lacks}</p> }
            if change && !none {
                <div class="told-code scrolls open">for (n, (is, line)) in open.out.lines().map(part).enumerate(), key = n { <pre class={is}>{if line.is_empty() { " " } else { line }}</pre> }</div>
            } else if !none {
                <div class="told-out" class:goes-on={it.runs}>{|doc: &mut Document, at| {
                    let node = clock::holds(doc, at, &open.out, 1_000, !it.runs);
                    doc.add_class(node, "scrolls");
                    made::<Prints>(doc, node);
                    node
                }}</div>
            } else if !it.runs {
                <p>"No output"</p>
            }
        </div>
    )
}

/// A step that runs said more, and nothing else is another: it stands there with the next second, and costs no picture of its own.
/// `row`: the one that has it.
pub fn says_more(doc: &mut Document, row: NodeId, it: &Now) {
    let Some(had) = doc.state_mut::<Step>(row).filter(|had| had.it.id == it.id) else { return };
    had.it.clone_from(it);
    let last = doc.query_all_in(row, ".told-says pre").unwrap_or_default();
    let says = if it.inked.is_empty() { &it.last } else { &it.inked };
    last.iter().zip(says).for_each(|(node, says)| clock::held(doc, *node, says));
    if let Some(open) = &it.open {
        let out = doc.query_all_in(row, ".told-out pre").unwrap_or_default();
        out.iter().for_each(|node| clock::held(doc, *node, &open.out));
    }
}

/// How far down one could go in what a step says.
struct Ends(f32);

/// What a step says goes on at its end, unless somebody went up in it. That of one that is over is read from its beginning.
fn follows(doc: &mut Document, out: NodeId) {
    if doc.closest(out, ".goes-on").is_none() {
        return;
    }
    let most = doc.max_scroll(out).y;
    let was = doc.state::<Ends>(out).map(|it| it.0);
    if was.is_none_or(|was| (was - most).abs() > 0.5 && doc.node(out).scroll.y >= was - 1.0) {
        doc.set_scroll(out, 0.0, most);
    }
    if was != Some(most) {
        doc.set_state(out, Ends(most));
    }
}

/// What a command says, and a thought. Most talks show neither, and an answer gets long: none of it is looked through for them.
struct Prints;
struct Thought;

/// How high a thought is, and whether it was all there until now.
struct High(f32, bool);

/// Once all is laid out. The thought that gets lower, when one does, and what stands under it comes up.
pub fn fit(doc: &mut Document, list: NodeId, part: f32) -> Option<NodeId> {
    for out in made_in::<Prints>(doc, list) {
        follows(doc, out);
    }
    let last = doc.children(list).last().copied();
    let was = doc.take_state::<Last>(list).map(|it| it.0);
    doc.set_state(list, Last(last));
    let opens = doc.state::<GoesOn>(doc.root()).filter(|it| doc.now - it.0 < PLACE).and_then(|it| it.1);
    // The next one came under it: it is open at once, or that line would go down with its lower edge.
    if let Some(place) =
        opens.filter(|it| was.is_some_and(|was| was != last) && Some(*it) != last && doc.is_attached(*it))
    {
        doc.add_class(place, "told-there");
    }
    let mut cut = None;
    for node in made_in::<Thought>(doc, list) {
        let Some(clip) = doc.children(node).first().copied() else { continue };
        let Some(words) = doc.children(clip).first().copied() else { continue };
        let whole = doc.rect(words).raw().h / part;
        let all = doc.has_class(node, "live") || doc.has_class(node, "open");
        let long = whole > SIX + CUT;
        let had = doc.state::<High>(node).map(|it| (it.0, it.1));
        // All of it was there: it goes from that height to its six lines, and the other way round.
        let moves = had.is_some_and(|had| had.1 != all) && long;
        let high = if all { whole } else { whole.min(SIX) };
        if had != Some((high, all)) {
            if moves {
                if !all {
                    cut = Some(node);
                }
                doc.add_class(node, "told-rolls");
                doc.after_for(node, ROLLS, move |doc| doc.remove_class(node, "told-rolls"));
            }
            doc.set_state(node, High(high, all));
            doc.style(clip).var("--high", &format!("{high}px"));
        }
        doc.toggle_class(node, "long", long);
    }
    cut
}

/// Longer than `--place`, so that the last picture is in it.
const ROLLS: f64 = 300.0;

/// What it said before it began with something, over its steps. In front of it the sign of the one that works, and then how it
/// went. At its end what came of it. A press folds its steps.
pub fn head(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): At,
    says: &str,
    [works, wrong, open]: [bool; 3],
    (figure, changes): (&str, Option<Changes>),
) -> NodeId {
    let does = signs::does(nova, thing);
    ui!(retain doc, node =>
        <div class="told-chapter" class:wrong={wrong} class:works={works} role="button" tabindex="0" aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| {
            if stencil_ui::input::selection_text(doc).is_empty() {
                unfold(doc, ev, thing, id);
            }
        }}>
            <span class="told-sign">
                if works { {|doc: &mut Document, at| signs::now(doc, at, does)} } else { <span class={if wrong { "told-cross" } else { "told-over" }}>{|doc: &mut Document, at| super::crew::over(doc, at, wrong, false)}</span> }
            </span>
            <div class="told-name">{|doc: &mut Document, at| super::rows::say(doc, at, says, None)}</div>
            <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="told-figure digits">
                if let Some(c) = changes { {|doc: &mut Document, at| lines(doc, at, c.added, c.removed)} }
                if !figure.is_empty() { <span class="told-result" class:told-wrong={wrong}>{figure}</span> }
            </span>
        </div>
    )
}

/// All of it while it comes, word by word. Over, a long one shows its first six lines, and a press all of it.
pub fn thinks(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): At,
    text: &str,
    [open, live]: [bool; 2],
) -> NodeId {
    let fresh = doc.children(node).is_empty();
    let it = ui!(retain doc, node =>
        <div class="told-thought thought" class:open={open} class:live={live} role="button" aria-expanded={open.to_string()} aria-label="Full reasoning" on:click={move |doc: &mut Document, ev: &mut Event| {
            if stencil_ui::input::selection_text(doc).is_empty() {
                unfold(doc, ev, thing, id);
            }
        }}>
            <div class="told-thinks"><div>{|doc: &mut Document, at| thinks::says(doc, at, nova, thing, text, live.then_some(id.item))}</div></div>
            <span class="told-rest" aria-hidden="true">"more"</span>
        </div>
    );
    made::<Thought>(doc, it);
    // Blanks and marks have a height, too: its place opens with the first word that one can see.
    let words = doc.children(it).first().copied().map(|it| doc.text_content(it));
    doc.toggle_class(it, "no-words", !words.is_some_and(|it| it.contains(char::is_alphanumeric)));
    comes(doc, node, fresh && live);
    it
}

/// A line of a change without its sign, and whether it came or went.
pub(super) fn part(line: &str) -> (&'static str, &str) {
    match line.as_bytes().first() {
        Some(b'+') => ("told-more", &line[1..]),
        Some(b'-') => ("told-less", &line[1..]),
        Some(b'@') => ("told-where", line[1..].trim_start_matches('@').trim()),
        Some(b' ') => ("told-same", &line[1..]),
        _ => ("told-same", line),
    }
}

pub fn quiet(
    doc: &mut Document,
    node: NodeId,
    (thing, id): At,
    [says, figure]: [&str; 2],
    wrong: bool,
    open: bool,
) -> NodeId {
    ui!(retain doc, node =>
        <button class="told-quiet" class:wrong={wrong} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="digits fades">{|doc: &mut Document, at| crate::count::bare(doc, at, says)}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="told-figure digits"><span class="told-result">{figure}</span></span>
        </button>
    )
}

/// One of those in a block: the command as it was, or what was done with which file. A press shows what came out of it, or the
/// picture that it read.
pub fn step(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): At,
    it: &Line,
    [first, last]: [bool; 2],
) -> NodeId {
    let of = it.whole.trim();
    let runs = it.tool == Some(&Tool::Run) && !of.is_empty();
    let says = match () {
        () if runs && it.open => of.to_owned(),
        () if runs => of.lines().next().unwrap_or_default().to_owned(),
        () => format!("{} {}", it.verb, it.thing).trim().to_owned(),
    };
    let result = it.came().unwrap_or_default();
    let out = it.out.trim_end();
    let none = out.is_empty() && !it.thought && it.wrong.is_none() && !it.live;
    let leads = there::of(nova, thing, it);
    let led = leads.is_some();
    let file = matches!(it.tool, Some(Tool::Read | Tool::Write)).then_some(it.whole);
    // Under a thought that is only its headline there is nothing.
    let opens = !led && !(it.thought && out.is_empty());
    ui!(retain doc, node =>
        <div class="told-step" class:first={first} class:last={last} class:wrong={it.wrong.is_some()}>
            <button class="told-line" disabled={!opens && !led} data-tab-file={file} aria-expanded={opens.then(|| it.open.to_string())} on:click={move |doc: &mut Document, ev: &mut Event| match leads.clone() {
                Some(to) => crate::press::open(doc, move |n| there::follow(n, thing, to)),
                None => unfold(doc, ev, thing, id),
            }}>
                if it.wrong.is_some() { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
                <pre class:fades={!it.open} class:told-plain={!runs}>{&says}</pre><span class="told-figure told-result digits">if it.times > 1 { <span class="times">{format!("{} times", it.times)}</span> } {result}</span>
            </button>
            if !it.last.is_empty() {
                <div class="gave-last">for (i, line) in it.last.iter().enumerate(), key = i { <pre class:fades={i > 0}>{line}</pre> }</div>
            }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at =>
                <div class="told-came" class:thought={it.thought}>
                    if let Some(lacks) = lacks(nova, thing, id).filter(|_| it.open) { <p>{lacks}</p> }
                    if it.thought { {|doc: &mut Document, at| thinks::says(doc, at, nova, thing, out, None)} } else if none { <p>"No output"</p> } else { <pre class="scrolls">{out}</pre> }
                </div>
            ))}
        </div>
    )
}
