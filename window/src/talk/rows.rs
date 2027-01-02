//! One row of a talk: what was said, what the agent answers, and its work, each step by its real name.

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::{
    Close, End, File, Is, Line, Message, Need, Passed, Question, Row, RowId, Talk, Told, View, sources, words,
};
use nova_model::{
    Along, ItemId, Ms, NOT_LET, Plan, StepState, ThingId, Tool, What, Who,
    plans::DoPlan,
    plugs,
    tools::{Lead, Place, ROUTINE},
};
use nova_windows::Right;
use stencil_highlight::Token;
use stencil_markdown::{Options, Schemes};
use stencil_markdown_view::{MarkdownHandle, MarkdownView};
use stencil_ui::{Document, Event, NodeId, Tag, ui};

use super::there::{self, Leads};
use super::{activity, forked, given, opened, passed, sees, swap, thinks};
use crate::nova::Nova;
use crate::over::rights;
use crate::press::{self, hand, open, press};
use crate::signs::Stands;
use crate::start::Icon;
use crate::{all, changes, clock, control, files, marks, reach, rooms, shown, signs};

/// What all rows of a talk have around them.
pub struct Around {
    thing: ThingId,
    /// It is Nova's own talk, which looks like one between people.
    messenger: bool,
    /// The line above the box has this list while it is worked by, and a question stands in its place.
    above: Option<ItemId>,
    /// A plan at its side has this list.
    beside: Option<ItemId>,
}

impl Around {
    pub fn of(nova: &Nova, thing: ThingId) -> Self {
        Self {
            thing,
            messenger: nova.desk.nova() == Some(thing),
            above: nova.desk.list_now(thing),
            beside: nova.desk.own_list(thing).filter(|_| nova.desk.plan(thing).is_none()).map(|(item, _)| item),
        }
    }

    pub fn thing(&self) -> ThingId {
        self.thing
    }
}

/// What a drawn row shows, so that one that looks the same is not drawn again.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    /// The runs of a helper that began here.
    runs: u64,
    /// Which tools that a message names lead somewhere.
    leads: u64,
    id: RowId,
    version: u32,
    kind: &'static str,
    /// Before a step. What it is about can come after the step, or go.
    picture: Option<Icon>,
    /// It is what the agent thought, and not what it did.
    thought: bool,
    /// The site that it opened has a sign of its own.
    site: bool,
    /// What it looks at, large or not, and what is new there.
    sees: Option<sees::State>,
    /// So many of its pictures can be drawn. One is known to be broken only once it was read.
    there: usize,
    messenger: bool,
    /// The sessions that stand under its words by themselves, as one number.
    unnamed: u64,
    above: bool,
    beside: bool,
    /// The plan that was taken away here can come back.
    comes_back: bool,
    /// What was cleared from a drawing here can come back, or the later one.
    brings: Option<&'static str>,
    /// The last of the steps that stand together.
    last_step: bool,
    /// The first and the last of those that lie in one block.
    ends: [bool; 2],
    /// The turn is over, and it is the only step under its head, which says the same of it.
    said_above: bool,
    /// How deep it stands in a turn that was opened.
    inside: u8,
    /// It is a part of work that goes on.
    works: bool,
    /// Its turn is over.
    past: bool,
    /// The talk begins with it, and nothing of it is still on its computer.
    first: bool,
    /// A step of the chapter whose head stands over it.
    headed: bool,
    /// The person says something under words of the agent.
    turns: bool,
    /// Nova goes on in the bubble of the row above, and in that below.
    joins: [bool; 2],
    /// The room over it and under it, and what it has of its own under it.
    beat: [i32; 3],
    /// How high it is at the least.
    least: i32,
    /// These words are the last of a turn that is over, and nobody has said anything after them.
    told: Option<bool>,
    /// The pages behind them are listed under it.
    lists: bool,
    /// The routine or the setting that was changed here, as it is now.
    changed: Option<u64>,
    /// A line says how long that turn worked, and whether it is open.
    worked: Option<bool>,
    /// What the person said after an answer that let them choose.
    heard: Option<u64>,
    /// What is known of the things that came out of a turn.
    made: u64,
    /// What those are called who say something to each other here.
    passed: u64,
}

/// Words that grow keep the view that draws them. While they come each thought has one of its own, with where it begins:
/// only the last is made again when a mark in it opens or closes, however long the answer is. They stay when it has ended,
/// so that nobody loses what is chosen or pressed there. One that goes on with code has the line that opened it. Then how
/// long the text was, and how much of it came in the last pictures, and when.
#[derive(Default)]
struct Words(Vec<Thought>, usize, Vec<(usize, f64)>);

/// Keep the original only where a table or chart made the source of a finished thought different.
type Thought = (usize, String, MarkdownHandle, Option<Box<str>>);

/// The line that says how long a turn worked, and opens what it did.
struct Worked<'a> {
    id: RowId,
    says: String,
    about: &'a str,
    open: bool,
}

