//! The source scan behind `two_line_cards.rs` (#506, #571).
//!
//! The property it guards: two single lines of text that belong to one row, the second directly
//! under the first, are separated by exactly the one gap (`card::DETAIL_GAP`), which only
//! `card::title_detail` lays out.
//!
//! What it looks at is structure, never a name typed here. A text line is anything a text maker
//! draws; the makers are derived from the kit and scene source: every fn that takes a `Role` and
//! returns a box (`label`, `styled`, a scene's own), and every fn whose result is such a call
//! (`meta`, `mono`). The roles and their sizes are every `const X: Role` in that source. Two
//! detectors share the classifier:
//! - [`stacked`]: a container whose children stack (a column, a plain block box, or a helper whose
//!   body is one) with a run of exactly two text lines;
//! - [`placed`]: two text lines placed in one parent at the same written x (left or right).
//!
//! Rules, by geometry: one line is no row; a run of three or more lines is a stack of lines (a stat
//! tile), not this row; a second line set larger than the first is a label over its value; a line
//! that wraps (`whitespace_normal()`) is a paragraph; a box that paints its own surface (`bg`,
//! `border`) is a control; a choice (`match`, `if`) is a line when every arm is; an optional line
//! (`.children(opt.map(|x| line))`, `.children(cond.then(|| line))`, no iterator) is a line; a column whose `gap(..)` is `DETAIL_GAP`, or a
//! pinned line positioned from it, has the one gap already.
//!
//! Blind spots that remain (it reads source, it does not lay out):
//! - children added by statements (`d = d.child(a); d = d.child(b)`) or to a closure's builder
//!   whose direction the scan cannot see (only `.when(.., |d| d.child(..))` on a seen chain counts);
//! - text drawn with no `Role` (a raw string in a box) is seen only when the box inks itself;
//! - x is compared as written: `54.5` and a constant equal to 54.5 are two x;
//! - an iterator passed to `.children(it.map(..))` under a name with no `let` that shows it (a
//!   parameter) is read as an optional line;
//! - a container built by a helper the scan cannot resolve to one definition is skipped;
//! - three or more lines stacked by hand at a wrong gap are a stack by rule, so not flagged;
//! - a helper call is read through its first argument, so a wrapper that takes its text second is
//!   not seen, and a role passed in a variable has no size (its pair is flagged whatever the sizes).

use std::collections::{BTreeMap, BTreeSet};

/// The one gap's name: a column that sets it as its `gap(..)`, or a pinned line whose position is
/// worked out from it, already has the gap by construction.
const THE_GAP: &str = "DETAIL_GAP";

/// A newline, spelled without an escape.
pub const NL: char = 10u8 as char;

struct Func {
    file: String,
    name: String,
    params: Vec<String>,
    takes_role: bool,
    boxed: bool,
    tail: String,
}

/// What the source says about text: the roles with their sizes, the text makers (with the size of
/// the ones that fix their role), and every fn's result expression.
pub struct Kit {
    pub roles: BTreeMap<String, Option<f32>>,
    pub makers: BTreeMap<String, Option<f32>>,
    funcs: Vec<Func>,
}

/// Every source file under `root` by its path from it, leaving out the test modules kept in files
/// of their own (`#[cfg(test)] mod tests;`).
pub fn files_under(root: &std::path::Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    walk(root, &mut |path, src| {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        files.push((rel, src.to_string()));
    });
    let tests: Vec<String> = files.iter().flat_map(|(rel, src)| test_module_files(rel, &without_test_modules(src).1)).collect();
    files.retain(|(rel, _)| !tests.contains(rel));
    files.sort();
    files
}

fn walk(dir: &std::path::Path, f: &mut dyn FnMut(&std::path::Path, &str)) {
    for e in std::fs::read_dir(dir).expect("source").flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, f);
        } else if p.extension().is_some_and(|x| x == "rs") {
            f(&p, &std::fs::read_to_string(&p).expect("readable"));
        }
    }
}

