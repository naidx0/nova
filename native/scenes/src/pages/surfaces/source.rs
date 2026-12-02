//! The code view on the person's files: a file is read once (again when it changes on disk) and drawn a screen of
//! lines at a time (`uniform_list`), so a long file scrolls as fast as a short one. A small highlighter colours
//! keywords, strings, numbers and comments from the kit's tokens.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{div, px, uniform_list, AnyElement, App, Div, Font, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, StyledText, TextRun};
use nova_kit::typeface::{label, styled, MONO};
use nova_kit::{u, ActiveTheme, Theme};

use super::widgets::{expand_tabs, MONO13};

/// One source line.
const ROW_H: f32 = 22.0;

/// Files past this size show a notice instead.
pub const MAX_BYTES: u64 = 16 << 20;
/// What one row draws of a very long line (a minified bundle).
const MAX_LINE: usize = 2000;

/// A language as the highlighter knows it.
pub struct Lang {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [u8],
    keywords: &'static [&'static str],
}

const JS: &[&str] = &[
    "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "default", "delete", "do", "else", "enum", "export",
    "extends", "false", "finally", "for", "from", "function", "if", "implements", "import", "in", "instanceof", "interface", "let",
    "new", "null", "of", "private", "protected", "public", "readonly", "return", "static", "super", "switch", "this", "throw", "true",
    "try", "type", "typeof", "undefined", "var", "void", "while", "yield",
];
const RUST: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if", "impl",
    "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
    "true", "type", "unsafe", "use", "where", "while",
];
const PY: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "False", "finally",
    "for", "from", "global", "if", "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True",
    "try", "while", "with", "yield",
];
const GO: &[&str] = &[
    "break", "case", "chan", "const", "continue", "default", "defer", "else", "false", "for", "func", "go", "if", "import", "interface",
    "map", "nil", "package", "range", "return", "select", "struct", "switch", "true", "type", "var",
];
const C: &[&str] = &[
    "bool", "break", "case", "catch", "char", "class", "const", "continue", "default", "do", "double", "else", "enum", "extern", "false",
    "final", "float", "for", "fun", "func", "if", "import", "int", "let", "long", "namespace", "new", "null", "nullptr", "override",
    "package", "private", "protected", "public", "return", "static", "struct", "super", "switch", "this", "throw", "true", "try",
    "typedef", "using", "val", "var", "void", "while",
];
const SHELL: &[&str] = &["case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if", "in", "local", "param", "return", "then", "while"];
const DATA: &[&str] = &["false", "null", "true"];