/// What stands under an answer.
type Under<'a> = (Told, Option<Worked<'a>>, Option<(&'a nova_model::sources::Read, RowId, bool)>);

/// So many milliseconds a word takes to fade in.
const FADES: f64 = 180.0;

/// The words that came last fade in, each from when it came: the kit makes the lines they are in anew with each word. Not in
/// code, which has colours of its own. `new`: how many letters, and when, the last at the end.
fn fades(doc: &mut Document, node: NodeId, new: &mut Vec<(usize, f64)>) {
    let all = doc.children(node).to_vec();
    for (i, child) in all.iter().enumerate().rev() {
        if new.is_empty() || matches!(doc.node(*child).tag(), Some(Tag::Pre | Tag::Figure)) {
            return new.clear();
        }
        if !doc.node(*child).is_text() {
            fades(doc, *child, new);
            continue;
        }
        let (had, mut behind, mut text) =
            (doc.has_class(node, "comes"), all.get(i + 1).copied(), doc.text_content(*child));
        while let Some((letters, came)) = new.pop() {
            let part = text.split_off(text.floor_char_boundary(text.len().saturating_sub(letters)));
            if part.len() < letters {
                new.push((letters - part.len(), came));
            }
            if part.is_empty() {
                break;
            }
            if !had {
                let word = doc.create(Tag::Span);
                doc.add_class(word, "comes");
                doc.set_style(word, format!("animation-delay: {}ms", came - doc.now));
                doc.append_text(word, &part);
                doc.insert_before(node, word, behind);
                behind = Some(word);
            }
        }
        if !had {
            doc.set_text(*child, &text);
        }
    }
}

/// So many lines of code one view has while more of it comes: with each word the kit makes all of what is open anew.
const PART: usize = 64;

/// Where the last such part of code begins that is still open, and the line that opened it.
fn open_code(text: &str) -> Option<(usize, &str)> {
    let (mut at, mut open) = (0, None);
    for line in text.split_inclusive('\n') {
        at += line.len();
        if line.starts_with("```") {
            open = if open.is_none() { Some((at, line)) } else { None };
        }
    }
    // A chart is one thing, however long.
    let (from, head) = open.filter(|(_, head)| {
        !["mermaid", "canvas", "excalidraw", "page"].iter().any(|lang| head[3..].trim().eq_ignore_ascii_case(lang))
    })?;
    let mut ends = text[from..].trim_end().match_indices('\n');
    let whole = ends.clone().count() / PART * PART;
    Some((from + ends.nth(whole.checked_sub(1)?)?.0 + 1, head))
}

/// The line at the end of this, when what comes next can only be words in it.
fn open_line(doc: &Document, node: NodeId) -> Option<NodeId> {
    let mut at = node;
    while let Some(last) = doc
        .children(at)
        .iter()
        .rfind(|it| doc.node(**it).pseudo.is_none())
        .filter(|it| !doc.node(**it).is_text() && !doc.has_class(**it, "comes"))
    {
        at = *last;
    }
    (matches!(doc.node(at).tag(), Some(Tag::P | Tag::Li)) || doc.has_class(at, "li-t")).then_some(at)
}

/// A list or table that still comes, from so many things on, gets its last ones anew and not all of them.
const LONG: usize = 4;

/// What stands there of a long list or table, when the kit was not told of the last of it.
struct Grown(String);

/// Where the things of a list, or the rows of a table under its head, begin. Nothing when the text is not that one block from
/// end to end, or when a word further down could change one further up.
fn things(text: &str) -> Option<Vec<usize>> {
    if ["]: ", "[^", "![", ":::", "```mermaid", "<details"].iter().any(|it| text.contains(it)) {
        return None;
    }
    let (mut at, mut all) = (0, vec![]);
    if text.starts_with('|') {
        for line in text.split_inclusive('\n') {
            // A column with whole sentences stands under its row, in all rows.
            if !line.starts_with('|') || line.split('|').any(|it| it.len() > 160) {
                return None;
            }
            all.push(at);
            at += line.len();
        }
        return (all.len() > 2).then(|| all.split_off(2));
    }
    let (mut sign, mut inside) = (None, 0);
    for line in text.split_inclusive('\n') {
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let mark =
            line[digits..].chars().next().filter(|c| if digits > 0 { ".)".contains(*c) } else { "-*+".contains(*c) });
        if let Some(mark) = mark.filter(|_| line[digits + 1..].starts_with(' ')) {
            if sign.is_some_and(|it| it != mark) {
                return None;
            }
            (sign, inside) = (Some(mark), digits + 2);
            all.push(at);
        } else if !line.trim().is_empty() && line.len() - line.trim_start_matches(' ').len() < inside.max(1) {
            return None;
        }
        at += line.len();
    }
    Some(all)
}

/// Of a long list or table only the last things are made anew, in a view of their own, and take their place in the one that
/// stands there. So a word costs the same however long it is, and nothing around it can move. False when it has to be made as
/// a whole. `was`: what stands there. The kit hears of all of it once something else follows, or it is over.
fn grows_at_its_end(doc: &mut Document, node: NodeId, was: &str, now: &str) -> bool {
    let table = doc.has_class(node, "tbl");
    let body = match doc.node(node).tag() {
        Some(Tag::Ul | Tag::Ol) => node,
        _ if table => match doc.query_all_in(node, "table:not(.md-recs) > tbody").unwrap_or_default()[..] {
            [it] => it,
            _ => return false,
        },
        _ => return false,
    };
    let had = doc.children(body).to_vec();
    let Some(all) = (had.len() >= LONG).then(|| things(now)).flatten().filter(|it| it.len() >= had.len()) else {
        return false;
    };
    let last = had.len() - 1;
    if was.get(..all[last]) != now.get(..all[last]) {
        return false;
    }
    // One in another order has to be put in order again.
    if table && shown::is_sorted(doc, node) {
        return false;
    }
    // Whether there is air between them says the one before, which stays.
    let (from, head) =
        if table {
            (last, now.split_inclusive('\n').take(2).collect())
        } else {
            let one = &now[all[last - 1]..all[last]];
            let digits = one.trim_start_matches(|c: char| c.is_ascii_digit());
            let number =
                if digits.len() == one.len() {
                    String::new()
                } else {
                    let first =
                        now[..now.len() - now.trim_start_matches(|c: char| c.is_ascii_digit()).len()].parse::<usize>();
                    // A longer number moves all of them.
                    match first {
                        Ok(it) if it > 0 && (it + had.len() - 1).ilog10() == (it + all.len() - 1).ilog10() => {
                            if it == 1 { it.to_string() } else { (it + last - 1).to_string() }
                        }
                        _ => return false,
                    }
                };
            (last, number + digits)
        };
    let away = doc.create(Tag::Div);
    let mut view = view().options(options(true)).streaming(true).mount(doc, away);
    view.set_source(doc, &(head + &now[all[from]..]));
    let new = match view.sections() {
        [(_, it)] if table => doc.query_all_in(*it, "table:not(.md-recs) > tbody").unwrap_or_default().first().copied(),
        [(_, it)]
            if doc.node(*it).tag() == doc.node(node).tag()
                && doc.has_class(*it, "tasks") == doc.has_class(node, "tasks") =>
        {
            Some(*it)
        }
        _ => None,
    };
    let new = new.map(|it| doc.children(it).to_vec()).unwrap_or_default();
    let before = usize::from(!table);
    let fits = new.len() == all.len() - last + before && (table || airy(doc, new[0]) == airy(doc, had[last - 1]));
    if fits {
        sets(doc, &view, 0, None);
        doc.remove(had[last]);
        new[before..].iter().for_each(|it| doc.append(body, *it));
        if table {
            shown::tables(doc, node);
        }
    }
    doc.remove(away);
    fits
}

/// In a list with air between its things each has its words in a part of their own.
fn airy(doc: &Document, li: NodeId) -> bool {
    doc.children(li).iter().any(|it| doc.children(*it).iter().any(|it| doc.node(*it).tag() == Some(Tag::P)))
}

/// Goes on with what this view shows, or shows this instead. `coming`: all that is here of it while more comes. A page that
/// comes has one place from its first line on, and the page itself hears the rest.
fn show(doc: &mut Document, view: &mut MarkdownHandle, text: &str, coming: Option<&str>) {
    match coming.and_then(|_| crate::pages::tiny_on_its_way(text)) {
        Some((until, page)) => {
            shows(doc, view, &text[..until], coming);
            crate::pages::tiny_so_far(doc, view.root, page);
        }
        None => shows(doc, view, text, coming),
    }
}

fn shows(doc: &mut Document, view: &mut MarkdownHandle, text: &str, coming: Option<&str>) {
    #[cfg(test)]
    tests::READ.set(tests::READ.get() + text.len());
    view.set_streaming(coming.is_some());
    let starred = words::starred(text);
    let shown = words::numbers(&starred);
    let shown = shown::charts(&shown);
    // Plain words go on in their line, whatever stands before them, until Markdown could change them. Bound the extra spans on
    // long lines. When it was read, and how far what one sees goes.
    struct Open(f64, usize);
    let long = view.sections().last().and_then(|(_, node)| doc.state::<Grown>(*node)).map(|it| it.0.clone());
    let was = long.as_deref().unwrap_or(view.source());
    if let Some((range, node)) = view.sections().last()
        && let Some(delta) = shown.strip_prefix(was)
        && let Some(Open(read, seen)) = doc.state::<Open>(*node).map(|it| Open(it.0, it.1))
    {
        let plain = |c: char| c.is_alphanumeric() || " ,.!?'’\"–—-".contains(c);
        let all = shown.trim_end();
        if coming.is_some()
            && doc.now - read < FADES
            && delta.len() <= 128
            && !delta.contains('\n')
            && !was.ends_with('\n')
            && let Some(more) = all.get(seen..).filter(|it| it.chars().all(plain))
            && let Some(before) = all.get(range.start..seen)
            && let run = before.rsplit(|c| !plain(c)).next().unwrap_or_default()
            && let word = run.rsplit(' ').next().unwrap_or_default()
            && word.starts_with(char::is_alphabetic)
            && (run.contains(' ') || run == before)
            && let Some(line) = open_line(doc, *node).filter(|it| doc.text_content(*it).ends_with(word))
        {
            if !more.is_empty() {
                doc.append_text(line, more);
                doc.set_state(*node, Open(read, all.len()));
            }
            return;
        }
        if delta.is_empty() && seen > was.trim_end().len() {
            view.set_source(doc, &shown);
            return sets(doc, view, 0, coming);
        }
    }
    if coming.is_some() && long.as_deref() == Some(&*shown) {
        return;
    }
    if let Some(coming) = coming
        && let Some((range, node)) = view.sections().last().cloned()
        // The kit counts from its first word, and its sign stands before that.
        && let Some(begins) = shown.get(..range.start).map(|it| it.rfind('\n').map_or(0, |at| at + 1))
        && was.get(..begins) == shown.get(..begins)
        && let (Some(was), Some(now)) = (was.get(begins..), shown.get(begins..))
        && grows_at_its_end(doc, node, was, now)
    {
        let tables: Vec<_> = view.sections().iter().map(|it| it.1).filter(|it| doc.has_class(*it, "tbl")).collect();
        widths(doc, &tables, coming);
        doc.set_state(node, Grown(shown.to_string()));
        doc.set_state(node, Open(doc.now, shown.trim_end().len()));
        return;
    }
    match shown.strip_prefix(view.source()) {
        Some("") => return,
        Some(more) => view.append(doc, more),
        None => view.set_source(doc, &shown),
    }
    if coming.is_some()
        && let Some((_, node)) = view.sections().last()
    {
        doc.set_state(*node, Open(doc.now, view.source().trim_end().len()));
    }
    sets(doc, view, 0, coming);
}

/// A link to a session is kept, which the kit knows nothing of.
fn options(breaks: bool) -> Options {
    Options { breaks, schemes: Schemes::new(["nova"]), ..Options::default() }
}

/// What Markdown looks like wherever it stands: in an answer, and in a file that an agent wrote.
pub fn view() -> MarkdownView {
    MarkdownView::default()
        .options(options(false))
        .on_code_span(piece)
        .on_copy(|doc, text| doc.copy(text.into()))
        .on_open(|doc, _, source, _| super::large::open(doc, "mermaid", source))
        .sources(true)
}

/// All of a short text at once.
pub fn page(doc: &mut Document, at: NodeId, text: &str) {
    let mut view = view().mount(doc, at);
    view.set_source(doc, &words::numbers(&words::starred(&words::drives(text))));
    sets(doc, &view, 0, None);
}

/// How large a diagram is by itself is known once it is laid out, beside the pictures of the window. Its letters are 16 then,
/// and here they are a little smaller than the words, from its first part to its last.
fn own_size(doc: &mut Document, figure: NodeId) {
    let svg = doc.query_all_in(figure, ".mfig-body > svg").ok().and_then(|it| doc.node(*it.first()?).intrinsic);
    if let Some(svg) = svg {
        doc.style(figure).var("--own", &format!("{}px", svg.w * 0.8));
        if doc.has_class(figure, "drawing") && svg.h > 0.0 {
            doc.style(figure).var("--drawing-ratio", &format!("{}", svg.w / svg.h));
        }
    }
}

/// The drawing is one image. Name its parts and read the first connections in their written order.
fn diagram_name(source: &str) -> String {
    let mut name = String::from("Diagram.");
    for line in source.lines().map(str::trim).filter(|s| !s.is_empty() && !s.starts_with("%%")) {
        if matches!(line, "sequenceDiagram" | "autonumber" | "end")
            || line.starts_with("flowchart ")
            || line.starts_with("graph ")
        {
            continue;
        }
        let line = ["participant ", "actor ", "subgraph "].iter().find_map(|p| line.strip_prefix(*p)).unwrap_or(line);
        let line = line
            .replace("<-->", " both ways with ")
            .replace("-->>", " to ")
            .replace("->>", " to ")
            .replace("-->", " to ")
            .replace("<br/>", " ")
            .replace("<br>", " ");
        for word in line.split_whitespace() {
            let word = word.split_once('[').map_or(word, |(_, text)| text).trim_matches(['"', ']', '(', ')']);
            if !word.is_empty() {
                name.push(' ');
                name.push_str(word);
            }
        }
        name.push('.');
        if name.len() > 320 && name.chars().count() > 320 {
            break;
        }
    }
    nova_model::clip(&name, 320)
}

#[cfg(test)]
thread_local! {
    /// For `tests/scrolls.rs`: each piece of code is one of its own, as it was until 0.0.10.
    pub static AS_BEFORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Code in an answer is read, not worked on: light and grey tell the words of a language and what is remarked from the rest,
/// and colour stays what says something. All else looks as the line it stands in, so it is no piece of its own there: those
/// were most of what an answer took to come, to be laid out and to go.
pub fn alike(doc: &Document, line: NodeId) -> &'static [Token] {
    use Token::*;
    #[cfg(test)]
    if AS_BEFORE.get() {
        return &[];
    }
    if doc.closest(line, "pre").is_none_or(|pre| !doc.matches(pre, ".answer .md pre")) {
        return &[];
    }
    &[
        DocComment,
        Function,
        Macro,
        Variable,
        Property,
        String,
        Escape,
        Number,
        Constant,
        Type,
        Heading,
        Link,
        Operator,
        Punctuation,
    ]
}

/// Code whose lines would be cut is as wide as the longest of them. Only what is new is read: a block that is whole keeps what
/// it was given, and long code that still comes stands in parts, which have one edge at the right.
fn code_wide(doc: &mut Document, view: &MarkdownHandle, all: Vec<NodeId>) {
    struct Wide(usize);
    let open = view.sections().last().map(|it| it.1);
    let sets = |doc: &mut Document, code, long: usize| -> bool {
        let was = doc.state::<Wide>(code).map(|it| it.0);
        if was.is_some_and(|it| it >= long) {
            return false;
        }
        doc.set_state(code, Wide(long));
        // What is narrower than any talk is as wide as that by itself.
        if long >= 40 {
            doc.style(code).var("--own-wide", &format!("calc({long} * 0.54em + 29px)"));
        }
        true
    };
    let mut news = false;
    for code in all {
        if doc.state::<Wide>(code).is_some() && !doc.inclusive_ancestors(code).any(|it| Some(it) == open) {
            continue;
        }
        let &[head, pre, ..] = doc.children(code) else { continue };
        let letters = |line: &str| line.trim_end().chars().map(|it| if it == '\t' { 2 } else { 1 }).sum();
        news |= sets(doc, code, doc.text_content(pre).lines().map(letters).max().unwrap_or(0));
        // What a command printed: agents give it no language.
        let says = doc.children(head).first().map_or(String::new(), |it| doc.text_content(*it));
        doc.toggle_class(code, "printed", matches!(&*says, "" | "text" | "txt" | "log" | "console" | "output"));
    }
    if news && doc.has_class(view.root, "code-on") {
        let parts = doc
            .query_all_in(
                doc.parent(view.root).unwrap_or(view.root),
                ":has(+ .code-on) > .code:last-child, .code-on > .code",
            )
            .unwrap_or_default();
        let long = parts.iter().filter_map(|it| Some(doc.state::<Wide>(*it)?.0)).max().unwrap_or(0);
        parts.into_iter().for_each(|it| {
            sets(doc, it, long);
        });
    }
}

/// So many milliseconds the words under diagrams wait for them, all of a page at once.
const LATE: f64 = 300.0;

/// In less room than this a table that does not fit is a list: each row by itself, and before each cell what it is about.
const STACKS: f32 = 640.0;

/// So many letters a column of a small table has room for, and how wide such a table is at the most.
const AMPLE: usize = 11;
const ROOM: f32 = 600.0;

/// What a sheet cannot see, in all parts from this one on: how wide the columns of a table are, that a thought begins bold, which
/// makes it a part of its own, or is bold from end to end, which makes it a heading, and that under these words stands what is
/// still to do.
pub fn sets(doc: &mut Document, view: &MarkdownHandle, from: usize, coming: Option<&str>) {
    struct Observed;
    let Some((first, _)) = view.sections().get(from) else { return };
    let text = coming.unwrap_or(if from == 0 { view.source() } else { &view.source()[first.start..] });
    // One question for all of them: it is asked in every part with every piece that comes.
    const WHAT: &str = ":is(.tbl, .code, .mfig, h1, h2, h3, h4, strong, a, .ilink, code[data-go])";
    let (mut tables, mut codes, mut figures, mut heads) = (vec![], vec![], vec![], vec![]);
    for (_, part) in &view.sections()[from..] {
        for at in doc
            .matches(*part, WHAT)
            .then_some(*part)
            .into_iter()
            .chain(doc.query_all_in(*part, WHAT).unwrap_or_default())
        {
            match doc.node(at).tag() {
                Some(Tag::Div) if doc.has_class(at, "tbl") => tables.push(at),
                Some(Tag::Div) if doc.has_class(at, "code") => codes.push(at),
                Some(Tag::H1 | Tag::H2 | Tag::H3 | Tag::H4 | Tag::Strong) => heads.push(at),
                Some(Tag::A | Tag::Code | Tag::Span) => super::links::signed(doc, at),
                _ => figures.push(at),
            }
        }
    }
    for figure in &view.figures {
        if let Some(body) =
            doc.query_all_in(figure.el, ".mfig-body:not([aria-label^='Diagram.'])").unwrap_or_default().first()
        {
            doc.set_attr(*body, "aria-label", diagram_name(&figure.source));
        }
    }
    let mut late = vec![];
    for figure in figures {
        if doc.state::<Observed>(figure).is_none() {
            doc.set_state(figure, Observed);
            doc.observe_size(figure, |doc, figure, _| own_size(doc, figure));
            // What is there all at once has words under a diagram that nobody has drawn yet.
            let waits = doc.query_all_in(figure, ".mmd-wait").is_ok_and(|it| !it.is_empty());
            if let Some(it) = view.figures.iter().find(|it| waits && it.el == figure) {
                doc.add_class(figure, "drawn-later");
                let all = undrawn(doc);
                all.borrow_mut().push(figure);
                let its = Rc::clone(&all);
                doc.on_unmount(figure, move || its.borrow_mut().retain(|it| *it != figure));
                late.push(figure);
                let code = format!("```mermaid\n{}\n```", it.source.trim_end());
                drawn(doc, figure, code, move |doc| {
                    doc.remove_class(figure, "drawn-later");
                    // The talk hears of its new height a picture or two later.
                    doc.after_for(figure, 100.0, move |_| all.borrow_mut().retain(|it| *it != figure));
                });
            }
        }
    }
    // Words that come late are worse than words that move once.
    if !late.is_empty() {
        doc.after_for(view.root, LATE, move |doc| {
            for figure in late {
                if doc.contains(figure) {
                    doc.remove_class(figure, "drawn-later");
                }
            }
        });
    }
    widths(doc, &tables, text);
    shown::tables(doc, view.root);
    code_wide(doc, view, codes);
    for head in heads {
        let bold = doc.node(head).tag() == Some(Tag::Strong);
        let at = doc.parent(head).filter(|_| bold).unwrap_or(head);
        if !bold || doc.children(at).first() == Some(&head) {
            let alone = bold && doc.children(at).len() == 1 && doc.text_content(at).len() < 60;
            doc.toggle_class(at, "leads", bold && !alone);
            doc.toggle_class(at, "titled", alone);
            doc.toggle_class(at, "to-do", words::still_open(&doc.text_content(head)));
        }
    }
}

/// A table as the browser lays it out moves with every word in it. Each column gets of the room what its longest cell has of
/// all of them, and never less than its longest word or a few short ones: before that the table goes sideways.
fn widths(doc: &mut Document, tables: &[NodeId], text: &str) {
    struct Tracks(Vec<[usize; 2]>);
    let all = if tables.is_empty() { vec![] } else { words::columns(text) };
    for (table, columns) in tables.iter().zip(&all).filter(|_| tables.len() <= all.len()) {
        // The kit's prose records have fewer summary columns and own their widths.
        if doc.query_all_in(*table, ".md-recs").is_ok_and(|it| !it.is_empty()) {
            continue;
        }
        if doc.state::<Tracks>(*table).is_some_and(|it| it.0 == *columns) {
            continue;
        }
        doc.set_state(*table, Tracks(columns.clone()));
        let (mut tracks, mut all, mut least) = (String::new(), 0.0, 0.0);
        let gaps = 24 * columns.len().saturating_sub(1);
        // A longer number further down moved all columns behind it. Where there is room each has some for that from the start.
        let ample: usize = columns.iter().map(|it| it[1].max(AMPLE)).sum();
        let ample = if ample as f32 * 0.54 * 15.0 + gaps as f32 <= ROOM { AMPLE as f32 * 0.54 } else { 0.0 };
        for [word, long] in columns.iter().map(|it| it.map(|letters| letters as f32 * 0.54)) {
            let (some, wide) = (long.min(word.max(5.5 + long / 12.0)), long.max(ample));
            tracks += &format!("minmax({some}em,{wide}fr)");
            (all, least) = (all + wide, least + some);
        }
        doc.add_class(*table, "even");
        let least = least * 15.0 + gaps as f32;
        doc.observe_size(*table, move |doc, table, room| {
            let broad = least > room.w + 0.5;
            doc.toggle_class(table, "stacks", broad && room.w < STACKS);
            doc.toggle_class(table, "broad", broad && room.w >= STACKS);
        });
        doc.style(*table).var("--columns", &tracks).var("--needs", &format!("calc({all}em + {gaps}px)"));
    }
}

pub fn bind(doc: &mut Document, nova: &Nova, around: &Around, i: usize, old: Option<NodeId>) -> NodeId {
    let node = old.unwrap_or_else(|| {
        let node = doc.create(Tag::Div);
        doc.add_class(node, "talk-row");
        node
    });
    let thing = around.thing;
    let Some(row) = nova.desk.row(thing, i) else { return node };
    let told = nova.desk.told(thing, i);
    let pages = nova.desk.looked_up(thing, i);
    // Its steps have no row, so what it says before and after one stands together.
    let speaks =
        |i: Option<usize>| i.and_then(|i| nova.desk.row(thing, i)).is_some_and(|it| kind(&it.is) == "row-answer");
    let joins = |i| around.messenger && kind(&row.is) == "row-answer" && speaks(i);
    let folded = |i: usize| match nova.desk.row(thing, i).map(|it| (it.id, it.is)) {
        Some((id, Is::Fold { took, about, open, .. })) => Some(Worked { id, says: words::worked(took), about, open }),
        _ => None,
    };
    // In Nova's own talk that line is in this one. Elsewhere it stands over the answer.
    let below = told.as_ref().filter(|_| around.messenger).and_then(|_| folded(i + 1));
    // Elsewhere "Done in 18 s" does, or the row that says how it ended. Of a plain answer nobody else does.
    let worked = below.as_ref().map(|it| it.open).or(told.as_ref().filter(|it| it.says_took).map(|_| false));
    let in_line = around.messenger
        && kind(&row.is) == "row-fold"
        && i.checked_sub(1).is_some_and(|i| nova.desk.told(thing, i).is_some());
    // A question, a small page and a picture that a press opens are blocks, and most answers have none. While one grows this
    // is asked thirty times a second, and to look through all that stands there took a tenth of the work.
    let words = if let Is::Words { text, .. } = &row.is { *text } else { "" };
    let blocks = words.contains("```") || words.contains("~~~");
    let asks = blocks && shown::parts::may_ask(words);
    let changes = blocks && nova_model::sums::may_change(words);
    let heard = (asks || changes).then(|| heard(nova, thing, i)).flatten();
    let sums = changes.then(|| shown::sums::Heard::of(nova, (thing, row.id), words, heard.is_some())).flatten();
    let answered = asks.then(|| replied(nova, thing, row.id.item, words)).flatten();
    let cards = asks.then(|| shown::card::All::of(nova, thing, row.id, words, heard.is_some()));
    let runs = nova.desk.runs_at(thing, i);
    // Copy and the time go when the next thing is said, or they would stand between the two.
    let ends = || nova.desk.said_waiting(thing).is_empty() && next(nova, around, i).is_none();
    let newest = told.as_ref().map(|it| it.newest && (around.messenger || ends()));
    let shown = Shown {
        runs: if runs.is_empty() {
            0
        } else {
            let mut hash = DefaultHasher::new();
            runs.iter().for_each(|it| (&it.brief, &it.says, &it.folder).hash(&mut hash));
            hash.finish() | 1
        },
        id: row.id,
        heard: (asks || changes).then(|| {
            let mut hash = DefaultHasher::new();
            (heard, &answered, &cards, &sums).hash(&mut hash);
            hash.finish()
        }),
        version: row.version,
        kind: kind(&row.is),
        picture: if let Is::Work(it) = &row.is { picture(nova, it) } else { None },
        thought: matches!(&row.is, Is::Work(it) if it.thought),
        site: matches!(&row.is, Is::Work(it) if site(nova, it).is_some()),
        sees: if let Is::Work(it) = &row.is { sees::state(nova, thing, it) } else { None },
        there: sees::there(nova, thing, &row.is),
        messenger: around.messenger,
        unnamed: if around.messenger && kind(&row.is) == "row-answer" {
            let (all, asking) = (nova.desk.unnamed(thing, i), nova.desk.asking(thing, i));
            let mut hash = DefaultHasher::new();
            (&all, &asking, files::stands_open(nova, row.id.item)).hash(&mut hash);
            if all.is_empty() && asking.is_empty() { 0 } else { hash.finish() | 1 }
        } else {
            0
        },
        above: around.above == Some(row.id.item),
        beside: around.beside == Some(row.id.item),
        comes_back: matches!(&row.is, Is::Work(it) if comes_back(nova, thing, it)),
        brings: if let Is::Work(it) = &row.is { brings(nova, it).map(|it| it.2) } else { None },
        last_step: nova.desk.step(thing, i).is_some_and(|it| it[1]),
        ends: if row.inside == nova_desk::BLOCK {
            let other = |i: Option<usize>| {
                i.and_then(|i| nova.desk.row(thing, i)).is_none_or(|it| it.inside != nova_desk::BLOCK)
            };
            [other(i.checked_sub(1)), other(Some(i + 1))]
        } else {
            [false; 2]
        },
        said_above: {
            let came = match &row.is {
                // While it goes on another one may come, and then this would have to say it again.
                Is::Live { it, .. } if nova.desk.is_of_past(thing, row.id.item) => {
                    Some(&*it.came).filter(|it| !it.is_empty())
                }
                _ => None,
            };
            let near = |i: Option<usize>| i.filter(|_| came.is_some()).and_then(|i| nova.desk.row(thing, i));
            let only = near(Some(i + 1)).is_none_or(|it| it.inside < row.inside);
            near(i.checked_sub(1)).filter(|_| only).is_some_and(|it| match it.is {
                Is::Head { figure, .. } => Some(figure) == came,
                _ => false,
            })
        },
        inside: row.inside,
        works: (row.inside > 0 || matches!(row.is, Is::Passed { .. })) && !row.over,
        past: nova.desk.is_of_past(thing, row.id.item),
        first: i == 0 && !nova.desk.around(thing).older,
        headed: row.headed,
        turns: kind(&row.is) == "row-mine"
            && i.checked_sub(1).and_then(|i| nova.desk.row(thing, i)).is_some_and(|it| kind(&it.is) != "row-mine"),
        joins: [
            joins(i.checked_sub(1).filter(|i| nova.desk.told(thing, *i).is_none())),
            joins(told.is_none().then_some(i + 1)),
        ],
        // In Nova's own talk everything stands in bubbles.
        beat: if around.messenger { [0; 3] } else { beat(nova, around, i, &row) },
        least: if around.messenger { 0 } else { least(nova, around, i) },
        told: newest,
        lists: pages.is_some_and(|it| it.2),
        changed: if let Is::Work(it) = &row.is { changed(nova, thing, row.id, it) } else { None },
        worked,
        passed: if let Is::Passed { all, .. } = &row.is { names(nova, thing, all) } else { 0 },
        leads: if let Is::Said(it) = &row.is { super::names::lead(nova, thing, it.files) } else { 0 },
        made: if let Is::Made(it) = &row.is { crate::files::looks(nova, thing, row.id.item, it) } else { 0 },
    };
    let old = doc.state::<Shown>(node).copied();
    if old == Some(shown) && doc.has_class(node, "in-line") == in_line {
        return node;
    }
    // Another kind of row begins anew. The same one only changes.
    if old.is_none_or(|old| old.kind != shown.kind) {
        if let Some(old) = old {
            doc.remove_class(node, old.kind);
        }
        for child in doc.children(node).to_vec() {
            doc.remove(child);
        }
        doc.add_class(node, shown.kind);
        doc.remove_class(node, "all");
    }
    if matches!(shown.kind, "row-answer" | "row-mine" | "row-said") {
        let id = row.id;
        all::reads(doc, node, move |n| {
            let at = n.desk.row_ids(thing).position(|it| it.0 == id);
            at.and_then(|at| n.desk.row(thing, at)).map_or_else(String::new, |it| says(n, thing, &it))
        });
    }
    let whole = matches!(row.is, Is::Words { live: false, .. });
    doc.toggle_class(node, "row-last", shown.last_step);
    doc.toggle_class(node, "in-story", shown.inside > 0);
    doc.toggle_class(node, "under-work", shown.works);
    doc.toggle_class(node, "of-past", shown.past);
    doc.toggle_class(node, "row-first", shown.first);
    doc.toggle_class(node, "still-wrong", row.wrong);
    doc.toggle_class(node, "inside-2", shown.inside == 2);
    doc.toggle_class(node, "inside-3", shown.inside > 2);
    doc.toggle_class(node, "row-turns", shown.turns);
    doc.toggle_class(node, "told-under", shown.headed);
    doc.toggle_class(node, "in-line", in_line);
    doc.toggle_class(node, "joins-above", shown.joins[0]);
    doc.toggle_class(node, "joins-below", shown.joins[1]);
    if old.is_none_or(|old| (old.beat, old.least) != (shown.beat, shown.least)) {
        let [over, below, own] = shown.beat.map(|it| format!("{it}px"));
        doc.style(node).var("--above", &over).var("--below", &below).var("--own", &own);
        if shown.least == 0 && old.is_some_and(|it| it.least > 0) && next(nova, around, i).is_some() {
            leaves_free(doc, node, (thing, row.id), nova.larger(), shown.beat[1]);
        } else {
            // The place over it closes, and this one goes up into its room. All of them together stay as high as they are, so the page
            // stands.
            let more = old.filter(|it| it.id == row.id).map_or(0, |it| shown.least - it.least);
            let takes = more > 0 && opened::goes_on(doc);
            doc.toggle_class(node, "takes-room", takes);
            if takes {
                doc.style(node).var("--takes", &format!("{more}px"));
            }
            doc.style(node).var("--part", &format!("{}px", shown.least));
        }
        if shown.least > 0 {
            nova.see::<Rooms>().1.borrow_mut().insert(thing, (row.id, shown.least));
        }
    }
    if let Some(over) =
        i.checked_sub(1).filter(|_| old.is_none_or(|it| it.id != row.id)).and_then(|i| nova.desk.row(thing, i))
    {
        goes_up(doc, node, (thing, over.id));
    }
    doc.toggle_class(node, "row-told", shown.told.is_some());
    doc.toggle_class(node, "row-whole", whole);
    doc.toggle_class(node, "row-proves", kind(&row.is) == "row-files" && nova.desk.proof(thing, i).is_some());
    doc.toggle_class(node, "row-newest", shown.told == Some(true));
    doc.toggle_class(node, "row-lists", shown.lists);
    if whole && sums.is_some() {
        shown::sums::comes_whole(doc, node);
    }
    draw(doc, node, nova, thing, row, shown, told.map(|it| (it, below, pages)));
    swap::begins(doc, node, &runs);
    if let Some(cards) = cards {
        let kept = nova.see::<shown::picks::Kept>().of(thing, shown.id);
        shown::picks::stands(doc, node, (thing, shown.id), answered.as_deref(), kept, whole);
        shown::card::stands(doc, node, (thing, shown.id), cards);
    }
    if let Some(sums) = sums {
        shown::sums::stands(doc, node, (thing, shown.id), sums, whole);
    }
    if blocks && matches!(shown.kind, "row-answer") {
        crate::pages::tiny_stands(doc, node, thing);
        shown::pictures::stands(doc, node, nova, (thing, shown.id));
    }
    let large = (whole || shown.told.is_some())
        && doc.query_all_in(node, ".md-cards, figure, .tbl").is_ok_and(|it| !it.is_empty());
    doc.toggle_class(node, "row-large", large);
    doc.toggle_class(node, "row-stays", large && shown.told == Some(false));
    doc.set_state(node, shown);
    node
}

/// What the person said to what this answer asks, also while that waits to be read. Numbers of it that they sent alone leave
/// it open, and what was taken with them stands before them.
fn replied(nova: &Nova, thing: ThingId, item: ItemId, words: &str) -> Option<String> {
    let mine = |it: &'_ nova_model::Item| match &it.body {
        nova_model::Body::Said(it)
            if it.by == Who::Me
                && nova_model::tools::by_nova(&it.files).is_none()
                && !it.left_out
                && it.sent != nova_model::Sent::TakenBack =>
        {
            Some(it.text.clone())
        }
        _ => None,
    };
    for text in nova.desk.below(thing, item).filter_map(mine) {
        let Some(back) = nova_model::parts::Back::read(&text).filter(|it| shown::sums::hears(nova, words, it)) else {
            return Some(text);
        };
        let taken: Vec<_> = back.taken().collect();
        if !taken.is_empty() {
            return Some(shown::picks::lines(&taken));
        }
    }
    None
}