/// Where the test modules a file declares without a body live: beside a `mod.rs`, in a folder named
/// for any other file.
pub fn test_module_files(rel: &str, mods: &[String]) -> Vec<String> {
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    let base = match (file.trim_end_matches(".rs"), dir) {
        ("mod" | "lib" | "main", d) => d.to_string(),
        (s, "") => s.to_string(),
        (s, d) => format!("{d}/{s}"),
    };
    mods.iter()
        .flat_map(|m| {
            let p = if base.is_empty() { m.clone() } else { format!("{base}/{m}") };
            [format!("{p}.rs"), format!("{p}/mod.rs")]
        })
        .collect()
}

/// The source with each test module blanked, its newlines kept so line numbers hold, and the names
/// of the test modules declared without a body. A test module is a `#[cfg(test)]` on a `mod`, cut by
/// its braces; the marker on anything else (a statement, a fn, a const) cuts nothing.
pub fn without_test_modules(src: &str) -> (String, Vec<String>) {
    const MARK: &str = "#[cfg(test)]";
    let (mut code, mut outline, mut from) = (src.to_string(), Vec::new(), 0);
    while let Some(k) = code[from..].find(MARK) {
        let at = from + k;
        from = at + MARK.len();
        let mut rest = code[from..].trim_start();
        while rest.starts_with("#[") {
            rest = rest[rest.find(']').map_or(rest.len(), |j| j + 1)..].trim_start();
        }
        for vis in ["pub(crate) ", "pub(super) ", "pub "] {
            rest = rest.strip_prefix(vis).unwrap_or(rest);
        }
        let Some(m) = rest.strip_prefix("mod ") else { continue };
        let name: String = m.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let after = m[name.len()..].trim_start();
        if after.starts_with(';') {
            outline.push(name);
        } else if after.starts_with('{') {
            let open = code.len() - after.len();
            let end = matching(&code[open..], '{', '}').map_or(code.len(), |j| open + j + 1);
            let blank: String = code[at..end].chars().filter(|c| *c == NL).collect();
            code.replace_range(at..end, &blank);
            from = at + blank.len();
        }
    }
    (code, outline)
}