/// The highlighter's language for a file name, by extension.
pub fn lang_of(path: &str) -> Option<&'static Lang> {
    static TS: Lang = Lang { line: &["//"], block: Some(("/*", "*/")), quotes: b"\"'`", keywords: JS };
    static RS: Lang = Lang { line: &["//"], block: Some(("/*", "*/")), quotes: b"\"", keywords: RUST };
    static GOL: Lang = Lang { line: &["//"], block: Some(("/*", "*/")), quotes: b"\"`", keywords: GO };
    static CL: Lang = Lang { line: &["//"], block: Some(("/*", "*/")), quotes: b"\"'`", keywords: C };
    static CSS: Lang = Lang { line: &[], block: Some(("/*", "*/")), quotes: b"\"'", keywords: &[] };
    static PYL: Lang = Lang { line: &["#"], block: None, quotes: b"\"'", keywords: PY };
    static SH: Lang = Lang { line: &["#"], block: None, quotes: b"\"'", keywords: SHELL };
    static CONF: Lang = Lang { line: &["#"], block: None, quotes: b"\"'", keywords: DATA };
    static JSON: Lang = Lang { line: &[], block: None, quotes: b"\"", keywords: DATA };
    static SQL: Lang = Lang { line: &["--"], block: Some(("/*", "*/")), quotes: b"'", keywords: &[] };
    static MARKUP: Lang = Lang { line: &[], block: Some(("<!--", "-->")), quotes: b"\"", keywords: &[] };
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" => &TS,
        "rs" => &RS,
        "go" => &GOL,
        "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "java" | "kt" | "swift" | "php" => &CL,
        "css" | "scss" => &CSS,
        "py" | "rb" => &PYL,
        "sh" | "ps1" => &SH,
        "toml" | "yaml" | "yml" => &CONF,
        "json" => &JSON,
        "sql" | "lua" => &SQL,
        "html" | "xml" | "md" => &MARKUP,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Keyword,
    Str,
    Num,
    Comment,
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// One line's tokens as byte ranges. `open` says whether the line starts inside a block comment and is left saying
/// whether the next one does.
pub fn tokens(line: &str, lang: &Lang, open: &mut bool) -> Vec<(Range<usize>, Tok)> {
    let b = line.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let (mut i, mut plain) = (0, 0);
    while i < b.len() {
        let rest = &line[i..];
        let found = if let Some((start, end)) = lang.block.filter(|(s, _)| *open || rest.starts_with(s)) {
            let from = if *open { 0 } else { start.len() };
            *open = true;
            Some(match rest[from..].find(end) {
                Some(j) => {
                    *open = false;
                    (from + j + end.len(), Tok::Comment)
                }
                None => (rest.len(), Tok::Comment),
            })
        } else if lang.line.iter().any(|c| rest.starts_with(c)) {
            Some((rest.len(), Tok::Comment))
        } else if lang.quotes.contains(&b[i]) {
            let mut j = i + 1;
            while j < b.len() && b[j] != b[i] {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            Some(((j + 1).min(b.len()) - i, Tok::Str))
        } else if (i == 0 || !word(b[i - 1])) && (b[i].is_ascii_digit() || word(b[i])) {
            let mut j = i;
            while j < b.len() && word(b[j]) {
                j += 1;
            }
            let w = &line[i..j];
            if b[i].is_ascii_digit() {
                Some((j - i, Tok::Num))
            } else if lang.keywords.contains(&w) {
                Some((j - i, Tok::Keyword))
            } else {
                i = j;
                None
            }
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            None
        };
        if let Some((len, tok)) = found {
            if plain < i {
                out.push((plain..i, Tok::Plain));
            }
            out.push((i..i + len, tok));
            i += len;
            plain = i;
        }
    }
    if plain < b.len() {
        out.push((plain..b.len(), Tok::Plain));
    }
    out
}

/// A file as the view draws it.
pub struct Doc {
    pub lines: Vec<String>,
    /// Whether each line starts inside a block comment.
    opens: Vec<bool>,
    lang: Option<&'static Lang>,
}

impl Doc {
    pub fn new(text: &str, name: &str) -> Doc {
        let lang = lang_of(name);
        let lines: Vec<String> = text.lines().map(|l| expand_tabs(cut(l))).collect();
        let mut opens = Vec::with_capacity(lines.len());
        let mut open = false;
        for l in &lines {
            opens.push(open);
            if let Some(lang @ Lang { block: Some((s, e)), .. }) = lang {
                if (open && l.contains(e)) || (!open && l.contains(s)) {
                    tokens(l, lang, &mut open);
                }
            }
        }
        Doc { lines, opens, lang }
    }
}

fn cut(l: &str) -> &str {
    if l.len() <= MAX_LINE {
        return l;
    }
    let mut end = MAX_LINE;
    while !l.is_char_boundary(end) {
        end -= 1;
    }
    &l[..end]
}

/// `path` read for the view: kept while its size and time stay the same. An error says why it cannot be shown.
pub fn load(path: &Path, name: &str) -> Result<Arc<Doc>, String> {
    type Cache = HashMap<PathBuf, (Option<SystemTime>, u64, Arc<Doc>)>;
    thread_local! {
        static CACHE: std::cell::RefCell<Cache> = Default::default();
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read {name}: {e}"))?;
    if meta.len() > MAX_BYTES {
        return Err(format!("{name} is too large to show"));
    }
    let stamp = (meta.modified().ok(), meta.len());
    if let Some(d) = CACHE.with(|c| c.borrow().get(path).filter(|v| (v.0, v.1) == stamp).map(|v| v.2.clone())) {
        return Ok(d);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {name}: {e}"))?;
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return Err(format!("{name} is not text"));
    }
    let doc = Arc::new(Doc::new(&String::from_utf8_lossy(&bytes), name));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 16 {
            c.clear();
        }
        c.insert(path.to_path_buf(), (stamp.0, stamp.1, doc.clone()));
    });
    Ok(doc)
}

fn colour(tok: Tok, t: &Theme) -> gpui::Hsla {
    match tok {
        Tok::Plain => t.text1,
        Tok::Keyword => t.atlas,
        Tok::Str => t.ok,
        Tok::Num => t.warn,
        Tok::Comment => t.text3,
    }
}