/// What the person said next.
fn heard(nova: &Nova, thing: ThingId, i: usize) -> Option<&str> {
    (i + 1..).map_while(|i| nova.desk.row(thing, i)).find_map(|it| match it.is {
        Is::Said(it) if *it.by == Who::Me && it.by_nova.is_none() => Some(it.text),
        _ => None,
    })
}

/// Which row this is, and whether it is the line of work that stands together.
pub fn line_of(doc: &Document, node: NodeId) -> Option<(RowId, bool)> {
    let work = |kind| matches!(kind, "row-rest" | "row-quiet");
    doc.state::<Shown>(node).map(|it| (it.id, work(it.kind)))
}

/// This row is a thought that is over.
pub fn is_thought(doc: &Document, node: NodeId) -> bool {
    doc.state::<Shown>(node).is_some_and(|it| it.thought)
}

/// What is said of the lines of a step that are not here, when they do not come by themselves in a moment.
pub(super) fn lacks(nova: &Nova, thing: ThingId, id: RowId) -> Option<String> {
    let lacks = nova.desk.lacks_lines(thing, id)?;
    (!lacks.1).then_some(lacks.0)
}

/// The words of a row, as they stand there.
pub fn says(nova: &Nova, thing: ThingId, row: &Row) -> String {
    let some = |all: &[&str]| all.iter().filter(|it| !it.is_empty()).copied().collect::<Vec<_>>().join(" ");
    // Nobody takes the end of it for the whole.
    let opened = |line: String, out: &str| {
        let lacks = nova.desk.lacks_lines(thing, row.id).map(|it| it.0 + "\n").unwrap_or_default();
        format!("{line}\n{lacks}{}", out.trim_end())
    };
    match &row.is {
        Is::Said(it) => it.asked.map_or_else(|| it.says().into_owned(), |asked| format!("{asked}\n{}", it.text)),
        Is::Words { text, live } => all::plain(&words::drives(&nova.desk.answer_copy(thing, text, *live))),
        Is::Work(it) => {
            let changes = it.changes.map_or_else(String::new, |it| words::lines(it.added, it.removed));
            let line = some(&[it.verb, &it.thing, &changes, it.came().unwrap_or_default()]);
            if it.open && !it.out.is_empty() {
                opened(line, &it.out)
            } else {
                std::iter::once(&line).chain(&it.last).map(|it| &**it).collect::<Vec<_>>().join("\n")
            }
        }
        Is::Passed { all, open } => {
            let whole =
                |it: &(Passed, &str)| if it.1.is_empty() { it.0.line.to_string() } else { it.1.trim_end().into() };
            let one = |it: &Talk| {
                let name = nova.desk.name_then(it.other, it.newest.name);
                let to = if it.asked.is_some() { "To " } else { "" };
                let says = if *open {
                    it.all.iter().map(whole).collect::<Vec<_>>().join("\n\n")
                } else {
                    let back = it.answer().into_iter();
                    it.asked.iter().chain(back).map(|it| &*it.line).collect::<Vec<_>>().join("\n")
                };
                let says = if says.is_empty() { it.newest.line.to_string() } else { says };
                format!("{to}{name}: {says}")
            };
            all.iter().map(one).collect::<Vec<_>>().join("\n")
        }
        Is::Job { open, .. } => {
            let job = nova.desk.job(thing, row.id, *open);
            some(&[&job.name, &job.says()])
        }
        Is::Fold { took, failed, .. } => some(&[&words::worked(*took), failed]),
        Is::Rest { about, .. } => (*about).into(),
        Is::Live { it, .. } => {
            let changes = it.changes.map_or_else(String::new, |it| words::lines(it.added, it.removed));
            let line = some(&[&it.who, it.words(), &changes, &it.came, &it.wrong]);
            match &it.open {
                Some(open) if !open.out.is_empty() => opened(line, &open.out),
                _ => std::iter::once(&line).chain(&it.last).map(|it| &**it).collect::<Vec<_>>().join("\n"),
            }
        }
        Is::Head { says: name, figure, changes, .. } => {
            some(&[name, figure, &changes.map_or_else(String::new, |it| words::lines(it.added, it.removed))])
        }
        Is::Thinks { text, .. } => text.to_string(),
        Is::Quiet { says, figure, .. } => some(&[says, figure]),
        Is::Saw(all) => all.iter().map(|it| crate::files::shot_called(nova, it)).collect::<Vec<_>>().join("\n"),
        Is::Read { open: false, .. } => String::new(),
        Is::Read { read, .. } => {
            let all = sources::list(read);
            all.iter().map(|it| it.address.to_owned()).chain(sources::rest(read)).collect::<Vec<_>>().join("\n")
        }
        Is::Made(it) => it.came().map(plugs::called).collect::<Vec<_>>().join("\n"),
        Is::Files(_) if let Some(it) = nova.desk.proof_at(thing, row.id) => super::proof::says(it),
        Is::Files(all) => {
            all.iter().map(|it| some(&[plugs::called(&it.path), &changed_lines(it)])).collect::<Vec<_>>().join("\n")
        }
        Is::Plan { plan, .. } => {
            let sign = |it| match it {
                StepState::Done => "[x]",
                StepState::Now => "[>]",
                StepState::Todo => "[ ]",
            };
            plan.phases
                .iter()
                .flat_map(|it| &it.steps)
                .map(|it| some(&[sign(it.state), &it.text]))
                .collect::<Vec<_>>()
                .join("\n")
        }
        Is::Ask(it) if it.open => String::new(),
        Is::Ask(it) => some(&[it.text, it.wants.as_ref().map_or("", |it| &it.thing), it.says()]),
        Is::Shared(_) => String::new(),
        Is::End(words) => words.clone(),
        Is::Over(end, why) => some(&[&end.says, &end.tests, why]),
        Is::Speaks(who) => nova.desk.speaker(thing, who).name,
    }
}

/// The whole talk: its steps line by line, and all else apart.
pub fn says_all(nova: &Nova, thing: ThingId) -> String {
    let (mut out, mut step) = (String::new(), false);
    for row in nova.desk.talk(thing) {
        let words = says(nova, thing, &row);
        if words.is_empty() {
            continue;
        }
        let was = std::mem::replace(
            &mut step,
            matches!(
                row.is,
                Is::Work(_) | Is::Passed { .. } | Is::Job { .. } | Is::Head { .. } | Is::Live { .. } | Is::Quiet { .. }
            ),
        );
        out.push_str(if out.is_empty() {
            ""
        } else if was && step {
            "\n"
        } else {
            "\n\n"
        });
        out.push_str(&words);
    }
    out
}

/// Whose a row is. That alone says how far it stands from the one before it.
#[derive(Clone, Copy, PartialEq)]
enum Whose {
    /// Somebody says it to the agent.
    Said,
    /// One thing of the agent, or a line of Nova's own.
    Its,
    /// It belongs to what stands right before it.
    Under,
    /// It lies on one ground with the one before it.
    Ground,
}

/// Three distances and no other (decided 64): inside a step, between two of them, between question and answer. In whole dots, or
/// lines tremble while something under them unrolls.
const INSIDE: i32 = 6;
const NEXT: i32 = 12;
const TURN: i32 = 24;
/// Under the last answer, where the talk ends.
const ENDS: i32 = 18;

/// Whose it is, and how far one can press it above and below what is seen of it, shut and open. A new kind of row says so here.
/// Nothing: nobody sees it in the talk.
fn stands(around: &Around, row: &Row) -> Option<(Whose, [i32; 2])> {
    use Whose::{Ground, Its, Said, Under};
    Some(match &row.is {
        Is::Said(it) if it.by_nova.is_some() => (Said, [5; 2]),
        Is::Said(it) if *it.by == Who::Me => (Said, [0; 2]),
        Is::Said(_) => (Said, [4, 0]),
        // One line of words, the head that it becomes and a step are equally high, so that none of them moves another one.
        Is::Words { .. } => (Its, [3; 2]),
        Is::Work(it) if row.inside == nova_desk::BLOCK && (it.tool.is_some() || it.thought) => (Ground, [0; 2]),
        Is::Live { .. } => (Its, [6; 2]),
        Is::Work(_) | Is::Rest { .. } => (Its, [5; 2]),
        Is::Job { .. } => (Its, [5; 2]),
        Is::Passed { .. } => (Its, [5; 2]),
        Is::Head { .. } => (Its, [6; 2]),
        Is::Fold { .. } => (Its, [4; 2]),
        // What it thinks stands where its next step comes, and that moves nothing.
        Is::Quiet { .. } | Is::Thinks { .. } => (Its, [6; 2]),
        Is::Files(_) => (Under, [0, 5]),
        Is::Made(_) | Is::Saw(_) => (Under, [0; 2]),
        // While it is worked by, the line over the box has it.
        Is::Plan { .. } if around.above == Some(row.id.item) => return None,
        Is::Plan { .. } => (Its, [0; 2]),
        Is::Shared(_) => (Its, [6; 2]),
        Is::Ask(it) if it.open => return None,
        // It opens in the room under its answer and brings its own.
        Is::Read { .. } => return None,
        Is::Ask(_) | Is::Speaks(_) => (Its, [6; 2]),
        Is::End(_) | Is::Over(..) => (Its, [5, 6]),
    })
}