/// The code with every string, char and comment spaced out byte for byte, so structure can be read
/// without a bracket in a literal counting and offsets stay those of the source.
fn blanked(code: &str) -> String {
    let (mut out, mut i) = (String::with_capacity(code.len()), 0);
    while let Some(c) = code[i..].chars().next() {
        let n = literal_len(code, i);
        if n == 0 {
            out.push(c);
            i += c.len_utf8();
            continue;
        }
        for c in code[i..i + n].chars() {
            if c == NL {
                out.push(c);
            } else {
                out.extend(std::iter::repeat_n(' ', c.len_utf8()));
            }
        }
        i += n;
    }
    out
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier that ends at byte `end`.
fn word_before(s: &str, end: usize) -> &str {
    let start = s[..end].rfind(|c: char| !ident(c)).map_or(0, |i| i + 1);
    &s[start..end]
}

/// The pieces of `s` between the top-level `sep`s (outside every bracket).
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let (mut out, mut depth, mut from) = (Vec::new(), 0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// The first number written in `s`.
fn number(s: &str) -> Option<f32> {
    let s = s.trim_start_matches(|c: char| !c.is_ascii_digit());
    let n: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.trim_end_matches('.').parse().ok()
}

impl Kit {
    /// Read from source files (path, text): the kit's and the scenes'.
    pub fn read(files: &[(String, String)]) -> Kit {
        let (mut roles, mut alias, mut funcs) = (BTreeMap::<String, Option<f32>>::new(), Vec::new(), Vec::new());
        for (rel, src) in files {
            let code = blanked(&without_test_modules(src).0);
            for (at, m) in code.match_indices(": Role =") {
                let name = word_before(&code, at).to_string();
                let rhs = &code[at + m.len()..];
                let rhs = rhs[..rhs.find(';').unwrap_or(rhs.len())].trim();
                let size = rhs.find("size:").and_then(|i| number(&rhs[i..])).or_else(|| rhs.strip_prefix("role(").and_then(number));
                match size {
                    Some(s) => {
                        let same = roles.get(&name).is_none_or(|old| *old == Some(s));
                        roles.insert(name, same.then_some(s));
                    }
                    None => alias.push((name, rhs.to_string())),
                }
            }
            for (at, m) in code.match_indices("fn ") {
                if code[..at].ends_with(ident) {
                    continue;
                }
                let rest = &code[at + m.len()..];
                let name: String = rest.chars().take_while(|c| ident(*c)).collect();
                let Some(open) = rest.find('(') else { continue };
                let Some(close) = matching(&rest[open..], '(', ')').map(|j| open + j) else { continue };
                let after = &rest[close + 1..];
                let Some(brace) = after.find('{').filter(|b| !after[..*b].contains(';')) else { continue };
                let Some(end) = matching(&after[brace..], '{', '}') else { continue };
                let params: Vec<&str> = split_top(&rest[open + 1..close], ',');
                let body = &after[brace + 1..brace + end];
                funcs.push(Func {
                    file: rel.clone(),
                    name,
                    takes_role: params.iter().any(|p| p.split_once(':').is_some_and(|x| x.1.trim() == "Role")),
                    params: params.iter().map(|p| p.split(':').next().unwrap_or("").trim().trim_start_matches("mut ").to_string()).collect(),
                    boxed: after[..brace].contains("Div"),
                    tail: split_top(body, ';').last().unwrap_or(&"").trim().to_string(),
                });
            }
        }
        let mut kit = Kit { roles, makers: BTreeMap::new(), funcs };
        for _ in 0..4 {
            for (name, rhs) in &alias {
                if !kit.roles.contains_key(name) {
                    if let Some(s) = kit.role_size(rhs) {
                        kit.roles.insert(name.clone(), Some(s));
                    }
                }
            }
        }
        for (name, _) in alias {
            kit.roles.entry(name).or_insert(None);
        }
        for f in kit.funcs.iter().filter(|f| f.takes_role && f.boxed) {
            kit.makers.insert(f.name.clone(), None);
        }
        loop {
            let more: Vec<_> = kit
                .funcs
                .iter()
                .filter(|f| f.boxed && !kit.makers.contains_key(&f.name))
                .filter_map(|f| kit.maker_call(&f.tail).filter(|(i, _)| *i == 0).map(|(_, size)| (f.name.clone(), size)))
                .collect();
            if more.is_empty() {
                break;
            }
            kit.makers.extend(more);
        }
        kit
    }

    /// The size of the first role written in `s` (`Role::BODY`, a scene's own constant, or a
    /// `Role { size: .. }` spelled in place).
    fn role_size(&self, s: &str) -> Option<f32> {
        let lit = s.find("size:").and_then(|i| number(&s[i..]).map(|n| (i, n)));
        let mut at = 0;
        let named = s.split(|c: char| !ident(c)).find_map(|w| {
            let here = at;
            at += w.len() + 1;
            self.roles.get(w).map(|size| (here, *size))
        });
        match (lit, named) {
            (Some((i, n)), Some((j, _))) if i < j => Some(n),
            (_, Some((_, size))) => size,
            (Some((_, n)), None) => Some(n),
            (None, None) => None,
        }
    }

    /// The first call to a text maker in `s`: where it starts and the size it draws at, when the
    /// source says.
    fn maker_call(&self, s: &str) -> Option<(usize, Option<f32>)> {
        let mut from = 0;
        while let Some(open) = s[from..].find('(').map(|i| from + i) {
            from = open + 1;
            let name = word_before(s, open);
            let start = open - name.len();
            let Some(fixed) = self.makers.get(name) else { continue };
            let path = s[..start].trim_end_matches(|c: char| ident(c) || c == ':');
            if s[..start].ends_with('.') || path.ends_with('.') || s[..start].trim_end().ends_with("fn") {
                continue;
            }
            let end = matching(&s[open..], '(', ')').map_or(s.len(), |j| open + j);
            return Some((path.len(), self.role_size(&s[open..end]).or(*fixed)));
        }
        None
    }

    /// The box-making fn a call to `name` from `file` runs, when the source has one answer: the one
    /// in the same file, else the only one of that name.
    fn func(&self, name: &str, file: &str) -> Option<&Func> {
        let mut all = self.funcs.iter().filter(|f| f.name == name && f.boxed);
        let (first, second) = (all.next()?, all.next());
        if second.is_none() {
            return Some(first);
        }
        let mut here = self.funcs.iter().filter(|f| f.name == name && f.boxed && f.file == file);
        here.next().filter(|_| here.next().is_none())
    }

    /// The size of the one line of text `expr` draws, if it draws exactly a line: a maker's call,
    /// seen through wrapping helpers and a `let`, or a box that is not a column around one. `None`
    /// inside means a line whose size the source does not say.
    fn text_line(&self, expr: &str, before: &str) -> Option<Option<f32>> {
        self.line_within(expr, before, 0)
    }

    fn line_within(&self, expr: &str, before: &str, depth: usize) -> Option<Option<f32>> {
        let s = self.unwrapped(expr, before);
        if depth > 4 {
            return None;
        }
        if s.contains("title_detail") || s.contains("whitespace_normal()") {
            return None;
        }
        if let Some((0, size)) = self.maker_call(s) {
            return Some(size);
        }
        if let Some(own) = s.strip_prefix("div()") {
            let (calls, _) = chain(own);
            let own = || calls.iter().take_while(|(n, _)| *n != "child");
            // A column is not a line; a box that paints its own surface is a control (a chip, a well).
            if s.contains("flex_col()") || own().any(|(n, _)| matches!(*n, "bg" | "border")) {
                return None;
            }
            if let Some((_, size)) = self.maker_call(s) {
                return Some(size);
            }
            let inked = own().any(|(n, _)| matches!(*n, "text_color" | "text_size"));
            return (inked && calls.iter().any(|(n, _)| *n == "child")).then_some(None);
        }
        // A choice draws a line when every arm does.
        let open = s.find('{')?;
        let close = matching(&s[open..], '{', '}')? + open;
        let arms: Vec<&str> = if s.starts_with("match ") {
            split_top(&s[open + 1..close], ',').into_iter().filter_map(|arm| arm.split_once("=>").map(|x| x.1)).collect()
        } else if s.starts_with("if ") {
            let other = s[close..].find('{').map(|i| close + i)?;
            vec![&s[open + 1..close], &s[other + 1..other + matching(&s[other..], '{', '}')?]]
        } else {
            return None;
        };
        let sizes: Option<Vec<_>> = arms.iter().map(|arm| self.line_within(arm.trim().trim_start_matches('{').trim_end_matches('}'), before, depth + 1)).collect();
        sizes?.first().copied()
    }

    /// The line a child draws, seen through the helpers that wrap it (any call is read through its
    /// first argument: `clipped(label(..), w)`, `Some(..)`) and through a `let` earlier in the file.
    fn unwrapped<'a>(&self, line: &'a str, before: &'a str) -> &'a str {
        let mut s = line;
        for _ in 0..8 {
            s = s.trim_start_matches('&').trim();
            let n = s.find(|c: char| !(ident(c) || c == ':')).unwrap_or(s.len());
            let (path, rest) = s.split_at(n);
            let last = path.rsplit("::").next().unwrap_or(path);
            if path.is_empty() || matches!(last, "div" | "title_detail" | "match" | "if") || self.makers.contains_key(last) {
                return s;
            }
            if let Some(inner) = rest.strip_prefix('(') {
                s = inner;
            } else if !path.contains(':') && matches!(rest.trim(), "" | ".clone()") {
                match bound(path, before) {
                    Some(e) => s = e,
                    None => return s,
                }
            } else {
                return s;
            }
        }
        s
    }

    /// Whether a chain's children stack one under the other: a column, or a block box (no flex);
    /// a helper is read from its own result. `None` when the source does not say.
    fn stacks(&self, root: &str, own: &[&str], file: &str, depth: usize) -> Option<bool> {
        if root == "flex_col" || own.contains(&"flex_col") {
            return Some(true);
        }
        if matches!(root, "flex" | "flex_row" | "grid") || own.iter().any(|n| matches!(*n, "flex" | "flex_row" | "grid")) {
            return Some(false);
        }
        if root == "div" {
            return Some(true);
        }
        let f = self.func(root, file).filter(|f| f.boxed && depth < 4)?;
        let open = f.tail.find('(')?;
        let close = matching(&f.tail[open..], '(', ')')? + open;
        let names: Vec<&str> = chain(&f.tail[close + 1..]).0.into_iter().map(|c| c.0).collect();
        self.stacks(word_before(&f.tail, open), &names, &f.file, depth + 1)
    }

    /// Where a child is pinned, if it is: the side and x as written, and its top when that is a
    /// number. A box that is `.absolute()` at `.left(x)` or `.right(x)`, directly or from a helper
    /// whose result is one (`line(x, cy, h)`), the x then being the helper's argument.
    fn pinned(&self, child: &str, _file: &str) -> Option<(String, Option<f32>)> {
        let child = child.trim();
        let open = child.find('(')?;
        let close = matching(&child[open..], '(', ')')? + open;
        let root = word_before(child, open);
        let read = |calls: &[(&str, &str)]| {
            let own: Vec<_> = calls.iter().take_while(|(n, _)| *n != "child").collect();
            let side = own.iter().find(|(n, _)| matches!(*n, "left" | "right"))?;
            let top = own.iter().find(|(n, _)| *n == "top").and_then(|(_, a)| a.trim().strip_prefix("u(").and_then(|a| a.trim_end_matches(')').trim().parse().ok()));
            own.iter().any(|(n, _)| *n == "absolute").then(|| (side.0.to_string(), side.1.split_whitespace().collect::<String>(), top))
        };
        if root == "div" {
            return read(&chain(&child[close + 1..]).0).map(|(side, x, top)| (format!("{side} {x}"), top));
        }
        // Any box-making fn of that name and that many arguments whose result is pinned at one of
        // them: a name with several definitions is still seen.
        self.funcs.iter().filter(|f| f.name == root && f.boxed).find_map(|f| {
            let (side, x, _) = read(&chain(f.tail.strip_prefix("div()")?).0)?;
            let x = x.strip_prefix("u(").map_or(x.as_str(), |x| x.trim_end_matches(')'));
            let args = split_top(&child[open + 1..close], ',');
            let arg = args.get(f.params.iter().position(|p| p == x)?)?.split_whitespace().collect::<String>();
            (args.len() == f.params.len()).then(|| (format!("{side} u({arg})"), None))
        })
    }

    /// The lines a chain call adds to its container, in order: `Some(size)` for one line of text,
    /// `None` for anything else that takes room. A pinned child takes none and adds nothing.
    fn flow(&self, name: &str, arg: &str, before: &str, file: &str, out: &mut Vec<Option<Option<f32>>>) {
        match name {
            "child" if self.pinned(arg, file).is_none() => out.push(self.text_line(arg, before)),
            "children" => {
                if let Some(line) = self.optional_line(arg, before) {
                    out.push(line);
                    return;
                }
                let each = arg.rsplit_once("| ").map(|x| x.1);
                let line = self.text_line(each.unwrap_or(arg), before);
                out.push(line);
                if each.is_some() && line.is_some() {
                    out.extend([line, line]);
                }
            }
            "when" | "when_some" | "map" => {
                let Some(body) = closure_body(arg) else { return };
                let builder = body.find(|c: char| !ident(c)).unwrap_or(body.len());
                for (n, a) in chain(&body[builder..]).0 {
                    self.flow(n, a, before, file, out);
                }
            }
            _ => {}
        }
    }

    /// What `.children(..)` adds when it adds at most one (#733): `opt.map(|x| ..)` or
    /// `cond.then(|| ..)` as the whole argument, on a receiver that is no iterator (no `iter`, no
    /// range, no `chars`, `lines`, `split`, `enumerate` or `zip`, in the receiver or the `let` it
    /// names). `None` when the argument is not such a call.
    fn optional_line(&self, arg: &str, before: &str) -> Option<Option<Option<f32>>> {
        let arg = arg.trim();
        let (mut depth, mut call) = (0i32, None);
        for (i, c) in arg.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '.' if depth == 0 && ["map(", "then("].iter().any(|m| arg[i + 1..].starts_with(m)) => call = Some(i),
                _ => {}
            }
        }
        let at = call?;
        let open = at + arg[at..].find('(')?;
        if open + matching(&arg[open..], '(', ')')? + 1 != arg.len() {
            return None;
        }
        let recv = &arg[..at];
        let many = |s: &str| ["iter", "..", "chars", "lines", "split", "enumerate", "zip"].iter().any(|m| s.contains(m));
        let named = recv.trim_end_matches(".clone()").trim_end_matches(".as_ref()").trim_end_matches(".as_deref()");
        if many(recv) || (named.chars().all(ident) && bound(named, before).is_some_and(many)) {
            return None;
        }
        let inner = arg[open + 1..arg.len() - 1].trim();
        let body = inner.strip_prefix("||").map(str::trim).or_else(|| closure_body(inner))?;
        Some(self.text_line(body, before))
    }
}

