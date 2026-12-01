//! Message text as Markdown: CommonMark with tables, strikethrough and task lists (pulldown-cmark) folded into the
//! kit's block model (`nova_kit::markdown`), which draws it. A line break inside a paragraph stays a line break, as
//! chat apps show it. Parsed documents are kept by their text, so a redraw does not parse again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use nova_kit::markdown::{Block, Doc, Run, Style};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

enum Container {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    List { start: Option<u64>, items: Vec<Vec<Block>> },
    Item(Vec<Block>),
    Table { head: Vec<Vec<Run>>, rows: Vec<Vec<Vec<Run>>>, row: Vec<Vec<Run>> },
}

#[derive(Default)]
struct Inline {
    strong: u32,
    emphasis: u32,
    strike: u32,
    links: Vec<String>,
}

impl Inline {
    fn style(&self) -> Style {
        Style {
            strong: self.strong > 0,
            emphasis: self.emphasis > 0,
            strike: self.strike > 0,
            code: false,
            link: self.links.last().map(|l| l.clone().into()),
            color: None,
            file: None,
        }
    }
}

struct Folder {
    stack: Vec<Container>,
    runs: Vec<Run>,
    inline: Inline,
    /// Inside a paragraph, heading or table cell: its runs end with it.
    leaf: bool,
    heading: Option<u8>,
    code: Option<(Option<String>, String)>,
}

impl Folder {
    fn text(&mut self, s: &str, code: bool) {
        if let Some((_, c)) = self.code.as_mut() {
            c.push_str(s);
            return;
        }
        let style = Style { code, ..self.inline.style() };
        match self.runs.last_mut() {
            Some(r) if r.style == style && !code => r.text.push_str(s),
            _ => self.runs.push(Run { text: s.to_string(), style }),
        }
    }

    fn push(&mut self, b: Block) {
        match self.stack.last_mut() {
            Some(Container::Root(v) | Container::Quote(v) | Container::Item(v)) => v.push(b),
            Some(Container::List { items, .. }) => match items.last_mut() {
                Some(i) => i.push(b),
                None => items.push(vec![b]),
            },
            Some(Container::Table { .. }) | None => {}
        }
    }

    /// Text outside a paragraph (a tight list item's) becomes one when a block starts or its container ends.
    fn loose(&mut self) {
        if self.leaf || self.runs.is_empty() {
            return;
        }
        let runs = trim(std::mem::take(&mut self.runs));
        if !runs.is_empty() {
            self.push(Block::Paragraph(runs));
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Emphasis => self.inline.emphasis += 1,
            Tag::Strong => self.inline.strong += 1,
            Tag::Strikethrough => self.inline.strike += 1,
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => self.inline.links.push(dest_url.to_string()),
            Tag::Superscript | Tag::Subscript => {}
            Tag::Paragraph | Tag::HtmlBlock => {
                self.loose();
                self.leaf = true;
            }
            Tag::Heading { level, .. } => {
                self.loose();
                self.leaf = true;
                self.heading = Some(level as u8);
            }
            Tag::CodeBlock(kind) => {
                self.loose();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) if !l.trim().is_empty() => Some(l.trim().to_string()),
                    _ => None,
                };
                self.code = Some((lang, String::new()));
            }
            Tag::BlockQuote(_) => {
                self.loose();
                self.stack.push(Container::Quote(Vec::new()));
            }
            Tag::List(start) => {
                self.loose();
                self.stack.push(Container::List { start, items: Vec::new() });
            }
            Tag::Item => {
                self.loose();
                self.stack.push(Container::Item(Vec::new()));
            }
            Tag::Table(_) => {
                self.loose();
                self.stack.push(Container::Table { head: Vec::new(), rows: Vec::new(), row: Vec::new() });
            }
            Tag::TableHead | Tag::TableRow => {}
            Tag::TableCell => self.leaf = true,
            _ => self.loose(),
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.inline.emphasis = self.inline.emphasis.saturating_sub(1),
            TagEnd::Strong => self.inline.strong = self.inline.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.inline.strike = self.inline.strike.saturating_sub(1),
            TagEnd::Link | TagEnd::Image => {
                self.inline.links.pop();
            }
            TagEnd::Superscript | TagEnd::Subscript => {}
            TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::Heading(_) => {
                self.leaf = false;
                let runs = trim(std::mem::take(&mut self.runs));
                match self.heading.take() {
                    Some(level) if !runs.is_empty() => self.push(Block::Heading(level, runs)),
                    _ if !runs.is_empty() => self.push(Block::Paragraph(runs)),
                    _ => {}
                }
            }
            TagEnd::CodeBlock => {
                if let Some((lang, text)) = self.code.take() {
                    self.push(Block::Code { lang: lang.map(Into::into), text });
                }
            }
            TagEnd::BlockQuote(_) => {
                self.loose();
                if let Some(Container::Quote(b)) = self.stack.pop() {
                    self.push(Block::Quote(b));
                }
            }
            TagEnd::List(_) => {
                self.loose();
                if let Some(Container::List { start, items }) = self.stack.pop() {
                    self.push(Block::List { start, items });
                }
            }
            TagEnd::Item => {
                self.loose();
                if let Some(Container::Item(b)) = self.stack.pop() {
                    if let Some(Container::List { items, .. }) = self.stack.last_mut() {
                        items.push(b);
                    }
                }
            }
            TagEnd::TableCell => {
                self.leaf = false;
                let runs = trim(std::mem::take(&mut self.runs));
                if let Some(Container::Table { row, .. }) = self.stack.last_mut() {
                    row.push(runs);
                }
            }
            TagEnd::TableHead => {
                if let Some(Container::Table { head, row, .. }) = self.stack.last_mut() {
                    *head = std::mem::take(row);
                }
            }
            TagEnd::TableRow => {
                if let Some(Container::Table { rows, row, .. }) = self.stack.last_mut() {
                    rows.push(std::mem::take(row));
                }
            }
            TagEnd::Table => {
                if let Some(Container::Table { head, rows, .. }) = self.stack.pop() {
                    self.push(Block::Table { head, rows });
                }
            }
            _ => self.loose(),
        }
    }
}

