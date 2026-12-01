//! Small parsers the file surfaces need: a line diff (LCS), CSV, an order-keeping JSON tree and
//! the Markdown block model (pulldown-cmark events folded into headings, paragraphs and lists).

use gpui::SharedString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Ctx,
    Add,
    Del,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: SharedString,
}

/// Line diff of `old` against `new` by longest common subsequence; deletions come before the
/// additions that replace them. Quadratic, which is fine for the files a pane shows.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let (n, m) = (a.len(), b.len());
    // lcs[i][j] = LCS length of a[i..] and b[j..]
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let mut out = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (0, 0);
    let line = |kind, s: &str| DiffLine { kind, text: s.to_string().into() };
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            out.push(line(LineKind::Ctx, a[i]));
            i += 1;
            j += 1;
        } else if i < n && (j >= m || lcs[i + 1][j] >= lcs[i][j + 1]) {
            out.push(line(LineKind::Del, a[i]));
            i += 1;
        } else {
            out.push(line(LineKind::Add, b[j]));
            j += 1;
        }
    }
    out
}

/// RFC 4180 CSV: quoted fields, doubled quotes, commas and newlines inside quotes.
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// A cell that reads as a number ("$8.50", "12", "17%") is right-aligned in the grid.
pub fn numeric(cell: &str) -> bool {
    let s = cell.trim().trim_start_matches(['$', '-', '+']).trim_end_matches('%').replace(',', "");
    !s.is_empty() && s.parse::<f64>().is_ok()
}

/// JSON with the object key order kept (the tree shows keys as written).
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

pub fn json(text: &str) -> Result<Json, String> {
    let mut p = JsonParser { s: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("trailing characters at {}", p.i));
    }
    Ok(v)
}

struct JsonParser<'a> {
    s: &'a [u8],
    i: usize,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at {}", c as char, self.i))
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.s.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(v));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(b':')?;
                    v.push((k, self.value()?));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(v));
                        }
                        _ => return Err(format!("expected ',' or '}}' at {}", self.i)),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Arr(v));
                }
                loop {
                    v.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Arr(v));
                        }
                        _ => return Err(format!("expected ',' or ']' at {}", self.i)),
                    }
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') if self.s[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(Json::Bool(true))
            }
            Some(b'f') if self.s[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(Json::Bool(false))
            }
            Some(b'n') if self.s[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(Json::Null)
            }
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                while self.i < self.s.len() && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                Ok(Json::Num(String::from_utf8_lossy(&self.s[start..self.i]).into_owned()))
            }
            _ => Err(format!("unexpected input at {}", self.i)),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.ws();
        if self.s.get(self.i) != Some(&b'"') {
            return Err(format!("expected a string at {}", self.i));
        }
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                b'\\' => {
                    let e = *self.s.get(self.i).ok_or("unterminated escape")?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4).ok_or("short \\u")?).map_err(|e| e.to_string())?;
                            let cp = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                            self.i += 4;
                            let ch = char::from_u32(cp).unwrap_or('\u{fffd}');
                            out.extend_from_slice(ch.to_string().as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        Err("unterminated string".into())
    }
}

impl Json {
    /// The value as one line for a tree row ("12", "\"team\"", "{3}", "[3]").
    pub fn summary(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => n.clone(),
            Json::Str(s) => format!("\"{s}\""),
            Json::Arr(v) => format!("[{}]", v.len()),
            Json::Obj(v) => format!("{{{}}}", v.len()),
        }
    }
    pub fn children(&self) -> Vec<(String, &Json)> {
        match self {
            Json::Arr(v) => v.iter().enumerate().map(|(i, j)| (i.to_string(), j)).collect(),
            Json::Obj(v) => v.iter().map(|(k, j)| (k.clone(), j)).collect(),
            _ => Vec::new(),
        }
    }
}

/// A run of inline text: plain, strong or code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Strong(String),
    Code(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8, Vec<Inline>),
    Paragraph(Vec<Inline>),
    Bullets(Vec<Vec<Inline>>),
    Code(String),
}