/// The body of the closure among a call's arguments (`cond, |d| body`), told from an `||` in the
/// condition.
fn closure_body(arg: &str) -> Option<&str> {
    let (mut depth, mut prev) = (0i32, ' ');
    for (i, c) in arg.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '|' if depth == 0 && prev != '|' && !arg[i + 1..].starts_with('|') => {
                return arg[i + 1..].split_once('|').map(|x| x.1.trim());
            }
            _ => {}
        }
        prev = c;
    }
    None
}

/// A title over its detail, by size: the second line is not set larger than the first (larger is a
/// label over its value). A line whose size the source does not say counts as a pair.
pub fn title_over_detail(first: Option<f32>, second: Option<f32>) -> bool {
    !matches!((first, second), (Some(a), Some(b)) if b > a)
}

/// A builder chain: where its root call starts, the root's name, the chain's bytes and its calls.
type Chain<'a> = (usize, &'a str, usize, Vec<(&'a str, &'a str)>);

/// Every builder chain in `code` (blanked): where its root call starts, the root's name, the bytes
/// of the chain and its calls.
fn chains(code: &str) -> Vec<Chain<'_>> {
    let (mut seen, mut out) = (BTreeSet::new(), Vec::new());
    for (open, _) in code.match_indices('(') {
        let root = word_before(code, open);
        if seen.contains(&open) || root.is_empty() {
            continue;
        }
        let Some(close) = matching(&code[open..], '(', ')').map(|j| open + j) else { continue };
        let (mut calls, len) = chain(&code[close + 1..]);
        if calls.is_empty() {
            continue;
        }
        for (_, arg) in &calls {
            seen.insert(arg.as_ptr() as usize - code.as_ptr() as usize - 1);
        }
        // A method on a binding (`rows.child(a).child(b)`): its first call is part of the chain.
        let (mut from, mut root) = (open - root.len(), root);
        if code[..from].ends_with('.') {
            calls.insert(0, (root, &code[open + 1..close]));
            root = word_before(code, from - 1);
            from -= root.len() + 1;
        }
        out.push((from, root, close + 1 + len, calls));
    }
    out
}