/// Drops the line breaks and spaces a paragraph starts or ends with.
fn trim(mut runs: Vec<Run>) -> Vec<Run> {
    while runs.last().is_some_and(|r| !r.style.code && r.text.trim_end().is_empty()) {
        runs.pop();
    }
    if let Some(r) = runs.last_mut().filter(|r| !r.style.code) {
        r.text.truncate(r.text.trim_end().len());
    }
    while runs.first().is_some_and(|r| !r.style.code && r.text.trim_start().is_empty()) {
        runs.remove(0);
    }
    if let Some(r) = runs.first_mut().filter(|r| !r.style.code) {
        r.text = r.text.trim_start().to_string();
    }
    runs
}

/// Max's walk, Nov 27 17:39 (16.png, "**Memor"): a reply still streaming leaves its last block's `**`, `~~` or backtick
/// open. It is closed where the text ends, so the marker never draws and the words take its style; a lone backtick that
/// ends the text is dropped (21.png, "run it.`").
fn close_open(text: &str) -> std::borrow::Cow<'_, str> {
    if text.matches("```").count() % 2 == 1 {
        return text.into();
    }
    let body = text.trim_end();
    let para = body.rfind("\n\n").map_or(0, |i| i + 2);
    let block_start = |l: &str| {
        let l = l.trim_start();
        l.starts_with(['-', '*', '+', '#', '>']) || l.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let mut start = para;
    let mut at = para;
    for line in body[para..].split_inclusive('\n') {
        if block_start(line) {
            start = at;
        }
        at += line.len();
    }
    let tail = &body[start..];
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut i = 0;
    while i < tail.len() {
        let rest = &tail[i..];
        let in_code = open.last().is_some_and(|o| o.0 == "`");
        let mark = if rest.starts_with('`') {
            "`"
        } else if in_code {
            ""
        } else if rest.starts_with("**") {
            "**"
        } else if rest.starts_with("~~") {
            "~~"
        } else {
            ""
        };
        if mark.is_empty() {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        match open.iter().rposition(|o| o.0 == mark) {
            Some(k) => {
                open.remove(k);
            }
            None => open.push((mark, start + i)),
        }
        i += mark.len();
    }
    if open.is_empty() {
        return text.into();
    }
    let mut out = body.to_string();
    if let Some(&("`", at)) = open.last() {
        if at + 1 == body.len() {
            out.truncate(at);
            open.pop();
        }
    }
    for (mark, _) in open.iter().rev() {
        out.push_str(mark);
    }
    out.into()
}

/// Markdown text to the kit's blocks.
pub fn parse(text: &str) -> Doc {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut f = Folder { stack: vec![Container::Root(Vec::new())], runs: Vec::new(), inline: Inline::default(), leaf: false, heading: None, code: None };
    let text = close_open(text);
    for ev in Parser::new_ext(&text, opts) {
        match ev {
            Event::Start(tag) => f.start(tag),
            Event::End(tag) => f.end(tag),
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => f.text(&t, false),
            Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => f.text(&t, true),
            Event::SoftBreak | Event::HardBreak => f.text("\n", false),
            Event::FootnoteReference(l) => f.text(&format!("[{l}]"), false),
            Event::TaskListMarker(done) => f.text(if done { "\u{2611} " } else { "\u{2610} " }, false),
            Event::Rule => {
                f.loose();
                f.push(Block::Rule);
            }
        }
    }
    f.loose();
    while f.stack.len() > 1 {
        // Unclosed containers (a stream cut mid-list) fold into their parents.
        f.end(match f.stack.last() {
            Some(Container::Quote(_)) => TagEnd::BlockQuote(None),
            Some(Container::List { .. }) => TagEnd::List(false),
            Some(Container::Item(_)) => TagEnd::Item,
            _ => TagEnd::Table,
        });
    }
    match f.stack.pop() {
        Some(Container::Root(b)) => Doc(b),
        _ => Doc::default(),
    }
}

#[derive(Default)]
struct DocCache {
    hot: HashMap<u64, Rc<Doc>>,
    prev: HashMap<u64, Rc<Doc>>,
}

thread_local! {
    static CACHE: RefCell<DocCache> = RefCell::new(DocCache::default());
}

/// [`parse`], kept by the text: each message parses once, not on every frame.
/// Two generations keep hot historical messages warm while a streaming reply inserts many intermediate prefixes.
pub fn doc(text: &str) -> Rc<Doc> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    let key = h.finish();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(d) = c.hot.get(&key) {
            return d.clone();
        }
        if let Some(d) = c.prev.remove(&key) {
            if c.hot.len() >= 512 {
                c.prev = std::mem::take(&mut c.hot);
            }
            c.hot.insert(key, d.clone());
            return d;
        }
        if c.hot.len() >= 512 {
            c.prev = std::mem::take(&mut c.hot);
        }
        let d = Rc::new(parse(text));
        c.hot.insert(key, d.clone());
        d
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs_of(b: &Block) -> &[Run] {
        match b {
            Block::Paragraph(r) | Block::Heading(_, r) => r,
            other => panic!("not prose: {other:?}"),
        }
    }

    #[test]
    fn inline_styles_and_links_become_runs() {
        let d = parse("Plain **bold** and *italic*, `code`, ~~gone~~ and [the site](https://example.com).");
        let r = runs_of(&d.0[0]);
        let find = |t: &str| r.iter().find(|x| x.text == t).unwrap_or_else(|| panic!("{t} in {r:?}"));
        assert!(find("bold").style.strong);
        assert!(find("italic").style.emphasis);
        assert!(find("code").style.code);
        assert!(find("gone").style.strike);
        assert_eq!(find("the site").style.link.as_deref(), Some("https://example.com"));
        assert!(!d.text().contains("**") && !d.text().contains('`') && !d.text().contains("]("));
    }

    #[test]
    fn plain_text_is_one_paragraph_and_line_breaks_stay() {
        let d = parse("On it. Composer 2 builds, Scout watches the staging site.");
        assert_eq!(d.single_paragraph().map(|r| r.len()), Some(1));
        let d = parse("First line\nsecond line");
        assert_eq!(runs_of(&d.0[0])[0].text, "First line\nsecond line");
    }

    #[test]
    fn blocks_nest_as_written() {
        let src = "# Title\n\nIntro.\n\n- **Stopped:** one\n  - nested `x`\n- two\n\n3. three\n4. four\n\n> quoted\n\n```rust\nfn main() {}\n```\n\n---\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let d = parse(src);
        let kinds: Vec<&str> = d
            .0
            .iter()
            .map(|b| match b {
                Block::Heading(..) => "h",
                Block::Paragraph(_) => "p",
                Block::List { start: None, .. } => "ul",
                Block::List { start: Some(_), .. } => "ol",
                Block::Quote(_) => "q",
                Block::Code { .. } => "code",
                Block::Rule => "hr",
                Block::Table { .. } => "table",
            })
            .collect();
        assert_eq!(kinds, ["h", "p", "ul", "ol", "q", "code", "hr", "table"]);
        let Block::List { items, .. } = &d.0[2] else { unreachable!() };
        assert_eq!(items.len(), 2);
        assert!(runs_of(&items[0][0])[0].style.strong, "the item's text: {:?}", items[0]);
        assert!(matches!(items[0][1], Block::List { start: None, .. }), "the nested list stays in its item: {:?}", items[0]);
        let Block::List { start, .. } = &d.0[3] else { unreachable!() };
        assert_eq!(*start, Some(3));
        let Block::Code { lang, text } = &d.0[5] else { unreachable!() };
        assert_eq!((lang.as_deref(), text.as_str()), (Some("rust"), "fn main() {}\n"));
        let Block::Table { head, rows } = &d.0[7] else { unreachable!() };
        assert_eq!((head.len(), rows.len(), rows[0][1][0].text.as_str()), (2, 1, "2"));
        assert!(!d.text().contains("**") && !d.text().contains("```") && !d.text().contains("# ") && !d.text().contains("|"));
    }

    #[gpui::test]
    fn a_formatted_reply_draws_every_element_and_its_link_opens(cx: &mut gpui::TestAppContext) {
        use crate::chat::data::{self, ChatSource, Item, Who};
        use crate::chat::view::ThreadView;
        use gpui::{point, px, Modifiers};
        use nova_kit::{ActiveTheme, Mark};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let mut model = data::Fixtures.thread("release-notes");
        model.items = vec![Item::message(Who::Pilot(Mark::Lead), "10:50", vec![data::t(data::MARKDOWN_SAMPLE)])];
        let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        for sel in ["md-heading", "md-list", "md-quote", "md-code", "md-table", "md-link"] {
            assert!(cx.debug_bounds(sel).is_some(), "{sel} is drawn");
        }
        let drawn = cx.update(|_, cx| crate::chat::items::message_doc(&[data::t(data::MARKDOWN_SAMPLE)], cx.theme()).text());
        for raw in ["**", "~~", "```", "](", "|---", "## ", "> "] {
            assert!(!drawn.contains(raw), "{raw:?} is drawn as text: {drawn}");
        }
        assert!(drawn.contains("signup form") && drawn.contains("npm run build") && drawn.contains("Signup"));
        // The link opens in the system browser.
        let b = cx.debug_bounds("md-link").expect("the link's paragraph");
        cx.simulate_click(point(b.left() + px(6.), b.top() + px(10.)), Modifiers::none());
        assert_eq!(cx.opened_url().as_deref(), Some("https://staging.example.com"));
    }

    /// Max's walk, Nov 27 17:39 (16.png: "sessions: **Memor" in a bubble): a marker the stream has not closed yet is
    /// never drawn; its words take the style it opens. A stray backtick that ends a reply is not drawn either (21.png).
    #[test]
    fn an_unclosed_marker_is_not_drawn() {
        let style_of = |src: &str, word: &str| {
            let d = parse(src);
            let runs: Vec<Run> = d.0.iter().flat_map(|b| match b {
                Block::Paragraph(r) => r.clone(),
                Block::List { items, .. } => items.iter().flatten().flat_map(|b| match b { Block::Paragraph(r) => r.clone(), _ => vec![] }).collect(),
                _ => vec![],
            }).collect();
            assert!(!d.text().contains("**") && !d.text().contains('`') && !d.text().contains("~~"), "{src:?} drew a marker: {:?}", d.text());
            runs.into_iter().find(|r| r.text.contains(word)).unwrap_or_else(|| panic!("{word} in {src:?}")).style
        };
        assert!(style_of("keep lessons across sessions: **Memor", "Memor").strong);
        assert!(style_of("Run `cargo te", "cargo te").code);
        assert!(style_of("It is ~~gon", "gon").strike);
        assert!(style_of("- **Stopped:** one\n- **Sto", "Sto").strong);
        assert!(!style_of("but I changed nothing in it, so I did not run it.`", "run it.").code);
        // Closed markers and plain prose stay as they were.
        assert!(style_of("a **bold** word", "bold").strong && !style_of("a **bold** word", "word").strong);
        assert!(!style_of("2 * 3 = 6", "2").strong);
    }

    #[test]
    fn a_stream_cut_mid_list_still_folds() {
        let d = parse("- one\n- tw");
        assert!(matches!(&d.0[..], [Block::List { items, .. }] if items.len() == 2));
        assert!(Rc::ptr_eq(&doc("same text"), &doc("same text")), "kept by text");
    }

    #[test]
    fn streaming_prefixes_do_not_evict_reused_messages() {
        let history = doc("older **history** message kept warm");
        for i in 0..600 {
            let _ = doc(&format!("streaming delta chunk {i}"));
            if i % 200 == 0 {
                // Re-rendering the visible history promotes it across generations.
                assert!(Rc::ptr_eq(&history, &doc("older **history** message kept warm")));
            }
        }
        assert!(Rc::ptr_eq(&history, &doc("older **history** message kept warm")), "visible history survives streaming churn");
    }
}