/// What one sees next in the talk.
fn next(nova: &Nova, around: &Around, i: usize) -> Option<(Whose, [i32; 2])> {
    (i + 1..nova.desk.rows(around.thing)).find_map(|i| stands(around, &nova.desk.row(around.thing, i)?))
}

/// The room over a row and under it, so that what is seen stands at its distance, and what it has of its own under it.
fn beat(nova: &Nova, around: &Around, i: usize, row: &Row) -> [i32; 3] {
    let thing = around.thing;
    let Some((is, [over, own])) = stands(around, row) else { return [0; 3] };
    let told = |i: usize, row: &Row| !matches!(row.is, Is::End(_) | Is::Over(..)) && nova.desk.told(thing, i).is_some();
    // Every row has the shortest distance under it, whatever comes next, so that none gets lower when something does.
    let under = |is: Whose, own: i32| if is == Whose::Ground { 0 } else { (INSIDE - own).max(0) };
    let was = |i: usize| {
        let row = nova.desk.row(thing, i)?;
        Some((stands(around, &row)?, told(i, &row)))
    };
    let above = match (0..i).rev().find_map(was) {
        // What comes after an answer stands under its room.
        None | Some((_, true)) => 0,
        Some(((was, [_, own]), _)) => {
            let far = match (was, is) {
                (Whose::Ground, Whose::Ground) => 0,
                (Whose::Said, _) | (_, Whose::Said) => TURN,
                (_, Whose::Under | Whose::Ground) => INSIDE,
                (_, Whose::Its) => NEXT,
            };
            far - own - under(was, own)
        }
    };
    // That of an answer is its own: Copy and the time lie in it, and one points at them there.
    let below = match next(nova, around, i) {
        Some((_, [over, _])) if told(i, row) => TURN - own - over,
        None if !nova.desk.said_waiting(thing).is_empty() => TURN - own,
        // With the line over the box gone the last words stand as far over the box as before, and Copy and the time have their
        // place where it was. So nothing moves when a turn is over.
        None if is_told_under(nova, thing, i, row) => ENDS - own,
        _ => under(is, own),
    };
    [(above - over).max(0), below, own]
}

/// Copy and the time lie under this, in the room that comes after it, and not in a line of its own that says how it ended or
/// what proves it.
fn is_told_under(nova: &Nova, thing: ThingId, i: usize, row: &Row) -> bool {
    !matches!(row.is, Is::End(_) | Is::Over(..))
        && nova.desk.told(thing, i).is_some()
        && !(matches!(row.is, Is::Files(_)) && nova.desk.proof(thing, i).is_some())
}

/// They are the last that one reads of this talk.
pub fn ends_told(nova: &Nova, thing: ThingId) -> bool {
    let last = nova.desk.rows(thing).checked_sub(1);
    last.is_some_and(|i| nova.desk.row(thing, i).is_some_and(|row| is_told_under(nova, thing, i, &row)))
}

/// In each talk the most that a part of a turn had as its room so far, by where that turn begins. And the line that holds it now, with how
/// much of it: two talks beside each other can both work.
#[derive(Default)]
struct Rooms(
    std::cell::RefCell<std::collections::HashMap<ThingId, (u64, f32)>>,
    std::cell::RefCell<std::collections::HashMap<ThingId, (RowId, i32)>>,
);

/// No part gets more of it than this: the line that counts, the last three steps, and two lines of what a command says or of a thought.
fn most() -> f32 {
    4.0 * opened::LINE + opened::says_high(2)
}

/// A time that is over in the next picture and not in this one.
const NEXT_PICTURE: f64 = 1.0;

/// The line that had the room of its part until now, and how much of that was free. It keeps that under it for this picture, because the list
/// knows from the picture before how high a row is: one that gets lower in the same picture in which another comes would count as it was,
/// what is free under the talk would be taken for that and given back, and the page would come down. So the new one goes up into what is
/// free (`goes_up`), and in the next picture neither has anything of it. Nothing moves for that. One for each talk.
#[derive(Default)]
struct Free(std::collections::HashMap<ThingId, (RowId, f32)>);

fn leaves_free(doc: &mut Document, node: NodeId, (thing, id): (ThingId, RowId), larger: f32, below: i32) {
    let inside = doc.children(node).iter().map(|it| doc.rect_now(*it).raw()).map(|it| it.y + it.h).fold(0.0, f32::max);
    let row = doc.rect_now(node).raw();
    let free = if inside > 0.0 { ((row.y + row.h - inside) / larger - below as f32).max(0.0) } else { 0.0 };
    let root = doc.root();
    let mut all = doc.take_state::<Free>(root).unwrap_or_default();
    all.0.insert(thing, (id, free));
    doc.set_state(root, all);
    doc.style(node).var("--part", "0px").var("--free", &format!("{free}px"));
    doc.after_for(node, NEXT_PICTURE, move |doc| {
        let mut all = doc.take_state::<Free>(root).unwrap_or_default();
        all.0.remove(&thing);
        doc.set_state(root, all);
        doc.style(node).var("--free", "0px");
    });
}

/// A line that came just now, and `over` is the one over it.
fn goes_up(doc: &mut Document, node: NodeId, (thing, over): (ThingId, RowId)) {
    let free = doc.state::<Free>(doc.root()).and_then(|it| it.0.get(&thing)).filter(|it| it.0 == over).map(|it| it.1);
    let Some(free) = free else {
        return;
    };
    doc.style(node).var("--goes-up", &format!("{free}px"));
    doc.after_for(node, NEXT_PICTURE, move |doc| _ = doc.style(node).var("--goes-up", "0px"));
}

/// So high the last line of the part that goes on is at least. When a part folds the next one has its room from its first step on. So
/// the page comes back down only when the turn is over, and steps that come then move nothing (#755, number 182). The first part of a turn
/// has the one place for what goes on and no more: "an empty place of 84 points stands under the first step until there are three" (#730).
fn least(nova: &Nova, around: &Around, i: usize) -> i32 {
    /// What goes on has one place, as high as a thought of two lines, or as its heading and a line.
    const PLACE: f32 = opened::LINE + 24.0;
    if next(nova, around, i).is_some() {
        return 0;
    }
    let Some((over, turn)) = nova.desk.goes_on_under(around.thing, i) else { return 0 };
    // A message that waits stands right under it, and takes the room.
    if !nova.desk.said_waiting(around.thing).is_empty() {
        return 0;
    }
    let high = |i| match nova.desk.row(around.thing, i).map(|it| it.is) {
        Some(Is::Live { it, .. }) => opened::high(it),
        _ => opened::LINE,
    };
    // Words bring their own room, line by line.
    let words = matches!(nova.desk.row(around.thing, i), Some(Row { is: Is::Words { .. }, .. }));
    // What a command said stands a moment longer than that runs, and is that place.
    let says = |i| matches!(nova.desk.row(around.thing, i), Some(Row { is: Is::Live { it, .. }, .. }) if !it.last.is_empty() && it.wrong.is_empty());
    let held = (i - over.min(3)..i).any(says);
    let (own, mut above) = (if words || held { high(i) } else { high(i).max(PLACE) }, 0.0);
    // An opened line has hundreds over it.
    for i in (i - over..i).rev() {
        if above >= most() {
            break;
        }
        above += high(i);
    }
    let mut all = nova.see::<Rooms>().0.borrow_mut();
    let had = all.entry(around.thing).or_insert((turn, 0.0));
    if had.0 != turn {
        *had = (turn, 0.0);
    }
    had.1 = had.1.max(above + own).min(most());
    // Under what the person said it has more room over it, and that is no line.
    let said = over == 0
        && (0..i)
            .rev()
            .find_map(|i| stands(around, &nova.desk.row(around.thing, i)?))
            .is_some_and(|it| it.0 == Whose::Said);
    (had.1 - above).max(0.0) as i32 + if said { TURN - NEXT } else { 0 }
}

/// So much of a row is room around it.
pub fn room(nova: &Nova, around: &Around, i: usize) -> f32 {
    if around.messenger {
        return 0.0;
    }
    let least = |it| (it as f32 - opened::LINE).max(0.0);
    // What comes under the line that had it goes into what is free there: `goes_up`.
    let over = || i.checked_sub(1).and_then(|i| nova.desk.row(around.thing, i));
    let had = nova.see::<Rooms>().1.borrow().get(&around.thing).copied();
    let had = had.filter(|it| matches!(over(), Some(Row { id, is: Is::Live { it: step, .. }, .. }) if id == it.0 && step.last.is_empty() && step.open.is_none()));
    let free = least(self::least(nova, around, i)) - had.map_or(0.0, |it| least(it.1));
    nova.desk.row(around.thing, i).map_or(0.0, |row| beat(nova, around, i, &row)[..2].iter().sum::<i32>() as f32 + free)
}

/// It has a row, and nobody sees anything there.
pub fn is_away(around: &Around, row: &Row) -> bool {
    !matches!(row.is, Is::Read { open: true, .. }) && stands(around, row).is_none()
}

fn kind(is: &Is) -> &'static str {
    match is {
        Is::Said(it) if *it.by == Who::Me && it.by_nova.is_none() => "row-mine",
        Is::Said(_) => "row-said",
        Is::Words { .. } => "row-answer",
        Is::Work(_) => "row-work",
        Is::Passed { .. } => "row-hops",
        Is::Job { .. } => "row-job",
        Is::Fold { .. } => "row-fold",
        Is::Rest { .. } => "row-rest",
        Is::Live { .. } => "row-live",
        Is::Head { .. } => "row-heads",
        Is::Thinks { .. } => "row-thinks",
        Is::Quiet { .. } => "row-quiet",
        Is::Read { .. } => "row-read",
        Is::Made(_) => "row-made",
        Is::Saw(_) => "row-saw",
        Is::Files(_) => "row-files",
        Is::Plan { .. } => "row-plan",
        Is::Ask(it) if it.open => "row-asks",
        Is::Ask(_) => "row-asked",
        Is::Shared(_) => "row-shared",
        Is::End(_) | Is::Over(..) => "row-ended",
        Is::Speaks(_) => "row-speaks",
    }
}

fn draw(doc: &mut Document, node: NodeId, nova: &Nova, thing: ThingId, row: Row, shown: Shown, told: Option<Under>) {
    let id = row.id;
    let read = sees::read_here(nova, thing, &row.is);
    match row.is {
        Is::Words { text, live } => {
            let (mut unnamed, asking) = if shown.unnamed > 0 { unnamed(nova, thing, id) } else { (vec![], vec![]) };
            // Who asks has a line with that.
            unnamed.retain(|it| asking.iter().all(|other| other.thing != it.0));
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| {
                let waits = live.then(|| nova.flow.waits(id.item));
                let text = if live { Cow::Borrowed(text) } else { pictures(nova, thing, text) };
                let text = words::citations(&text, live);
                let text = nova.desk.by_name(thing, &text);
                let text = &*words::short_links(&text);
                let said = if shown.messenger {
                    // The face stands at the head of the talk and nowhere in it.
                    ui!(retain doc, at => <div class="bubbles">
                        <div class="bubble">{|doc: &mut Document, at| say(doc, at, text, waits)}</div>
                        for (to, name, agent) in unnamed, key = to { <div class="unnamed">{|doc: &mut Document, at| session(doc, at, to, name, agent)}</div> }
                        if !asking.is_empty() { <div class="asks-here">{|doc: &mut Document, at| files::asking(doc, at, nova, thing, id.item, &asking)}</div> }
                    </div>)
                } else {
                    say(doc, at, text, waits)
                };
                super::links::sites(doc, nova, node);
                said
            })
        }
        // It stands over the box, and here once it is answered.
        Is::Ask(it) if it.open => {}
        Is::Said(it) => {
            _ = match &it.to {
                Some((to, more)) => handed_on(doc, node, thing, id, &it, to, more.as_deref()),
                None if it.by_nova.is_some() => of_nova(doc, node, thing, id, &it),
                None => said(doc, node, nova, thing, id, &it),
            }
        }
        Is::Work(it)
            if shown.changed.is_some()
                && let Some(set) = it.set.filter(|it| !it.key.is_empty()) =>
        {
            let key = id.item.to_string();
            _ = ui!(retain doc, node => <div class="made-routine">{|doc: &mut Document, at| control::settings::piece(doc, at, nova, set, &key)}</div>);
        }
        Is::Work(it) if shown.inside == nova_desk::BLOCK && (it.tool.is_some() || it.thought) => {
            _ = opened::step(doc, node, nova, (thing, id), &it, shown.ends)
        }
        Is::Thinks { text, open, live } => _ = opened::thinks(doc, node, nova, (thing, id), &text, [open, live]),
        Is::Quiet { says, figure, wrong, open, .. } => {
            _ = opened::quiet(doc, node, (thing, id), [says, figure], wrong, open)
        }
        Is::Work(_) if shown.changed.is_some() => {
            _ = ui!(retain doc, node => <div class="made-routine">{|doc: &mut Document, at| control::itself::piece(doc, at, nova, thing, id.item)}</div>);
        }
        Is::Work(it) if shown.messenger && it.did == Some(What::Routine) && it.wrong.is_none() => {
            _ = itself(doc, node, &it)
        }
        Is::Work(it) if it.did == Some(What::Answers) => _ = answers(doc, node, thing, id, &it),
        // Until its turn is over what it looks at stands there as it is seen now, and moves nothing as it gets small.
        Is::Work(it) if shown.inside > 0 && shown.sees.is_none() && !it.pictures.is_empty() => {
            _ = sees::strip(doc, node, nova, thing, id, &it)
        }
        Is::Work(it) if let Some(state) = shown.sees => {
            _ = sees::draw(doc, node, nova, (thing, id), &it, shown.picture, state)
        }
        Is::Work(it) => _ = work(doc, node, nova, (thing, id), &it, shown.picture, shown.inside > 0),
        Is::Passed { all, open } => _ = passed::draw(doc, node, nova, (thing, id), &all, open),
        Is::Job { open, .. } => _ = passed::job(doc, node, nova, (thing, id), open),
        // What it did in that time stands in the hint.
        Is::Fold { took, about, failed, open } => {
            _ = fold(doc, node, thing, id, &words::worked(took), [about, failed], open)
        }
        Is::Rest { kinds, about, open, .. } => _ = rest(doc, node, nova, (thing, id), &kinds, about, open),
        Is::Live { it, reads } => {
            let mut it = it.clone();
            if shown.said_above {
                it.came.clear();
            }
            let leads = there::of_step(nova, thing, &it, &reads);
            let about = matches!(it.sign, nova_desk::Uses::Read | nova_desk::Uses::Write);
            let file = nova.desk.command(thing, it.id).filter(|_| about).map(|it| it.0.to_owned());
            opened::live(doc, node, nova, (thing, id), it, (leads, file), lacks(nova, thing, id))
        }
        Is::Head { says, works, wrong, figure, changes, open } => {
            let says = nova.desk.by_name(thing, &words::citations(says, false)).into_owned();
            _ = opened::head(doc, node, nova, (thing, id), &says, [works, wrong, open], (figure, changes))
        }
        Is::Read { read, open, rest } => _ = super::sources::draw(doc, node, nova, (thing, id), read, [open, rest]),
        Is::Made(it) => {
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| {
                crate::files::card(doc, at, nova, thing, id.item, it)
            })
        }
        Is::Saw(_) => {
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| {
                sees::last(doc, at, nova, thing, &read.0)
            });
            return;
        }
        Is::Files(_) if let Some(it) = nova.desk.proof_at(thing, id) => {
            _ = super::proof::draw(doc, node, nova, (thing, id), it, |doc, at| match told {
                Some(told) => under(doc, at, nova, (thing, id), told, shown.worked, true),
                None => at,
            })
        }
        Is::Files(all) => {
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| {
                files(doc, at, nova, thing, id.item, all, &nova.desk.made_files(thing, id.item))
            })
        }
        Is::Plan { plan, count, .. } => _ = steps(doc, node, plan, &count, [shown.above, shown.beside]),
        Is::Ask(it) => _ = answered(doc, node, &it),
        Is::Shared(it) => _ = rooms::card(doc, node, thing, it),
        Is::End(words) => {
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| {
                match nova.desk.forked_at(thing, id.item) {
                    Some(it) => forked::line(doc, at, &words, it),
                    None => ended(doc, at, &words),
                }
            });
        }
        Is::Over(end, why) => {
            _ = with(doc, node, nova, (thing, id), told, shown.worked, |doc, at| over(doc, at, &end, &why));
        }
        Is::Speaks(who) => _ = swap::line(doc, node, nova, (thing, id.item), who),
    }
    sees::read_stands(doc, node, nova, thing, read);
}