fn found(src: &str, code: &str, from: usize, to: usize) -> (usize, String) {
    (code[..from].matches(NL).count() + 1, without_test_modules(src).0[from..to].to_string())
}

/// The containers whose children stack and hold a run of exactly two text lines, a title over its
/// detail, in the source's non-test code: the line each starts on and its chain.
pub fn stacked(src: &str, file: &str, kit: &Kit) -> Vec<(usize, String)> {
    let code = blanked(&without_test_modules(src).0);
    let mut out = Vec::new();
    for (from, root, to, calls) in chains(&code) {
        let names: Vec<&str> = calls.iter().map(|c| c.0).collect();
        if kit.stacks(root, &names, file, 0) != Some(true) || calls.iter().any(|(n, a)| *n == "gap" && a.contains(THE_GAP)) {
            continue;
        }
        let mut lines = Vec::new();
        for (name, arg) in &calls {
            kit.flow(name, arg, &code[..from], file, &mut lines);
        }
        let hit = lines.split(|l| l.is_none()).any(|run| matches!(run, [Some(a), Some(b)] if title_over_detail(*a, *b)));
        if hit {
            out.push(found(src, &code, from, to));
        }
    }
    out
}

/// The parents that pin exactly two text lines at one x, a title over its detail: the line each
/// starts on and its chain.
pub fn placed(src: &str, file: &str, kit: &Kit) -> Vec<(usize, String)> {
    let code = blanked(&without_test_modules(src).0);
    let mut out = Vec::new();
    for (from, _, to, calls) in chains(&code) {
        let mut at_x = BTreeMap::<String, Vec<(Option<f32>, Option<f32>)>>::new();
        for (_, arg) in calls.iter().filter(|c| c.0 == "child") {
            let Some((x, top)) = kit.pinned(arg, file) else { continue };
            if arg.contains("title_detail") || arg.contains("flex_col()") || arg.contains(THE_GAP) {
                continue;
            }
            if let Some((_, size)) = kit.maker_call(arg) {
                at_x.entry(x).or_default().push((top, size));
            }
        }
        let hit = at_x.values().any(|lines| match lines[..] {
            [(Some(ta), a), (Some(tb), b)] if tb < ta => title_over_detail(b, a),
            [(_, a), (_, b)] => title_over_detail(a, b),
            _ => false,
        });
        if hit {
            out.push(found(src, &code, from, to));
        }
    }
    out
}

