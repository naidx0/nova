//! Copied from window/src/talk/rows.rs (functions as they are, without diagrams, links and pictures).
#![allow(clippy::all, dead_code, unused)]
use std::{borrow::Cow, hint::black_box, time::Instant};
use nova_desk::words;
use stencil_markdown::{Options, Schemes};
use stencil_markdown_view::{MarkdownHandle, MarkdownView};
use stencil_ui::{Document, NodeId, Tag, ui};
mod shown {
    use super::*;
    pub fn tables(_: &mut Document, _: NodeId) {}
    const FENCE: &str = "chart";

pub fn charts(text: &str) -> Cow<'_, str> {
    const HEAD: &str = "```mermaid\n";
    let mut out = String::new();
    let mut from = 0;
    for (at, _) in text.match_indices(HEAD).filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n')) {
        let inside = &text[at + HEAD.len()..];
        if inside.starts_with("xychart") || inside.starts_with("pie") {
            out += &text[from..at];
            out += "```";
            out += FENCE;
            from = at + HEAD.len() - 1;
        }
    }
    if from == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[from..]) }
}
}

#[derive(Default)]
struct Words(Vec<Thought>, usize, Vec<(usize, f64)>);
type Thought = (usize, String, MarkdownHandle, Option<Box<str>>);
const FADES: f64 = 180.0;
const PART: usize = 64;
const AMPLE: usize = 11;
const ROOM: f32 = 600.0;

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
        !["mermaid", "canvas", "excalidraw"].iter().any(|lang| head[3..].trim().eq_ignore_ascii_case(lang))
    })?;
    let mut ends = text[from..].trim_end().match_indices('\n');
    let whole = ends.clone().count() / PART * PART;
    Some((from + ends.nth(whole.checked_sub(1)?)?.0 + 1, head))
}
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
fn show(doc: &mut Document, view: &mut MarkdownHandle, text: &str, coming: Option<&str>) {
    view.set_streaming(coming.is_some());
    let shown = words::numbers(text);
    let shown = shown::charts(&shown);
    // Plain words go on in their line, whatever stands before them, until Markdown could change them. Bound the extra spans on
    // long lines. When it was read, and how far what one sees goes.
    struct Open(f64, usize);
    if let Some((range, node)) = view.sections().last()
        && let Some(delta) = shown.strip_prefix(view.source())
        && let Some(Open(read, seen)) = doc.state::<Open>(*node).map(|it| Open(it.0, it.1))
    {
        let plain = |c: char| c.is_alphanumeric() || " ,.!?'’\"–—-".contains(c);
        let all = shown.trim_end();
        if coming.is_some()
            && doc.now - read < FADES
            && delta.len() <= 128
            && !delta.contains('\n')
            && !view.source().ends_with('\n')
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
        if delta.is_empty() && seen > view.source().trim_end().len() {
            view.set_source(doc, &shown);
            return sets(doc, view, 0, coming);
        }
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
fn options(breaks: bool) -> Options {
    Options { breaks, schemes: Schemes::new(["nova"]), ..Options::default() }
}
pub fn view() -> MarkdownView {
    MarkdownView::default()
        .options(options(false))
        .on_copy(|doc, text| doc.copy(text.into()))
        .sources(true)
}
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
pub fn sets(doc: &mut Document, view: &MarkdownHandle, from: usize, coming: Option<&str>) {
    struct Tracks(Vec<[usize; 2]>);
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
                Some(Tag::A | Tag::Code | Tag::Span) => {},
                _ => { let _: &mut Vec<NodeId> = &mut figures; figures.push(at) }
            }
        }
    }
    // A table as the browser lays it out moves with every word in it. Each column gets of the room what its longest cell has of
    // all of them, and never less than its longest word or a few short ones: before that the table goes sideways.
    let all = if tables.is_empty() { vec![] } else { words::columns(text) };
    for (table, columns) in tables.iter().zip(&all).filter(|_| tables.len() <= all.len()) {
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
        doc.observe_size(*table, move |doc, table, room| doc.toggle_class(table, "broad", least > room.w + 0.5));
        doc.style(*table).var("--columns", &tracks).var("--needs", &format!("calc({all}em + {gaps}px)"));
    }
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
pub fn write(doc: &mut Document, node: NodeId, text: &str, waits: Option<&str>, heads: bool) -> NodeId {
    let (text, live) = (words::drives(text), waits.is_some());
    let at = ui!(retain doc, node => <div class="answer" class:live={live}></div>);
    let text = &*text;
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
    let last = &*last;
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
    let new = text.len().saturating_sub(std::mem::replace(&mut words.1, text.len()));
    words.2.retain(|it| doc.now - it.1 < FADES);
    // Many at once are what was there before, or what comes late.
    if live && (1..200).contains(&new) && !doc.reduced_motion {
        words.2.push((new, doc.now));
        fades(doc, at, &mut words.2.clone());
    }
    doc.set_state(at, words);
    at
}