/// How a turn ended: a sign of its own for each way, and what the last run of its tests said.
fn outcome(doc: &mut Document, at: NodeId, it: &Close) -> NodeId {
    let (sign, class) = match it.is {
        End::Done => (Icon::Done, "end-done"),
        End::Wrong => (Icon::Wrong, "end-wrong"),
        End::Failed => (Icon::Wrong, "end-failed"),
        End::Stopped => (Icon::Stopped, "end-stopped"),
        End::Limit => (Icon::Limit, "end-limit"),
    };
    ui!(retain doc, at =>
        <span class={format!("told-end {class}")}><i:{sign}/><span class="fades">{&it.says}</span></span>
    )
}

/// It did not come to its end by itself: that stands where "Done" does, and why under it.
fn over(doc: &mut Document, node: NodeId, it: &Close, why: &str) -> NodeId {
    ui!(retain doc, node =>
        <div class="ended-by">
            <div class="ended-how digits">{|doc: &mut Document, at| outcome(doc, at, it)}if !it.tests.is_empty() { <span class="told-tests">{&it.tests}</span> }</div>
            if !why.is_empty() { <div>{|doc: &mut Document, at| ended(doc, at, why)}</div> }
        </div>
    )
}

/// Of a folder its name. Where it lay stands under the pointer.
fn ended(doc: &mut Document, node: NodeId, whole: &str) -> NodeId {
    let folder = nova_model::folder_gone(whole).and_then(|path| nova_model::files::names(path).next());
    ui!(retain doc, node => <p class="ended" title={folder.map(|_| whole.to_owned())}>{folder.map_or_else(|| whole.to_owned(), nova_model::no_folder)}</p>)
}

/// The last of an answer, and under it what is told of it.
fn with(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    told: Option<Under>,
    worked: Option<bool>,
    row: impl FnOnce(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    ui!(retain doc, node =>
        <div>
            {|doc: &mut Document, at| row(doc, at)}
            if let Some(told) = told { {|doc: &mut Document, at| under(doc, at, nova, (thing, id), told, worked, false)} }
        </div>
    )
}

/// What is told of an answer. `beside`: at the right edge of the line that proves its work, and not in one of its own.
fn under(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    (it, below, pages): Under,
    worked: Option<bool>,
    beside: bool,
) -> NodeId {
    ui!(retain doc, at =>
        <div class="told digits" class:beside={beside}>
            if let Some(end) = it.end.as_ref().filter(|_| below.is_none()) {
                <div class="ended-how">{|doc: &mut Document, at| outcome(doc, at, end)}</div>
                if !end.tests.is_empty() { <span class="told-tests">{&end.tests}</span> }
            }
            <button class="icon small told-copy" title="Copy the answer" aria-label="Copy the answer" on:click={move |doc: &mut Document, ev: &mut Event| copies(doc, ev.current, thing, id)}>
                <i:{Icon::Copy14}/><i:{Icon::Check12}/>
            </button>
            <span class="told-ago" title={clock_time(it.at)}>{|doc: &mut Document, at| clock::ago(doc, at, it.at)}</span>
            if let Some(it) = below { <div>{|doc: &mut Document, at| fold(doc, at, thing, it.id, &it.says, [it.about, ""], it.open)}</div> }
            if worked.is_none() { <span class="told-took">{|doc: &mut Document, at| crate::count::draw(doc, at, &words::counts(it.took.max(1_000)))}</span> }
            if let Some(it) = pages { <span class="read-in">{|doc: &mut Document, at| super::sources::pages(doc, at, nova, thing, it)}</span> }
            if let Some(words) = words::used(it.wrote, it.read) { <span class="told-by">{words}</span> }
            if let Some(model) = it.model { <span class="told-by">{model}</span> }
        </div>
    )
}

/// "14:32", and with its day when that was not today.
fn clock_time(at: Ms) -> String {
    let local = |at| chrono::DateTime::from_timestamp_millis(at).map(|at| at.with_timezone(&chrono::Local));
    let (Some(at), Some(now)) = (local(at), local(crate::nova::now())) else { return String::new() };
    at.format(if at.date_naive() == now.date_naive() { "%H:%M" } else { "%-d %B, %H:%M" }).to_string()
}

/// The whole answer goes to the clipboard as its agent wrote it, and a tick says so for a moment.
fn copies(doc: &mut Document, button: NodeId, thing: ThingId, id: RowId) {
    doc.add_class(button, "copied");
    doc.debounce(button, 1_400.0, move |doc| doc.remove_class(button, "copied"));
    hand(doc, move |n| {
        if let Some(text) = n.desk.whole_answer(thing, id.item) {
            n.copy(text)
        }
    });
}

/// Where the bracket closes that is open before this. A name can have such brackets itself.
fn closes(it: &str) -> Option<usize> {
    let (mut deep, mut pointed) = (0, false);
    it.find(|c| {
        pointed = c == '<' || pointed && c != '>';
        deep += if pointed { 0 } else { i32::from(c == '(') - i32::from(c == ')') };
        deep < 0
    })
}

/// No picture is drawn within an answer. One that is there is a link that opens it, and of one that is not it says so.
pub fn pictures<'a>(nova: &Nova, thing: ThingId, text: &'a str) -> Cow<'a, str> {
    if !text.contains("![") {
        return text.into();
    }
    let (mut out, mut code) = (String::with_capacity(text.len()), None);
    for line in text.split_inclusive('\n') {
        // Only as many of the same sign, and nothing after them, end what they began.
        let it = line.trim();
        let sign = it.chars().next().filter(|it| matches!(it, '`' | '~'));
        let many = it.chars().take_while(|it| Some(*it) == sign).count();
        code = match code {
            None if many >= 3 => Some((sign, many)),
            Some((of, least)) if of == sign && many >= least && many == it.len() => None,
            as_it_was => as_it_was,
        };
        let mut rest = line;
        while let Some((before, after)) = rest.split_once("![").filter(|_| code.is_none()) {
            out.push_str(before);
            let named = after.split_once("](").and_then(|(name, it)| Some((name, it.split_at_checked(closes(it)?)?)));
            let Some((name, (to, more))) = named.filter(|it| !it.0.contains(['[', '`']) && !before.contains('`'))
            else {
                out.push_str("![");
                rest = after;
                continue;
            };
            // One that is a link already stays the link that it is.
            if before.ends_with('[') && more.starts_with(")](") {
                out.push_str(name);
                rest = &more[1..];
                continue;
            }
            let place = to
                .strip_prefix('<')
                .and_then(|it| it.split('>').next())
                .or(to.split_whitespace().next())
                .unwrap_or_default();
            let gone = nova.desk.is_here(thing)
                && !place.contains("://")
                && crate::files::find(nova, thing, place).is_none_or(|it| !it.exists());
            let name = if name.is_empty() { short(place) } else { name };
            out += &if gone { format!("![Can't find {name}]({to})") } else { format!("[{name}]({to})") };
            rest = &more[1..];
        }
        out.push_str(rest);
    }
    out.into()
}

/// `waits`: what of it is here and not shown yet, while more comes.
pub fn say(doc: &mut Document, node: NodeId, text: &str, waits: Option<&str>) -> NodeId {
    write(doc, node, text, waits, true)
}

/// `heads`: its headings are larger than the rest.
pub fn write(doc: &mut Document, node: NodeId, text: &str, waits: Option<&str>, heads: bool) -> NodeId {
    let (text, live) = (words::drives(text), waits.is_some());
    let at = ui!(retain doc, node => <div class="answer" class:live={live}></div>);
    // The words behind a diagram wait until it is drawn whole. What was drawn once is there at once, so nothing under it moves.
    let held = doc.state::<Draws>(at).filter(|_| live).and_then(|it| {
        let ends = it.begins + text.get(it.begins..)?.find("\n```")? + 1;
        let (_, code) = words::drawing(&text[it.begins..ends], "```")?;
        (it.next.is_some() || it.now.is_some() && it.tried != code).then_some(ends)
    });
    let rest = held.map(|_| (text.to_string(), waits.unwrap_or_default().to_owned()));
    let (text, waits) = held.map_or((&*text, waits), |ends| (&text[..ends], Some("```")));
    let mut words = doc.state_mut::<Words>(at).map(std::mem::take).unwrap_or_default();
    // A line that began a thought can still belong to the one before. At the end a reference can reach right back to the start.
    let from = words.0.iter().rev().filter(|it| it.1.is_empty()).nth(usize::from(live)).map_or(0, |it| it.0);
    let from = if live { from } else { from.min(text.len()) };
    let whole = !live && text.contains("\n[") && text.contains("]: ");
    // The end can change words further up, as the name of a picture, and then all behind them stands elsewhere.
    let changed = words.0.windows(2).take_while(|two| !live && two[1].0 <= from).find(|two| {
        let (start, head, view, original) = &two[0];
        original.as_deref().or_else(|| view.source().strip_prefix(head.as_str())) != text.get(*start..two[1].0)
    });
    let from = changed.map_or(from, |two| two[0].0);
    let from = if whole || !text.is_char_boundary(from) { 0 } else { from };
    let (more, last) = if live { words::on_its_way_with(&text[from..], heads) } else { (0, text[from..].into()) };
    let from = from + more;
    let drawing = waits
        .and_then(|waits| words::drawing(&shown::charts(&text[from..]), waits))
        .filter(|(_, code)| !code.trim_start().starts_with("xychart") && !code.trim_start().starts_with("pie"));
    let last = drawing.as_ref().map_or(&*last, |(end, _)| &last[..(*end).min(last.len())]);
    // Code that is whole stands in one piece again.
    let part = live.then(|| open_code(last)).flatten();
    let (to, head) = part.map_or((from, ""), |(at, head)| (from + at, head));
    words.0.retain(|(start, head, view, _)| {
        let stays = *start <= to && (part.is_some() || head.is_empty());
        if !stays {
            doc.remove(view.root);
        }
        stays
    });
    let closed = words.0.len().saturating_sub(1);
    for (start, head) in [(0, ""), (from, ""), (to, head)] {
        if words.0.last().is_none_or(|it| it.0 < start) {
            // What an agent writes on a line of its own stands on one, as in a terminal.
            let view = view().options(options(true)).streaming(live).mount(doc, at);
            doc.toggle_class(view.root, "code-on", !head.is_empty());
            words.0.push((start, head.into(), view, None));
        }
    }
    // Of what waits whole cells count, or a column gets wider letter by letter.
    let coming = waits.map(|it| text[to..].to_owned() + &it[..it.rfind('|').unwrap_or(0)]);
    for i in 0..words.0.len() {
        let end = words.0.get(i + 1).map(|it| it.0);
        let (start, head, view, original) = &mut words.0[i];
        let (more, coming) = end
            .map_or((&last[to - from..], coming.as_deref()), |end| (text.get(*start..end).unwrap_or_default(), None));
        let same = |view: &MarkdownHandle| view.source().strip_prefix(head.as_str()) == Some(more);
        if i < closed && original.as_deref().map_or_else(|| same(view), |it| it == more) {
            continue;
        }
        let source = if head.is_empty() { Cow::Borrowed(more) } else { Cow::Owned(format!("{head}{more}")) };
        show(doc, view, &source, coming);
        *original = (end.is_some() && !same(view)).then(|| more.into());
    }
    if let Some((_, code)) = &drawing {
        let mut draws = doc.state_mut::<Draws>(at).map(std::mem::take).unwrap_or_default();
        draws.wants.clone_from(code);
        let begins = text.rfind("```").unwrap_or(0);
        // The one before is a part of the answer by now, and would stand there a second time until this one is drawn.
        if std::mem::replace(&mut draws.begins, begins) != begins {
            draws.now.take().into_iter().chain(draws.next.take()).for_each(|it| doc.remove(it));
        }
        draws.rest = rest;
        doc.set_state(at, draws);
        grows(doc, at);
    } else if let Some(draws) = doc.state_mut::<Draws>(at).map(std::mem::take) {
        draws.now.into_iter().chain(draws.next).for_each(|it| doc.remove(it));
    }
    let new = text.len().saturating_sub(std::mem::replace(&mut words.1, text.len()));
    #[cfg(feature = "measure")]
    if live {
        crate::meter::ADDED.set(crate::meter::ADDED.get() + new);
    }
    words.2.retain(|it| doc.now - it.1 < FADES);
    // Many at once are what was there before, or what comes late.
    if live && drawing.is_none() && (1..200).contains(&new) && !crate::pace::at_once(doc) {
        words.2.push((new, doc.now));
        crate::pace::words(doc);
        fades(doc, at, &mut words.2.clone());
    }
    doc.set_state(at, words);
    at
}

/// A diagram on its way: the one that is seen, the one that is laid out unseen, what that one is made of, and what is here by now.
#[derive(Default)]
struct Draws {
    now: Option<NodeId>,
    next: Option<NodeId>,
    tried: String,
    wants: String,
    /// Where its fence begins in the answer.
    begins: usize,
    /// All that is here and what waits, while words behind it are held back.
    rest: Option<(String, String)>,
}