/// The `.method(args)` calls that follow, up to the end of the builder chain, and the bytes they span.
pub fn chain(s: &str) -> (Vec<(&str, &str)>, usize) {
    let (mut rest, mut out) = (s, Vec::new());
    let done = |out, rest: &str| (out, s.len() - rest.len());
    loop {
        rest = rest.trim_start();
        while let Some(c) = rest.strip_prefix("//") {
            rest = c.split_once(NL).map_or("", |x| x.1).trim_start();
        }
        let Some(after) = rest.strip_prefix('.') else { return done(out, rest) };
        let Some(open) = after.find('(') else { return done(out, rest) };
        let name = &after[..open];
        if !name.chars().all(ident) {
            return done(out, rest);
        }
        let Some(close) = matching(&after[open..], '(', ')') else { return done(out, rest) };
        out.push((name, &after[open + 1..open + close]));
        rest = &after[open + close + 1..];
    }
}

/// The index of the `close` matching the `open` at index 0, skipping strings, chars and comments.
pub fn matching(s: &str, open: char, close: char) -> Option<usize> {
    let (mut depth, mut i) = (0usize, 0usize);
    while let Some(c) = s[i..].chars().next() {
        let skip = literal_len(s, i);
        if skip > 0 {
            i += skip;
            continue;
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(i);
            }
        }
        i += c.len_utf8();
    }
    None
}