/// One 22 tall row: the number right-aligned to 36, the code at 52 (the editor's gutter, 209).
fn row(key: &str, i: usize, doc: &Doc, open: &mut bool, t: &Theme) -> Div {
    let line = &doc.lines[i];
    let font = Font { family: MONO.into(), features: Default::default(), fallbacks: None, weight: FontWeight::NORMAL, style: gpui::FontStyle::Normal };
    let spans = match doc.lang {
        Some(lang) => tokens(line, lang, open),
        None => vec![(0..line.len(), Tok::Plain)],
    };
    let runs: Vec<TextRun> = spans
        .iter()
        .map(|(r, tok)| TextRun { len: r.len(), font: font.clone(), color: colour(*tok, t), background_color: None, underline: None, strikethrough: None, font_size: None })
        .collect();
    let code = styled(MONO13, t.text1).child(nova_kit::selectable::selectable(format!("src:{key}:{i}"), StyledText::new(line.clone()).with_runs(runs)));
    div()
        .relative()
        .h(u(ROW_H))
        .w_full()
        .child(div().absolute().left_0().w(u(36.)).h(u(ROW_H)).flex().items_center().justify_end().child(label((i + 1).to_string(), MONO13, t.text3)))
        .child(div().absolute().left(u(52.)).h(u(ROW_H)).flex().items_center().child(code))
}

/// A file this many lines or fewer is laid out whole, as one run of text that selects across its lines; a longer one
/// is drawn a screen of lines at a time, each line selecting on its own.
pub const WHOLE_LINES: usize = 2000;

/// The file's lines; `top` pads the first row. Its text selects for Copy (Pointcast 2026-12-02: a JSON file "doesn't
/// really select anything").
pub fn view(id: &str, doc: Arc<Doc>, top: f32, cx: &App) -> AnyElement {
    if doc.lines.len() <= WHOLE_LINES {
        return whole(id, &doc, top, cx);
    }
    let key = id.to_string();
    let n = doc.lines.len();
    uniform_list(gpui::ElementId::Name(id.to_string().into()), n, move |range, _, cx| {
        let t = cx.theme().clone();
        let mut open = doc.opens.get(range.start).copied().unwrap_or(false);
        range.map(|i| row(&key, i, &doc, &mut open, &t)).collect::<Vec<_>>()
    })
    .size_full()
    .pt(u(top))
    .into_any_element()
}

/// `text` (not a file: a page's markup beside a chat) in the code view, read as a file called `name`; split into lines
/// once per text.
pub fn text_view(id: &str, text: &str, name: &str, top: f32, cx: &App) -> AnyElement {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<String, (u64, Arc<Doc>)>> = Default::default();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    let sum = h.finish();
    let doc = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(d) = c.get(id).filter(|v| v.0 == sum).map(|v| v.1.clone()) {
            return d;
        }
        if c.len() >= 16 {
            c.clear();
        }
        let d = Arc::new(Doc::new(text, name));
        c.insert(id.to_string(), (sum, d.clone()));
        d
    });
    view(id, doc, top, cx)
}