/// The same flowchart from top to bottom instead of from left to right, or the other way round.
fn other_way(code: &str) -> String {
    let turned = |line: &str| {
        let (head, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let (way, rest) = rest.trim_start().split_at_checked(2).unwrap_or(("", rest));
        format!("{head} {}{rest}\n", if matches!(way, "LR" | "RL") { "TD" } else { "LR" })
    };
    let is_head = |line: &str| ["flowchart", "graph"].iter().any(|it| line.trim_start().starts_with(it));
    let mut done = false;
    code.split_inclusive('\n')
        .map(|line| {
            if !done && is_head(line) {
                done = true;
                turned(line)
            } else {
                line.to_owned()
            }
        })
        .collect()
}

/// When the diagram in here, made of this fence, stands as it stays. Until then nothing under it is shown, or it would move.
fn drawn(doc: &mut Document, at: NodeId, code: String, then: impl FnOnce(&mut Document) + 'static) {
    let mut then = Some(then);
    // The kit lays out a chart that is too wide a second time, the other way, and does not say when. So that one is asked for
    // here as well: when it is there the kit has it too, and shows it with the next picture.
    let (mut turns, mut other) = (true, None);
    doc.after_work_for(at, move |doc| {
        let is = |doc: &Document, what: &str| doc.query_all_in(at, what).is_ok_and(|it| !it.is_empty());
        if is(doc, ".mmd-wait") {
            return false;
        }
        if std::mem::take(&mut turns) && is(doc, ".turns:not(.failed)") {
            let mut turned = self::view().mount(doc, at);
            doc.add_class(turned.root, "draws");
            turned.set_source(doc, &other_way(&code));
            other = Some(turned.root);
            return false;
        }
        if let Some(other) = other.take() {
            doc.remove(other);
            return false;
        }
        if let Some(then) = then.take() {
            then(doc);
        }
        true
    });
}

struct Undrawn(Rc<RefCell<Vec<NodeId>>>);

/// The diagrams that were put there and do not stand yet as they stay.
pub fn undrawn(doc: &mut Document) -> Rc<RefCell<Vec<NodeId>>> {
    let body = doc.body();
    if doc.state::<Undrawn>(body).is_none() {
        doc.set_state(body, Undrawn(Rc::default()));
    }
    doc.state::<Undrawn>(body).map(|it| Rc::clone(&it.0)).unwrap_or_default()
}

/// Whether one of them is in here. It is asked with each picture in which a talk glides, so nothing is searched.
pub fn draws(doc: &Document, list: NodeId) -> bool {
    let all = doc.state::<Undrawn>(doc.body());
    all.is_some_and(|all| all.0.borrow().iter().any(|it| doc.inclusive_ancestors(*it).any(|it| it == list)))
}

/// The next one takes the place of the one before when it is there. So a diagram grows line by line without a gap, and what
/// cannot be drawn yet changes nothing.
fn grows(doc: &mut Document, at: NodeId) {
    let Some(draws) = doc.state_mut::<Draws>(at).filter(|it| it.next.is_none() && it.tried != it.wants) else { return };
    draws.tried.clone_from(&draws.wants);
    let code = format!("```mermaid\n{}```", draws.wants);
    let mut view = view().mount(doc, at);
    let next = view.root;
    doc.add_class(next, "draws");
    view.set_source(doc, &code);
    let Some(draws) = doc.state_mut::<Draws>(at) else { return };
    draws.next = Some(next);
    drawn(doc, next, code, move |doc| {
        let failed = doc.query_all_in(next, ".failed").is_ok_and(|it| !it.is_empty());
        let Some(draws) = doc.state_mut::<Draws>(at) else { return };
        draws.next = None;
        let gone = if failed { Some(next) } else { draws.now.replace(next) };
        for figure in doc.query_all_in(next, ".mfig").unwrap_or_default() {
            own_size(doc, figure);
        }
        doc.remove_class(next, "draws");
        gone.into_iter().for_each(|it| doc.remove(it));
        grows(doc, at);
        // The words behind it come now, and not only with the next piece.
        if let Some((text, waits)) =
            doc.state_mut::<Draws>(at).filter(|it| it.next.is_none()).and_then(|it| it.rest.take())
            && let Some(node) = doc.parent(at)
        {
            write(doc, node, &text, Some(&waits), doc.closest(node, ".thought").is_none());
        }
    });
}

/// A name or a command in what it says. That of a file or a site can be opened.
fn piece(doc: &mut Document, code: NodeId, text: &str) {
    let file = words::is_file(text);
    if doc.attr(code, "data-go").is_none() && (file || words::site(text).is_some()) {
        doc.set_attr(code, "data-go", text.to_owned());
    }
    // The folder stays in the text, unseen: whoever copies the sentence has all of the path.
    let (folder, text) = text.split_at(if file { words::name_in(text) } else { 0 });
    doc.toggle_class(code, "long", text.contains(' ') || text.len() > 60);
    doc.toggle_class(code, "longish", text.len() > 32);
    if !folder.is_empty() {
        let unseen = doc.create(Tag::Span);
        doc.add_class(unseen, "link-from");
        doc.append_text(unseen, folder);
        doc.append(code, unseen);
    }
    let text = doc.create_text(text);
    doc.append(code, text);
}

fn said(doc: &mut Document, node: NodeId, nova: &Nova, thing: ThingId, id: RowId, it: &Message) -> NodeId {
    let item = id.item;
    let (words, open) = if nova.desk.nova() == Some(thing) { words::said_with(it.text) } else { (it.text, None) };
    let from = match it.by {
        Who::Me => None,
        Who::Person(by) => Some((by.name.clone(), None)),
        Who::Caller(by) => Some((nova_desk::door::program(&by.name), None)),
        Who::Agent(id) => Some((nova.desk.thing(*id).map_or("another agent".into(), |t| t.name.clone()), Some(*id))),
    };
    // Of several answers each is a message to who reads it. What follows is about the last one.
    let (before, last) = it.each.split_at(it.each.len().saturating_sub(1));
    let (asked, words) = last.first().map_or((it.asked, words), |it| (Some(it.0), it.1));
    let back = nova_model::parts::Back::read(words);
    // What another agent sends can be a whole report, and what a person pastes a whole page. They come with their beginning.
    let agent = matches!(it.by, Who::Agent(_));
    let long = if agent { words.lines().count() > LINES || words.len() > LETTERS } else { is_long(words) };
    let cut = long && !it.open;
    let shows = if cut { beginning(words) } else { words };
    let before: Vec<_> = before
        .iter()
        .map(|&(asked, says)| (asked, says, if is_long(says) && !it.open { beginning(says) } else { says }))
        .collect();
    let long = long || before.iter().any(|it| is_long(it.1));
    let named = nova.desk.named_in(words, it.files.iter());
    let seen = named.partition_point(|it| it.0.end <= shows.len());
    let others = it.files.iter().filter(|file| *file != ROUTINE && !named.iter().any(|it| it.1 == **file)).enumerate();
    // What was seen comes first, then what was said about it.
    let (pictures, others): (Vec<_>, Vec<_>) = others.partition(|(_, file)| given::is_picture(file));
    let routine = super::compose::said_routine(it.files);
    // Its tab says who a helper is. What it was told is what its session sent, and that one is named in the box.
    let begins = nova
        .desk
        .thing(thing)
        .is_some_and(|it| it.inside && nova.desk.row_ids(thing).next().is_some_and(|first| first.0 == id));
    ui!(retain doc, node =>
        <div class="said">
            if let Some((name, agent)) = from.filter(|_| !begins) {
                <button class="from" on:click={press::opens(move |n| if let Some(id) = agent { n.act_then_type(|d| d.go(View::Thing(id))) })}>
                    if agent.is_some() { <i:{marks::of(nova, agent)}/> }<span class="fades">{name}</span>
                </button>
            }
            for (i, (asked, says, shows)) in before.into_iter().enumerate(), key = i {
                <div class="answered-too">
                    <p class="replies" title={asked}>{asked}</p>
                    <div class="bubble"><p class:begins={shows.len() < says.len()} class="of-person">{|doc: &mut Document, at| super::names::sent(doc, at, (nova, thing), shows, &[])}
                        if shows.len() < says.len() { {|doc: &mut Document, at| copied_too(doc, at, &says[shows.len()..])} }</p></div>
                </div>
            }
            if let Some(asked) = asked { <p class="replies" title={asked}>{asked}</p> }
            <div class="bubble">
                if routine { <span class="plate"><i:{Icon::Time}/>"Routine"</span> }
                if !pictures.is_empty() {
                    <div class="files seen">
                        for (i, file) in pictures, key = i {
                            <span class="given">{|doc: &mut Document, at| given::picture(doc, at, nova, thing, format!("sent-{item}-{i}"), file)}</span>
                        }
                    </div>
                }
                if let Some(back) = &back { {|doc: &mut Document, at| shown::card::bubble(doc, at, back)} }
                else if !words.is_empty() { <p class:begins={cut} class:of-person={!agent}>{|doc: &mut Document, at| super::names::sent(doc, at, (nova, thing), shows, &named[..seen])}
                    if shows.len() < words.len() { {|doc: &mut Document, at| copied_too(doc, at, &words[shows.len()..])} }</p> }
                if !others.is_empty() {
                    <div class="files">
                        for (i, file) in others, key = i {
                            <span class="given">
                                if let Some((it, of)) = given::letter(file) {
                                    <button class="file along" title="Show in the Inbox" on:click={press::opens(move |n| control::reads(n, of))}><span>{|doc: &mut Document, at| crate::gives::sign(doc, at, nova, &it.feed, &it.about)}</span><span class="fades">{&it.says}</span></button>
                                } else if let Some(along) = Along::of(file) {
                                    <button class="file along" title="Show on the drawing" on:click={press::opens(move |n| crate::plugs::shows(n, thing, &along))}><i:{given::of(nova, file)}/><span class="fades">{nova.desk.is_called(file)}</span></button>
                                } else {
                                    <span class="file"><i:{given::of(nova, file)}/><span class="fades">{nova.desk.is_called(file)}</span></span>
                                }
                            </span>
                        }
                    </div>
                }
            </div>
            if it.note.is_some() || it.again || it.back || open.is_some() || long {
                <div class="under">
                    if let Some((name, link)) = open {
                        <button class="act bare with-open fades" on:click={press::opens({ let link = link.to_owned(); move |n| super::follow(n, thing, &link) })}>{format!("with {name}")}</button>
                    }
                    if long { <button class="act bare" aria-expanded={it.open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>{if it.open { "Show less" } else { "Show more" }}</button> }
                    {|doc: &mut Document, at| arrives(doc, at, thing, item, it)}
                </div>
            }
        </div>
    )
}

/// Whether a message has arrived, and what one can do while it has not.
fn arrives(doc: &mut Document, at: NodeId, thing: ThingId, item: ItemId, it: &Message) -> NodeId {
    // Their own words come back into the box, and one goes on writing there. What was given to a card comes back into that.
    let own = !matches!(it.by, Who::Agent(_));
    let (text, files) = if it.back { (it.own().into_owned(), it.files.to_vec()) } else { Default::default() };
    ui!(retain doc, at =>
        <div class="arrives">
            if it.note.as_deref() == Some(words::STEERED) {
                <span class="steered" title={words::WHAT_STEERED}><i:redo class="small"/>{words::STEERED}</span>
            } else {
                <span>{it.note.as_deref()}</span>
            }
            if it.again { <button class="act bare" on:click={press(move |n| n.act(|d| d.send_again(thing, item)))}>{words::SEND_AGAIN}</button> }
            if it.now { <button class="act bare" title={words::WHAT_NOW} on:click={press(move |n| n.act_then_type(|d| d.send_now(thing, item)))}>{words::SEND_NOW}</button> }
            if it.back { <button class="act bare" on:click={press(move |n| if own { shown::comes_back(n, thing, item, (&text, &files), [false; 2]); n.act_then_type(|d| d.take_back(thing, item)) } else { n.act(|d| d.take_back(thing, item)) })}>{it.back_says()}</button> }
        </div>
    )
}

/// What the person said to those who help: the line that agents have between them, with their words alone. A press shows all
/// of them.
fn handed_on(
    doc: &mut Document,
    node: NodeId,
    thing: ThingId,
    id: RowId,
    it: &Message,
    to: &str,
    more: Option<&str>,
) -> NodeId {
    ui!(retain doc, node =>
        <div class="work hops">
            <button class="work-line" aria-expanded={it.open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                <span class="hop"><i:{Icon::ArrowRight}/><span class="hop-names fades">{to}</span>
                    if let Some(more) = more { <span class="hop-more">{format!(" {more}")}</span> }
                    <span class="hop-says fades">{nova_model::plain_line(it.text)}</span>
                </span>
                <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            </button>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at => <div class="gave"><pre class="gave-out scrolls">{it.text}</pre></div>))}
            if it.note.is_some() || it.again || it.back { <div class="under hop-under">{|doc: &mut Document, at| arrives(doc, at, thing, id.item, it)}</div> }
        </div>
    )
}

/// What Nova said to the agent, and nobody else did: which step of a plan begins here. It stands where the work is, and a
/// press shows all of a long one.
fn of_nova(doc: &mut Document, node: NodeId, thing: ThingId, id: RowId, it: &Message) -> NodeId {
    let (line, before) = (nova_model::plain_line(it.text), it.by_nova.and_then(words::before));
    let more = it.text.trim().contains('\n') || line.len() > ONE_LINE;
    let says = |doc: &mut Document, at| {
        ui!(retain doc, at => <span class="of-nova-line">
            <span class="of-nova-says fades">{&line}</span>
            if let Some(before) = &before { <span class="of-nova-before">{before}</span> }
        </span>)
    };
    ui!(retain doc, node =>
        <div class="work of-nova">
            if more {
                <button class="work-line" aria-expanded={it.open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                    {|doc: &mut Document, at| says(doc, at)}
                    <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
                </button>
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at => <div class="gave"><pre class="gave-out scrolls">{it.text}</pre></div>))}
            } else {
                <p class="work-line">{|doc: &mut Document, at| says(doc, at)}</p>
            }
            if it.note.is_some() || it.again || it.back { <div class="under">{|doc: &mut Document, at| arrives(doc, at, thing, id.item, it)}</div> }
        </div>
    )
}

/// So much of it stands in one line of a talk, also in a narrow window.
const ONE_LINE: usize = 60;

/// So much of what another agent says is seen before one opens it.
const LINES: usize = 3;
const LETTERS: usize = 200;

/// More of a folded one than can be seen: eleven lines hold 2,200 of the narrowest letters. A page that somebody pasted was
/// laid out to its end, which took 80 bytes for each letter, and again whenever its width changed.
fn beginning(words: &str) -> &str {
    let lines = words.match_indices('\n').nth(13).map(|it| it.0);
    let letters = words.char_indices().nth(4_000).map(|it| it.0);
    &words[..lines.into_iter().chain(letters).min().unwrap_or(words.len())]
}

/// What is not drawn of it: whoever copies past its end has it all the same.
fn copied_too(doc: &mut Document, at: NodeId, rest: &str) -> NodeId {
    let node = ui!(retain doc, at => <i class="said-rest"></i>);
    doc.set_copy_text(node, Some(rest.into()));
    node
}

/// Whether a person's words are cut: ten lines are seen of them then, so that a press always shows some more.
pub fn is_long(words: &str) -> bool {
    words.lines().map(|line| 1 + line.chars().count() / 64).sum::<usize>() > 14
}