/// The length of the string, raw string, char literal or comment that starts at byte `i`, else 0 (a
/// lifetime has no closing quote).
fn literal_len(s: &str, i: usize) -> usize {
    let rest = &s[i..];
    let escape = |c: char| c as u32 == 0x5c;
    if rest.starts_with("//") {
        rest.find(NL).unwrap_or(rest.len())
    } else if let Some(body) = rest.strip_prefix("/*") {
        body.find("*/").map_or(rest.len(), |j| j + 4)
    } else if rest.starts_with('"') {
        let mut esc = false;
        for (j, c) in rest.char_indices().skip(1) {
            match c {
                _ if esc => esc = false,
                c if escape(c) => esc = true,
                '"' => return j + 1,
                _ => {}
            }
        }
        rest.len()
    } else if rest.starts_with('r') && !s[..i].ends_with(ident) {
        let hashes = rest[1..].len() - rest[1..].trim_start_matches('#').len();
        if !rest[1 + hashes..].starts_with('"') {
            return 0;
        }
        let end = format!("{}{}", '"', "#".repeat(hashes));
        rest[2 + hashes..].find(&end).map_or(rest.len(), |j| 2 + hashes + j + end.len())
    } else if rest.starts_with(|c: char| c as u32 == 0x27) {
        match rest[1..].chars().next() {
            Some(c) if escape(c) => rest.get(3..).and_then(|r| r.find(|c: char| c as u32 == 0x27)).map_or(0, |j| j + 4),
            Some(c) if rest[1 + c.len_utf8()..].starts_with(|c: char| c as u32 == 0x27) => 2 + c.len_utf8(),
            _ => 0,
        }
    } else {
        0
    }
}

/// The expression the last `let name =` in `code` binds, up to its `;`.
fn bound<'a>(name: &str, code: &'a str) -> Option<&'a str> {
    code.rmatch_indices("let ").find_map(|(i, m)| {
        let rest = &code[i + m.len()..];
        let rest = rest.strip_prefix("mut ").unwrap_or(rest).strip_prefix(name)?.trim_start();
        let rest = if rest.starts_with(':') { &rest[rest.find('=')?..] } else { rest };
        let e = rest.strip_prefix('=').filter(|r| !r.starts_with(['=', '>']))?.trim_start();
        split_top(e, ';').first().copied()
    })
}