const PLAIN: &str = "The upload stops because the page reloads while the file is on its way, and nobody sees why. ";
fn many(n: usize, one: impl Fn(usize) -> String) -> String { (0..n).map(one).collect() }
fn mid(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:7.0} mean {:6.0} (max {:.0})", all[all.len() / 2], all.iter().sum::<f64>() / all.len() as f64, all[all.len() - 1])
}
fn main() {
    let list = |i: usize| format!("- **Upload {i}**: the page `src/upload-{i}.tsx` reloads while the file is on its way\n");
    let told = |i: usize| format!("{}. The page reloads while the file is on its way, and nobody sees why it does so\n", i + 1);
    let table = |i: usize| format!("| src/upload-{i}.tsx | {i} | Reads the file again when it is gone |\n");
    let code = |i: usize| format!("    let it_{i} = self.one({i}); // reads the file again\n");
    let part = |i: usize| format!("Part {i}. {PLAIN}{PLAIN}\n\n");
    let nested = |i: usize| format!("{}- One of these is `upload-{i}`\n", if i % 5 == 0 { "" } else { "  " });
    const HEAD: &str = "| File | Lines | What it does |\n|---|---|---|\n";
    let kinds: [(&str, &str, &dyn Fn(usize) -> String); 7] = [
        ("paragraphs", "", &part), ("list, marks", "", &list), ("list, plain", "", &told), ("table", HEAD, &table),
        ("code", "```rust\n", &code), ("nested list", "", &nested), ("one paragraph", "", &|_| PLAIN.into()),
    ];
    println!("a piece of 10 letters every 33 ms, us for: write (words, Markdown, nodes) | update (style, layout)");
    for (name, head, one) in kinds {
        for n in [5_usize, 20, 50, 200, 1000] {
            let start = format!("{head}{}", many(n, one));
            let more = many(200, |i| one(n + i));
            let mut doc = Document::new();
            stencil_kit::add_sheets(&mut doc, &[stencil_kit::sheets::BASE]);
            stencil_kit::add_sheets(&mut doc, stencil_kit::SHEETS);
            stencil_kit::add_sheets(&mut doc, stencil_markdown_view::SHEETS);
            doc.set_viewport(760.0, 900.0, 2.0);
            let body = doc.body();
            let node = doc.create(Tag::Div);
            doc.append(body, node);
            let mut text = start.clone();
            let mut now = 1000.0;
            write(&mut doc, node, &text, Some(""), true);
            doc.update(now);
            let (mut writes, mut lays) = (vec![], vec![]);
            for i in 0..60 {
                now += 33.0;
                doc.now = now;
                text.push_str(&more[i * 10..i * 10 + 10]);
                let began = Instant::now();
                write(&mut doc, node, &text, Some(&more[i * 10 + 10..i * 10 + 40]), true);
                writes.push(began.elapsed().as_secs_f64() * 1e6);
                let began = Instant::now();
                doc.update(now);
                black_box(doc.rect(node));
                lays.push(began.elapsed().as_secs_f64() * 1e6);
            }
            println!("{name:14} {n:5} parts {:7} bytes | {} | {}", start.len(), mid(writes), mid(lays));
        }
    }
}