/// The last part of a path.
pub fn short(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Its agent took the plan away, and nobody has taken that back or written another one.
fn comes_back(nova: &Nova, thing: ThingId, it: &Line) -> bool {
    it.did == Some(What::Removed) && nova.desk.plan_can_come_back(thing, it.whole)
}

/// The drawing that something was cleared from here, by which ask, and what a press does with it now.
fn brings(nova: &Nova, it: &Line) -> Option<(ThingId, uuid::Uuid, &'static str)> {
    let (drew, page) = it.drew.zip(it.to.and_then(View::thing))?;
    Some((page, drew.went?, crate::canvas::replaced::offers(nova, page, drew)?))
}

/// Another number whenever a line between agents looks different by something that is not in this talk.
fn names(nova: &Nova, thing: ThingId, all: &[Talk]) -> u64 {
    let mut hash = DefaultHasher::new();
    for it in all {
        nova.desk.name_then(it.other, it.newest.name).hash(&mut hash);
        super::passed::stands(nova, it).hash(&mut hash);
        super::passed::leads(nova, thing, it.other).hash(&mut hash);
        // All of what was sent can be read where the other talk has come.
        it.all.iter().for_each(|it| nova.desk.heard_there(&it.0).is_some().hash(&mut hash));
    }
    hash.finish()
}

/// A press that opens or closes what is under this line.
pub fn unfold(doc: &mut Document, ev: &mut Event, thing: ThingId, id: RowId) {
    let line = (ev.current, doc.rect(ev.current).raw().y);
    hand(doc, move |n| {
        super::looks(n, thing, Some(line));
        n.act(|d| d.unfold(thing, id));
    });
}

/// All that a turn did before its last words. Under the pointer it says what that was.
/// All that a turn did, in one line. What failed in it and nobody put right stands there, too, in red.
fn fold(
    doc: &mut Document,
    node: NodeId,
    thing: ThingId,
    id: RowId,
    says: &str,
    [about, failed]: [&str; 2],
    open: bool,
) -> NodeId {
    let named = [says, if says == about { "" } else { about }, failed];
    let named = named.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". ");
    ui!(retain doc, node =>
        <button class="took digits" class:open={open} title={about} aria-expanded={open.to_string()} aria-label={named}
            on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            if !failed.is_empty() { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
            <span class="fades">{says}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            if !failed.is_empty() { <span class="told-result told-wrong">{failed}</span> }
        </button>
    )
}

/// Work that stands together: a sign for each kind, and all of it in words and numbers. It stays where it is while it counts
/// on, and a press shows the kinds under it. Of helpers that are at work the sign and the light are over the box, and not
/// here again.
fn rest(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    kinds: &[Line],
    about: &str,
    open: bool,
) -> NodeId {
    if kinds.first().is_some_and(|it| it.tool == Some(&Tool::Agent)) {
        let live = about.starts_with("Started");
        let (says, took) = about
            .rsplit_once(", ")
            .filter(|(_, it)| {
                !live && ![words::FAILED, words::HALTED, words::PUT_ASIDE].iter().any(|no| it.contains(no))
            })
            .map_or((about, None), |(says, took)| (says, Some(took)));
        return ui!(retain doc, node =>
            <button class="work-line helpers-done" class:helpers-sent={live} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                <span class="helper-sign">if live { if let Some(sign) = picture(nova, &kinds[0]) { <i:{sign}/> } } else { {|doc: &mut Document, at| super::crew::over(doc, at, about.contains(words::FAILED), [words::HALTED, words::PUT_ASIDE].iter().any(|it| about.contains(it)))} }</span><span class="sent-says">{says}</span>if let Some(took) = took { <span class="digits sent-took">{took}</span> }<span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            </button>
        );
    }
    let signs = signs(nova, kinds);
    ui!(retain doc, node =>
        <button class="work-line steps-more" aria-expanded={open.to_string()}
            on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="steps-signs">for (i, it) in signs.iter().enumerate(), key = i { <i:{*it}/> }</span>
            <span class="digits fades steps-many">{|doc: &mut Document, at| crate::count::bare(doc, at, about)}</span>
            <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
        </button>
    )
}

/// Each picture once.
fn signs(nova: &Nova, kinds: &[Line]) -> Vec<Icon> {
    let mut signs: Vec<Icon> = vec![];
    for sign in kinds.iter().filter_map(|it| picture(nova, it)) {
        if !signs.contains(&sign) {
            signs.push(sign);
        }
    }
    signs
}

/// The picture before a step. One on a page, a terminal or another talk has that of the thing itself, and what it thought
/// has none: that is words.
fn picture(nova: &Nova, it: &Line) -> Option<Icon> {
    Some(match it.tool {
        Some(Tool::Read) if it.reads.is_empty() => Icon::FileText,
        Some(Tool::Read) => Icon::Image,
        Some(Tool::Write) => Icon::Pencil,
        Some(Tool::Run) => Icon::Terminal,
        Some(Tool::Search) => Icon::Search,
        Some(Tool::Web) => Icon::Globe,
        Some(Tool::Agent) => Icon::Users,
        Some(Tool::Other(name)) => {
            nova_model::used::used(name).service.map_or(Icon::Plug, crate::control::connect::mark_of)
        }
        None if it.thought => return None,
        None if it.is_compacted() => Icon::Smaller,
        None if matches!(it.to, Some(View::Plan(_))) => Icon::Plan,
        None if it.sorted.is_some() => Icon::Inbox,
        None if let Some(lead) = it.leads.and_then(Lead::read) => of_place(lead.place()),
        // Only a page is worked on, also one that is gone or that it may not touch.
        None if it.did == Some(What::Ran) => Icon::Globe,
        None if it.did == Some(What::Drew) => Icon::Canvas,
        None if matches!(it.did, Some(What::Found | What::Lacked)) => Icon::Search,
        None if it.looks.is_some() && it.to.is_none() => Icon::Monitor,
        None => match it.to.and_then(View::thing) {
            Some(to) if nova.desk.thing(to).is_some() => marks::of(nova, Some(to)),
            _ if matches!(it.did, Some(What::Opened | What::Read | What::Looked)) => of_address(it.whole),
            to => marks::of(nova, to),
        },
    })
}

/// The same for a step in the words that it had while it went on.
pub(super) fn deed(nova: &Nova, it: &nova_desk::Now, did: What) -> Icon {
    use nova_desk::WayTo;
    let to = match &it.leads {
        Some(WayTo::To(View::Plan(_), _)) => return Icon::Plan,
        Some(WayTo::Words(words)) if let Some(lead) = Lead::read(words) => return of_place(lead.place()),
        Some(WayTo::To(view, _) | WayTo::Signs(view)) => view.thing().filter(|it| nova.desk.thing(*it).is_some()),
        _ => None,
    };
    match did {
        What::Ran => Icon::Globe,
        What::Drew => Icon::Canvas,
        What::Found | What::Lacked => Icon::Search,
        _ if to.is_some() => marks::of(nova, to),
        // The verb stands before what it was about.
        What::Opened | What::Read | What::Looked => {
            let verbs = ["Look at ", "Read ", "Open "];
            of_address(verbs.iter().find_map(|verb| it.says.strip_prefix(verb)).unwrap_or(&it.says))
        }
        _ => Icon::Monitor,
    }
}

fn of_place(place: Place) -> Icon {
    match place {
        Place::Inbox => Icon::Inbox,
        Place::Usage => Icon::Usage,
        _ => Icon::Settings,
    }
}

/// What is not there has the sign of what its words lead to: a command, a file, and nearly always a page.
fn of_address(what: &str) -> Icon {
    if what.starts_with('$') {
        Icon::Terminal
    } else if nova_model::files::means_file(what) {
        crate::files::icon_of(what)
    } else {
        Icon::Globe
    }
}

/// To what it opened, also when that was put away since.
pub(super) fn goes(desk: &mut nova_desk::Desk, to: View) {
    if let Some(thing) = to.thing().and_then(|it| desk.thing(it)).filter(|it| it.settled && !it.is_thread()) {
        let id = thing.id;
        desk.settle(id, false);
    }
    desk.go(to);
}

/// The page that a step opened, when its site has a sign of its own.
fn site<'a>(nova: &'a Nova, it: &Line) -> Option<&'a str> {
    let to = it.to.and_then(View::thing).filter(|_| it.did == Some(What::Opened))?;
    match &nova.desk.thing(to)?.kind {
        nova_model::Kind::Page { url, .. } => Some(&**url).filter(|it| crate::pages::has_sign(nova, it)),
        _ => None,
    }
}

/// A step: its picture, the verb, the thing, and what came of it. A press opens all of that; one on what the agent did with
/// another thread goes there.
fn work(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    it: &Line,
    picture: Option<Icon>,
    story: bool,
) -> NodeId {
    let (to, helps) = (it.to, it.tool == Some(&Tool::Agent));
    if helps {
        return helped(doc, node, nova, thing, id, it);
    }
    // A name that is all in the line above needs no second place.
    let about = Some(it.whole.trim()).filter(|about| !about.is_empty() && *about != it.thing);
    let came = if it.out.is_empty() { it.result } else { &it.out }.trim_end();
    let changed = it.changes.is_some() && !it.out.is_empty();
    let result = it.came();
    // What a long command is for has its verb in it.
    let verb = !it.verb.is_empty();
    let file = matches!(it.tool, Some(Tool::Read | Tool::Write)).then_some(it.whole);
    let wrote = file.filter(|_| it.tool == Some(&Tool::Write)).map(str::to_owned);
    let bare = it.is_bare();
    // Words of the agent, and nothing that a tool gave.
    let reads = it.thought || it.is_compacted();
    let leads = there::of(nova, thing, it);
    let is_shot = matches!(leads, Some(Leads::Shot(_)));
    let led = leads.is_some();
    let opens = !led && !bare;
    let undo = it.sorted.and_then(|it| it.1).filter(|_| nova.desk.may_undo_sorted(thing));
    // What it was told is for the agent, and small. The line says it for the person.
    let told = it.did.is_some() && (it.wrong.is_some() || it.result == words::MISSING);
    let (site, mut own) = (site(nova, it), None);
    // What is not to be seen: where a file lies, the address of a page, how long it took.
    let place = (file.is_some() || it.did == Some(What::Opened)).then_some(it.whole).filter(|at| *at != it.thing);
    let page = to.and_then(View::thing).and_then(|to| nova.desk.thing(to)).and_then(|it| match &it.kind {
        nova_model::Kind::Page { url, .. } => Some(&**url),
        _ => None,
    });
    let cleared = brings(nova, it);
    let more: Vec<_> = page.or(place).into_iter().chain(it.took.as_deref()).collect();
    let at = ui!(retain doc, node =>
        <div class="work" class:compacted={it.is_compacted()}>
            <div class="work-head">
                <button class="work-line" disabled={bare && !led} data-tab-file={file} class:wrong={story && it.wrong.is_some()} data-more={(!more.is_empty()).then(|| more.join("\n"))} aria-expanded={opens.then(|| it.open.to_string())}
                    on:click={move |doc: &mut Document, ev: &mut Event| match leads.clone() {
                        Some(to) => open(doc, move |n| there::follow(n, thing, to)),
                        None => unfold(doc, ev, thing, id),
                    }}>
                    if site.is_some() { <i ref={&mut own} class="link-pic"/> } else if let Some(picture) = picture { <i:{picture}/> }
                    if verb { <span class="verb">{it.verb}</span> }
                    <span class="fades" class:thing={!it.thought}>{&it.thing}</span>
                    if opens { <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span> }
                    if let Some(c) = it.changes { {|doc: &mut Document, at| lines(doc, at, c.added, c.removed)} }
                    if let Some(says) = result { <span class="result fades">{says}</span> }
                    if it.times > 1 { <span class="times digits">{words::many(it.times, "time", "times")}</span> }
                </button>
                if it.live && it.tool == Some(&Tool::Run) { {|doc: &mut Document, at| super::prints::stop(doc, at, thing, id.item, it.whole, true)} }
                if comes_back(nova, thing, it) { <button class="act bare" aria-label={format!("{} {} {}", words::UNDO, it.verb, it.thing)} on:click={press(move |n| n.act(|d| d.do_plan(DoPlan::Keep { thing })))}>{words::UNDO}</button> }
                if let Some((page, ask, says)) = cleared { <button class="act bare" aria-label={format!("{says} {}", it.thing)} on:click={press(move |n| { crate::canvas::replaced::swaps(n, page, ask); n.focus_box(); })}>{says}</button> }
                if let Some(batch) = undo { <button class="act bare" aria-label={format!("{} {} {}", words::UNDO, it.verb, it.thing)} on:click={press(move |n| n.act(|d| d.undo_sorted(thing, batch)))}>{words::UNDO}</button> }
            </div>
            if it.result == words::of_note(NOT_LET) {
                <div class="not-let">
                    <p>{words::of_note(NOT_LET)}</p>
                    if nova.desk.is_here(thing) {
                        <button class="act bare" on:click={press(|n| rights::opens(n, Right::Press))}>"Open Accessibility"</button>
                        <button class="act bare" on:click={press(|n| rights::opens(n, Right::See))}>"Open Screen Recording"</button>
                    }
                </div>
            } else if !it.last.is_empty() {
                <div class="gave-last">for (i, line) in it.last.iter().enumerate(), key = i { <pre class:fades={i > 0}>{line}</pre> }</div>
            }
            if !bare && !is_shot { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at =>
                <div class="gave" class:thought={reads} class:to-agent={told}>
                    if let Some(path) = wrote.clone() { {|doc: &mut Document, at| there::file(doc, at, thing, path)} }
                    else if let Some(about) = about { <pre class="gave-of">{about}</pre> }
                    if let Some(lacks) = lacks(nova, thing, id).filter(|_| it.open) { <p class="gave-none">{lacks}</p> }
                    if changed {
                        <div class="gave-out scrolls">
                            for (i, line) in came.lines().enumerate(), key = i { <pre class={part(line)}>{line}</pre> }
                        </div>
                    } else if reads {
                        {|doc: &mut Document, at| thinks::says(doc, at, nova, thing, came, None)}
                    } else {
                        if !came.trim().is_empty() { <pre class="gave-out scrolls">{came}</pre> }
                    }
                    if came.trim().is_empty() && !reads && !it.live && it.wrong.is_none() { <p class="gave-none">"No output"</p> }
                </div>
            ))} }
        </div>
    );
    if let (Some(own), Some(url)) = (own, site) {
        crate::pages::shows_sign(doc, nova, own, url);
    }
    at
}

/// Who helped and is done, in the same parts as over the box: its name with its kind, what came of it in one line, how long
/// it took. A press goes to its talk. Without one it opens what it reported.
fn helped(doc: &mut Document, node: NodeId, nova: &Nova, thing: ThingId, id: RowId, it: &Line) -> NodeId {
    let (to, came) = (it.to.and_then(View::thing), nova_model::plain_line(&it.out));
    let aside = it.result == words::ASIDE;
    let came = match it.wrong {
        _ if aside => it.result.to_owned(),
        Some(wrong) if came.is_empty() => wrong.to_owned(),
        None if came.is_empty() && !it.result.is_empty() => it.result.to_owned(),
        None if came.is_empty() && !it.live => "Done".to_owned(),
        None if came.is_empty() => words::AT_WORK.to_owned(),
        _ => came,
    };
    let broke = it.wrong.is_some() || it.result == words::CUT_OFF;
    // One without a page of its own runs within the program of this session.
    let agent = nova.desk.provider(to.unwrap_or(thing));
    let stands = match () {
        () if it.live => Stands::Works,
        () if broke => Stands::Failed,
        () if aside || it.result == nova_model::STOPPED => Stands::Stopped,
        () => Stands::Done.told(to.is_some_and(|it| nova.desk.is_unseen(it))),
    };
    let named = marks::listed(&[&it.thing, &nova.desk.runs_as(to.unwrap_or(thing))]);
    ui!(retain doc, node =>
        <div class="work">
            <button class="work-line helped" title={named.clone()} class:broke={broke} aria-expanded={to.is_none().then(|| it.open.to_string())} aria-label={marks::listed(&[&it.thing, &came, it.took.as_deref().unwrap_or("")])}
                on:click={move |doc: &mut Document, ev: &mut Event| match to {
                    None => unfold(doc, ev, thing, id),
                    Some(to) => open(doc, move |n| crate::helpers::shows(n, thing, to)),
                }}>
                <span class="helper-sign">{|doc: &mut Document, at| crate::signs::named(doc, at, agent, stands, &named)}</span>
                <span class="helper-name"><span class="fades">{&it.thing}</span></span>
                <span class="helper-now fades">{came}</span>
                <span class="helper-time digits">{it.took.as_deref().unwrap_or("")}</span>
            </button>
            if to.is_none() { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at => <div class="gave"><pre class="gave-out scrolls">{it.out.trim_end()}</pre></div>))} }
        </div>
    )
}

/// All that what was changed here shows, as one number.
fn changed(nova: &Nova, thing: ThingId, id: RowId, it: &Line) -> Option<u64> {
    if let Some(set) = it.set.filter(|it| !it.key.is_empty()) {
        return control::settings::state(nova, set);
    }
    it.set.filter(|_| it.did == Some(What::Routine)).and_then(|_| control::itself::state(nova, thing, id.item))
}

/// Something that Nova does by itself was made, changed or ran: a line as any other that says what was done, and a press shows it beside.
fn itself(doc: &mut Document, node: NodeId, it: &Line) -> NodeId {
    let to = it.to.and_then(View::thing);
    ui!(retain doc, node =>
        <button class="work-line itself-line" title={it.whole} on:click={press(move |n| control::itself::opens(n, to))}><i:{Icon::Time}/><span class="verb">{it.verb}</span><span class="fades thing">{&it.thing}</span></button>
    )
}

/// The person's own words that Nova's next ones are about, small over them. A press shows them where they were said.
fn answers(doc: &mut Document, node: NodeId, thing: ThingId, id: RowId, it: &Line) -> NodeId {
    ui!(retain doc, node =>
        <button class="act bare answers-to" title={it.whole} aria-label={format!("Answers: {}", it.whole)} on:click={press(move |n| n.act(|d| d.go_to_wish(thing, id.item)))}><i:{Icon::Replied}/><span class="fades">{it.whole}</span></button>
    )
}

/// A session that Nova put on something, as it stands in its words when they name it.
fn session(doc: &mut Document, node: NodeId, to: ThingId, name: &str, agent: &str) -> NodeId {
    ui!(retain doc, node =>
        <button class="act bare session-link" title="Open" on:click={press::opens(move |n| n.act_then_type(|d| goes(d, View::Thing(to))))}>{|doc: &mut Document, at| crate::signs::helps(doc, at, agent, Stands::Named)}<span class="fades">{name}</span></button>
    )
}

type Tells<'a> = (Vec<(ThingId, &'a str, &'a str)>, Vec<nova_desk::Asking<'a>>);

/// Whom these words of Nova tell of without a name, and who of all of them waits for the person.
fn unnamed(nova: &Nova, thing: ThingId, id: RowId) -> Tells<'_> {
    let Some(row) = nova.desk.row_ids(thing).position(|it| it.0 == id) else { return (vec![], vec![]) };
    let all = nova.desk.unnamed(thing, row).into_iter().map(|(it, name)| (it, name, nova.desk.provider(it)));
    (all.collect(), nova.desk.asking(thing, row))
}

/// What became of a line of a change.
fn part(line: &str) -> &'static str {
    match line.as_bytes().first() {
        Some(b'+') => "gave-more",
        Some(b'-') => "gave-less",
        Some(b'@') => "gave-where",
        _ => "gave-same",
    }
}

/// "+9 -3", each in its colour.
pub fn lines(doc: &mut Document, at: NodeId, added: u32, removed: u32) -> NodeId {
    let says = words::lines(added, removed);
    let parts: Vec<_> = says.split(' ').map(|part| (part.starts_with('-'), part.to_owned())).collect();
    ui!(retain doc, at =>
        <span class="lines digits">
            for (gone, part) in parts, key = gone { <span class:cut={gone}>{|doc: &mut Document, at| crate::count::draw(doc, at, &part.replace('-', "\u{2212}"))}</span> }
        </span>
    )
}

/// Lines in the file of a drawing say nothing to a person.
fn changed_lines(it: &File) -> String {
    if plugs::of(&it.path).is_some() { String::new() } else { words::lines(it.added, it.removed) }
}

/// So many letters of names of files stand in one line, and so many where the talk is as wide as it gets.
const ACROSS: usize = 50;
const WIDE: usize = 92;
/// More of them in one line nobody reads.
const MOST: usize = 6;