/// The whole file as one selectable run beside its line numbers, in a scroll.
fn whole(id: &str, doc: &Doc, top: f32, cx: &App) -> AnyElement {
    let t = cx.theme();
    let font = Font { family: MONO.into(), features: Default::default(), fallbacks: None, weight: FontWeight::NORMAL, style: gpui::FontStyle::Normal };
    let run = |len: usize, color| TextRun { len, font: font.clone(), color, background_color: None, underline: None, strikethrough: None, font_size: None };
    let (mut text, mut runs) = (String::new(), Vec::new());
    let mut open = false;
    for (i, line) in doc.lines.iter().enumerate() {
        if i > 0 {
            text.push('\n');
            runs.push(run(1, t.text1));
        }
        match doc.lang {
            Some(lang) => runs.extend(tokens(line, lang, &mut open).into_iter().map(|(r, tok)| run(r.len(), colour(tok, t)))),
            None if !line.is_empty() => runs.push(run(line.len(), t.text1)),
            None => {}
        }
        text.push_str(line);
    }
    let numbers = (1..=doc.lines.len()).fold(div().flex_none().w(u(36.)).flex().flex_col().items_end(), |c, i| {
        c.child(div().h(u(ROW_H)).flex().items_center().child(label(i.to_string(), MONO13, t.text3)))
    });
    let code = styled(MONO13, t.text1)
        .line_height(u(ROW_H))
        .whitespace_nowrap()
        .child(nova_kit::selectable::selectable(format!("src:{id}"), StyledText::new(text).with_runs(runs)));
    div()
        .id(gpui::ElementId::Name(id.to_string().into()))
        .size_full()
        .overflow_y_scroll()
        .pt(u(top))
        .child(div().flex().child(numbers).child(div().ml(u(16.)).flex_1().min_w(px(0.)).overflow_hidden().child(code)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str, path: &str) -> Vec<(String, Tok)> {
        let mut open = false;
        tokens(line, lang_of(path).unwrap(), &mut open).into_iter().filter(|(_, t)| *t != Tok::Plain).map(|(r, t)| (line[r].to_string(), t)).collect()
    }

    #[test]
    fn the_highlighter_finds_keywords_strings_numbers_and_comments() {
        assert_eq!(
            kinds("export const n = 42 // the answer", "src/a.ts"),
            [("export".into(), Tok::Keyword), ("const".into(), Tok::Keyword), ("42".into(), Tok::Num), ("// the answer".into(), Tok::Comment)]
        );
        assert_eq!(kinds(r#"let s = "a \" b"; fn_name()"#, "x.rs"), [("let".into(), Tok::Keyword), (r#""a \" b""#.into(), Tok::Str)]);
        assert_eq!(kinds("def f(): return None  # done", "x.py")[3], ("# done".into(), Tok::Comment));
        assert!(kinds("constant = 1", "a.js").iter().all(|(w, _)| w != "constant"), "keywords are whole words");
        assert!(lang_of("LICENSE").is_none() && lang_of("notes.txt").is_none());
        // Non-ASCII text keeps whole characters.
        assert_eq!(kinds("const é = \"ü\" // ß", "a.ts").len(), 3);
    }

    #[test]
    fn block_comments_carry_across_lines() {
        let doc = Doc::new("a /* one\ntwo\nthree */ let x\nlet y", "a.rs");
        assert_eq!(doc.opens, [false, true, true, false]);
        let mut open = doc.opens[2];
        let t = tokens(&doc.lines[2], doc.lang.unwrap(), &mut open);
        assert_eq!((t[0].1, &doc.lines[2][t[0].0.clone()]), (Tok::Comment, "three */"));
        assert_eq!(t.last().map(|x| x.1), Some(Tok::Plain));
        assert!(!open);
    }

    struct Host(Arc<Doc>);

    impl gpui::Render for Host {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(view("src-test", self.0.clone(), 0., cx))
        }
    }

    /// Pointcast 2026-12-02: a JSON file in the pane "doesn't really select anything". A file's text in the viewer
    /// selects like any text: a drag from one line into the next picks the words across both, for Copy.
    #[gpui::test]
    fn a_files_text_selects_across_lines_for_copy(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::selectable::bind_keys(cx);
        });
        let doc = Arc::new(Doc::new("{\n  \"name\": \"site\",\n  \"pages\": 3\n}\n", "config/site.json"));
        let (_, vcx) = cx.add_window_view(|_, _| Host(doc));
        vcx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(400.)));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let run = vcx.debug_bounds("sel:src:src-test").expect("the file's text is a selectable run");
        let row = gpui::px(ROW_H);
        let (from, to) = (gpui::point(run.left() + gpui::px(1.), run.top() + row / 2.), gpui::point(run.left() + gpui::px(60.), run.top() + row * 1.5));
        vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let picked = vcx.update(|_, cx| nova_kit::selectable::selected_text(cx)).expect("the drag selected the file's words");
        assert!(picked.starts_with("{\n") && picked.contains("\"na"), "across both lines: {picked:?}");
    }

    #[test]
    fn a_large_file_loads_once_and_reloads_when_it_changes() {
        let dir = std::env::temp_dir().join(format!("source-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("big.ts");
        let text: String = (0..200_000).map(|i| format!("const v{i} = {i}\n")).collect();
        std::fs::write(&p, &text).unwrap();
        let d = load(&p, "big.ts").unwrap();
        assert_eq!(d.lines.len(), 200_000);
        assert!(Arc::ptr_eq(&d, &load(&p, "big.ts").unwrap()), "read once");
        std::fs::write(&p, "const one = 1\n").unwrap();
        assert_eq!(load(&p, "big.ts").unwrap().lines.len(), 1, "read again after it changed");
        std::fs::write(dir.join("bin.dat"), [0u8, 1, 2]).unwrap();
        assert!(matches!(load(&dir.join("bin.dat"), "bin.dat"), Err(e) if e.contains("not text")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