/// Markdown to blocks (CommonMark through pulldown-cmark).
pub fn markdown(text: &str) -> Vec<Block> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut blocks = Vec::new();
    let mut inl: Vec<Inline> = Vec::new();
    let mut items: Vec<Vec<Inline>> = Vec::new();
    let mut strong = 0;
    let mut in_item = false;
    let mut code: Option<String> = None;
    let push_text = |inl: &mut Vec<Inline>, s: &str, strong: bool| {
        match (inl.last_mut(), strong) {
            (Some(Inline::Text(t)), false) => t.push_str(s),
            (Some(Inline::Strong(t)), true) => t.push_str(s),
            _ => inl.push(if strong { Inline::Strong(s.into()) } else { Inline::Text(s.into()) }),
        }
    };
    for ev in Parser::new(text) {
        match ev {
            Event::Start(Tag::Strong) => strong += 1,
            Event::End(TagEnd::Strong) => strong -= 1,
            Event::Start(Tag::Item) => in_item = true,
            Event::End(TagEnd::Item) => {
                in_item = false;
                items.push(std::mem::take(&mut inl));
            }
            Event::End(TagEnd::List(_)) => blocks.push(Block::Bullets(std::mem::take(&mut items))),
            Event::End(TagEnd::Heading(level)) => blocks.push(Block::Heading(level as u8, std::mem::take(&mut inl))),
            Event::End(TagEnd::Paragraph) if !in_item => blocks.push(Block::Paragraph(std::mem::take(&mut inl))),
            Event::Start(Tag::CodeBlock(_)) => code = Some(String::new()),
            Event::End(TagEnd::CodeBlock) => blocks.push(Block::Code(code.take().unwrap_or_default())),
            Event::Text(t) => match code.as_mut() {
                Some(c) => c.push_str(&t),
                None => push_text(&mut inl, &t, strong > 0),
            },
            Event::Code(t) => inl.push(Inline::Code(t.to_string())),
            Event::SoftBreak | Event::HardBreak => push_text(&mut inl, " ", strong > 0),
            _ => {}
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_marks_a_replaced_line_and_inserted_runs() {
        let d = diff_lines("a\nb\nc\nd\n", "a\nB\nc\nx\ny\nd\n");
        let k: Vec<LineKind> = d.iter().map(|l| l.kind).collect();
        use LineKind::*;
        assert_eq!(k, [Ctx, Del, Add, Ctx, Add, Add, Ctx]);
        assert_eq!(d[1].text.as_ref(), "b");
        assert!(diff_lines("", "one\ntwo").iter().all(|l| l.kind == Add));
    }

    #[test]
    fn csv_handles_quotes_and_crlf() {
        let rows = csv("a,b\r\n\"x, y\",\"say \"\"hi\"\"\"\r\nlast,1");
        assert_eq!(rows, vec![vec!["a", "b"], vec!["x, y", "say \"hi\""], vec!["last", "1"]]);
        assert!(numeric("$8.50") && numeric("24") && numeric("17%") && !numeric("Yes") && !numeric("Oct 30"));
    }

    #[test]
    fn json_keeps_key_order_and_rejects_garbage() {
        let j = json(r#"{"pages": [1, 2], "waitlist": {"welcomeEmail": true}, "locale": "en", "ok": true}"#).unwrap();
        let keys: Vec<String> = j.children().into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["pages", "waitlist", "locale", "ok"]);
        assert_eq!(j.children()[0].1.summary(), "[2]");
        assert_eq!(j.children()[2].1.summary(), "\"en\"");
        assert!(json("{\"a\": }").is_err());
        assert!(json("[1, 2] x").is_err());
    }

    #[test]
    fn markdown_folds_into_blocks() {
        let b = markdown("# Launch\n\nThe site has `code` here.\n\n- **Draft**, copy and pages\n- **Signup**, email first\n");
        assert_eq!(b[0], Block::Heading(1, vec![Inline::Text("Launch".into())]));
        assert_eq!(
            b[1],
            Block::Paragraph(vec![Inline::Text("The site has ".into()), Inline::Code("code".into()), Inline::Text(" here.".into())])
        );
        match &b[2] {
            Block::Bullets(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0][0], Inline::Strong("Draft".into()));
                assert_eq!(items[0][1], Inline::Text(", copy and pages".into()));
            }
            other => panic!("{other:?}"),
        }
    }
}