/// What a turn changed, under it: its files with their lines, those in which most changed first. A press shows the changes.
/// `made`: those that stand as what was made right above. They only count here, unless there are no others.
fn files(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    thing: ThingId,
    item: ItemId,
    all: &[File],
    made: &[String],
) -> NodeId {
    let one = if let [one] = all { Some(one.path.clone()) } else { None };
    let names: Vec<_> = all.iter().map(|it| it.path.as_str()).collect();
    let count = all.len();
    let is_made = |it: &&File| made.iter().any(|made| std::path::Path::new(made).ends_with(&it.path));
    let mut all: Vec<_> = all.iter().filter(|it| all.iter().all(|it| is_made(&it)) || !is_made(it)).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.added + it.removed));
    let fits = |room: usize| {
        let mut letters = 0;
        let fits = all.iter().take(MOST).take_while(|it| {
            letters += nova.desk.file_called(&it.path).chars().count() + changed_lines(it).len() + 3;
            letters <= room
        });
        fits.count().max(1)
    };
    let (few, some) = (fits(ACROSS), fits(WIDE));
    all.truncate(some);
    let more = |n: usize| format!("and {} more", count - n);
    // One hears the same whatever the line has room for.
    let mut heard = all.iter().map(|it| nova.desk.file_called(&it.path)).collect::<Vec<_>>().join(", ");
    if some < count {
        heard += &format!(" {}", more(some));
    }
    let heard = format!("{} changed: {heard}", words::many(count, "file", "files"));
    ui!(retain doc, node =>
        <button class="changed" aria-label={heard} title={names.join("\n")} on:click={press(move |n| changes::open(n, thing, item, one.as_deref()))}>
            for (i, it) in all.into_iter().enumerate(), key = it.path.clone() { <span class="one-file" data-tab-file={it.path.clone()} class:if-wide={i >= few}><span class="fades">{nova.desk.file_called(&it.path)}</span>if plugs::of(&it.path).is_none() { {|doc: &mut Document, at| lines(doc, at, it.added, it.removed)} }</span> }
            if few < some { <span class="more-files if-narrow">{more(few)}</span> }
            if some < count { <span class="more-files" class:if-wide={few < some}>{more(some)}</span> }
        </button>
    )
}

/// The agent's own list. While it is worked by, the line above the box says it instead, and at the side of the talk the plan does.
fn steps(doc: &mut Document, node: NodeId, plan: &Plan, count: &str, [above, beside]: [bool; 2]) -> NodeId {
    let all = plan.phases.iter().flat_map(|p| &p.steps);
    ui!(retain doc, node =>
        <div class="card" class:away={above} class:at-side={beside} role="group" aria-label={words::OWN_LIST}>
            <p class="card-name">{words::OWN_LIST}<span class="digits">{count}</span></p>
            for (i, step) in all.enumerate(), key = i {
                <p class="todo" class:done={step.state == StepState::Done} class:now={step.state == StepState::Now}>
                    // While it works this list stands over the box, with the light at its step. Here nobody is at one.
                    <span class="sign">if step.state == StepState::Done { <i:check/> } else { {|doc: &mut Document, at| crate::signs::nobody(doc, at)} }</span>
                    <span>{&step.text}</span>
                </p>
            }
        </div>
    )
}

/// What was asked and what the person said, in one quiet line where it was asked.
fn answered(doc: &mut Document, node: NodeId, it: &Question) -> NodeId {
    ui!(retain doc, node =>
        <p class="answered">
            if it.answer.is_some() || it.yours.is_some() { <i:check/> }
            <span>{it.text}" " if let Some(wants) = &it.wants { <code>{&wants.thing}</code> }<b>{it.says()}</b>if let Some(note) = &it.note { <span class="answer-waits">{note}</span> }</span>
        </p>
    )
}

/// What Nova does now, in its own talk, where its next bubble will stand. No words: it types, as anybody would. Nothing
/// once it speaks.
pub fn now(nova: &Nova, thing: ThingId) -> Option<String> {
    let (_, says) = nova.desk.at_work(thing).filter(|_| nova.desk.nova() == Some(thing))?;
    let last = nova.desk.rows(thing).checked_sub(1).and_then(|last| nova.desk.row(thing, last));
    let speaks = last.is_some_and(|it| matches!(it.is, Is::Words { text, live: true } if !text.trim().is_empty()));
    (!speaks).then(|| if says == words::WRITES || words::says_nothing(&says) { String::new() } else { says })
}

/// What stands behind the last row: what Nova does now, that it does not stop, or why there is nothing to see.
pub fn end(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) {
    let around = nova.desk.around(thing);
    let trouble = around.trouble.filter(|_| nova.desk.rows(thing) == 0);
    let gone = nova.desk.absent_from(thing).filter(|it| !it.engine && !around.loaded && trouble.is_some());
    let left = nova.desk.stops_in(thing);
    if let Some(left) = left.filter(|left| *left > 0) {
        doc.debounce(at, left as f64 + 20.0, move |doc| {
            hand(doc, move |n| n.changed(nova_desk::Show::Box(thing)));
        });
    }
    let now = now(nova, thing);
    // Until then nobody works, and that can be so for hours.
    let plan = nova.desk.waits_for_plan(thing);
    // It stands in the Inbox, and here too: who reads what went wrong wants to go on from there.
    let helps = nova.desk.needs().iter().copied().find(|it| {
        let Need::Decision(id) = it else { return false };
        nova.desk.decision(*id).is_some_and(|it| it.source == "trouble" && it.is_about(thing))
    });
    // The list can know of it before the end of the turn is here. Said at once it would go down under the pointer.
    let early = nova.desk.lacks_end(thing);
    let helps = helps.filter(|_| !early);
    let ways = helps.and_then(|it| nova.desk.card(it, None)).map_or_else(Vec::new, |it| it.answers);
    // The message itself has that button, whatever this card calls it.
    let said = |i| match nova.desk.row(thing, i)?.is {
        Is::Said(it) => Some(it.again),
        _ => None,
    };
    let has_it = !ways.is_empty() && (0..nova.desk.rows(thing)).rev().find_map(said) == Some(true);
    let same = |it: &nova_desk::Button| {
        it.words == words::of_choice(words::SEND_IT_AGAIN) || has_it && nova.desk.sends_again(it)
    };
    let ways: Vec<_> = ways.into_iter().filter(|it| !same(it)).collect();
    // It goes on by itself at that hour. Another agent or account could still go on at once.
    let later = if helps.is_none() && !early { nova.desk.goes_on_then(thing) } else { None };
    let past = (helps.is_some() || later.is_some()).then(|| control::accounts::Past::of(nova, thing)).flatten();
    // What signs in is typed at this computer.
    let no_plan = nova.desk.no_plan_at(thing).filter(|it| nova_desk::connected::here(&nova.desk) == Some(it.0));
    ui!(retain doc, at =>
        <div>
        {|doc: &mut Document, at| reach::first(doc, at, nova, thing)}
        if nova.desk.nova() == Some(thing) { {|doc: &mut Document, at| activity::draw(doc, at, now.clone(), plan)} }
        if left.is_some_and(|left| left <= 0) {
            <div class="talk-row"><p class="slow" role="status">
                <span>{words::SLOW_STOP}</span>
                <button class="act bare" on:click={press(move |n| n.act(|d| d.end_now(thing)))}>{words::END_NOW}</button>
            </p></div>
        }
        if let Some(it) = gone { <div class="talk-row"><p class="ended talk-later">{words::shows_when(&it.nick)}</p></div> }
        else if let Some(why) = trouble { <div class="talk-row">{|doc: &mut Document, at| ended(doc, at, &why)}</div> }
        if !ways.is_empty() || later.is_some() { <div class="talk-row goes-on" class:after-told={ends_told(nova, thing)}>
            if let Some((id, says)) = later {
                <span class="goes-on-says" role="status">{says}</span>
                <button id="goes-not" class="act" on:click={press(move |n| n.act_then_type(|d| d.undo(id)))}>{words::DO_NOT}</button>
            }
            if let Some((at, agent)) = no_plan { <button id={format!("another-account-{thing}")} class="act" on:click={{
                let agent = agent.clone();
                press(move |n| control::accounts::another(n, at, agent.clone(), thing, format!("another-account-{thing}")))
            }}>{control::accounts::says_another(nova, at, &agent)}</button> }
            for way in &ways, key = way.words.clone() { <button class="act" on:click={{
                let does = way.does.clone();
                press(move |n| control::inbox::pressed(n, &does))
            }}>{&way.words}</button> }
            if let Some(past) = past { {|doc: &mut Document, at| past.draw(doc, at, thing, "act", crate::float::Under::Below)} }
        </div> }
        if !nova.desk.thing(thing).is_some_and(|it| it.inside) {
            {|doc: &mut Document, at| super::waits::draw(doc, at, nova, thing)}
        }
        </div>
    );
}

#[cfg(test)]
mod tests {
    use stencil_ui::{Document, Tag};

    thread_local! { pub(super) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    #[test]
    fn a_word_only_formats_the_open_thought() {
        let mut doc = Document::new();
        let body = doc.body();
        let mut text = String::from("First.\n\n| Name | Total |\n|---|---|\n| Test | 21 |\n\n");
        super::say(&mut doc, body, &text, Some(""));
        for i in 0..80 {
            text += &format!("Paragraph {i}.\n\n");
            super::say(&mut doc, body, &text, Some(""));
        }
        text += "Still";
        let at = super::say(&mut doc, body, &text, Some(""));
        READ.set(0);
        text += " here";
        super::say(&mut doc, body, &text, Some(""));
        assert_eq!(READ.get(), "Still here".len());
        assert!(doc.text_content(at).ends_with("Still here"));
        // An older part can change at the same length, even a table whose numbers were aligned.
        text = text.replace("First", "Other").replace("21 |", "34 |");
        for waits in [Some(""), None] {
            super::say(&mut doc, body, &text, waits);
            let all = doc.text_content(at);
            let table = doc.query_all_in(at, ".tbl").unwrap()[0];
            assert!(all.starts_with("Other.") && doc.text_content(table).contains("34") && all.ends_with("Still here"));
        }
    }

    #[test]
    fn a_plain_word_keeps_the_line_and_a_change_replaces_it() {
        let mut doc = Document::new();
        stencil_kit::add_sheets(&mut doc, stencil_markdown_view::SHEETS);
        let (body, node) = (doc.body(), doc.create(Tag::Div));
        doc.append(body, node);
        let at = super::say(&mut doc, node, "One", Some(""));
        let line = doc.query_all_in(at, "p").unwrap()[0];
        for text in ["One more", "One more word"] {
            super::say(&mut doc, node, text, Some(""));
            assert_eq!(doc.query_all_in(at, "p").unwrap(), [line]);
            assert_eq!(doc.text_content(line), text);
        }
        super::say(&mut doc, node, "One", Some(""));
        assert_eq!(doc.text_content(at), "One");
        super::say(&mut doc, node, "One more", Some(""));
        super::say(&mut doc, node, "One more **word**", Some(""));
        assert_eq!(doc.text_content(at), "One more word");
        assert_eq!(doc.query_all_in(at, "strong").unwrap().len(), 1);
        super::say(&mut doc, node, "Maximize pane", None);
        assert_eq!(doc.text_content(at), "Maximize pane");
    }

    #[test]
    fn a_plain_word_keeps_its_line_in_a_list_and_behind_a_mark() {
        let mut doc = Document::new();
        let body = doc.body();
        for (start, line) in [("- One\n- Two **is** here", ".li-t"), ("One `is` here", "p"), ("> One is here", "p")] {
            let mut view = super::view().mount(&mut doc, body);
            super::show(&mut doc, &mut view, start, Some(""));
            let last = |doc: &Document| *doc.query_all_in(view.root, line).unwrap().last().unwrap();
            let (was, says) = (last(&doc), doc.text_content(last(&doc)));
            let root = view.root;
            super::show(&mut doc, &mut view, &format!("{start} and there"), Some(""));
            let now = *doc.query_all_in(root, line).unwrap().last().unwrap();
            assert_eq!((now, doc.text_content(now)), (was, format!("{says} and there")), "{start}");
        }
    }

    #[test]
    fn a_sentence_after_a_heading_keeps_its_paragraph() {
        let mut doc = Document::new();
        let body = doc.body();
        let mut view = super::view().mount(&mut doc, body);
        let start = "# A list\n\nIt's here. Now";
        super::show(&mut doc, &mut view, start, Some(""));
        let line = view.sections().last().unwrap().1;
        let full = format!("{start} what? That's it.");
        super::show(&mut doc, &mut view, &full, Some(""));
        assert_eq!(view.sections().last().unwrap().1, line);
        assert_eq!(doc.text_content(line), "It's here. Now what? That's it.");
        super::show(&mut doc, &mut view, &full, None);
        assert_eq!(view.source(), full);
    }

    #[test]
    fn five_hundred_streams_end_as_the_same_tree_as_one_read() {
        fn tree(doc: &Document, node: stencil_ui::NodeId) -> String {
            let it = doc.node(node);
            if it.is_text() {
                return format!("{:?}", doc.text_content(node));
            }
            let inside: String = doc.children(node).iter().map(|id| tree(doc, *id)).collect();
            format!("({:?} {:?} {:?} {inside})", it.tag(), doc.attr(node, "class"), doc.attr(node, "href"))
        }
        let mut seed = 78313_u32;
        let mut pick = |n| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n
        };
        let marks: Vec<_> =
            (b'!'..=b'~').filter(u8::is_ascii_punctuation).map(char::from).chain(['\n', '–', '’', 'é', '茶']).collect();
        let mut doc = Document::new();
        let body = doc.body();
        for i in 0..500 {
            let mut text = String::from("# Prices\n\nIt's here. More words");
            text.push(marks[i % marks.len()]);
            for _ in 0..6 {
                text.push_str(
                    [
                        " 1. Two",
                        " text",
                        "\n\nNext",
                        " **tea**",
                        " `fee`",
                        " [a](b)",
                        " yes?",
                        "\n- One",
                        "\n1. It is",
                        "\n> So",
                    ][pick(10)],
                );
                text.push(marks[pick(marks.len())]);
            }
            let mut streamed = super::view().mount(&mut doc, body);
            let mut once = super::view().mount(&mut doc, body);
            let mut end = 0;
            while end < text.len() {
                end = text.ceil_char_boundary((end + 1 + pick(13)).min(text.len()));
                super::show(&mut doc, &mut streamed, &text[..end], Some(&text));
                let mut now = super::view().mount(&mut doc, body);
                super::show(&mut doc, &mut now, &text[..end], Some(&text));
                assert_eq!(doc.text_content(streamed.root), doc.text_content(now.root), "{i}: {:?}", &text[..end]);
                doc.remove(now.root);
            }
            super::show(&mut doc, &mut streamed, &text, None);
            super::show(&mut doc, &mut once, &text, None);
            assert_eq!(tree(&doc, streamed.root), tree(&doc, once.root), "{i}: {text:?}");
            doc.remove(streamed.root);
            doc.remove(once.root);
        }
    }

    /// However many letters come at once.
    #[test]
    fn thoughts_stand_in_their_order_whenever_they_come() {
        let text = "One is here.\n\nTwo is here.\n\nThree is here.";
        for first in 1..text.len() {
            let mut doc = Document::new();
            stencil_kit::add_sheets(&mut doc, stencil_markdown_view::SHEETS);
            let body = doc.body();
            let node = doc.create(Tag::Div);
            doc.append(body, node);
            for end in [first, text.len()] {
                let at = super::say(&mut doc, node, &text[..end], Some(""));
                let says = doc.text_content(at);
                let places: Vec<_> = ["One", "Two", "Three"].iter().filter_map(|it| says.find(it)).collect();
                assert!(places.is_sorted(), "{first} letters first: {says}");
            }
        }
    }

    /// Under the last thought stands where a link of the first one leads.
    #[test]
    fn what_is_explained_at_the_end_is_known_at_the_beginning() {
        let mut doc = Document::new();
        stencil_kit::add_sheets(&mut doc, stencil_markdown_view::SHEETS);
        let (body, node) = (doc.body(), doc.create(Tag::Div));
        doc.append(body, node);
        let text = "See [the page][1].\n\nMore.\n\n[1]: https://example.com";
        for end in [22, 27, text.len()] {
            super::say(&mut doc, node, &text[..end], Some(""));
        }
        super::say(&mut doc, node, text, None);
        assert_eq!(doc.query_all(".answer a").unwrap().len(), 1);
    }
}
