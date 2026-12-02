//! `docs/design/TOKENS.md` lists every design token with its value. This guard reads that page against the kit's
//! source, so the page cannot drift: a changed value, a token with no row and a row with no token each fail.
//! A table is checked when the line above it says how, `<!-- check: KIND -->`:
//!
//! - `theme`: every colour role of `Theme`, light and dark (`native/kit/src/theme.rs`).
//! - `theme-same`: the roles that share one value in both modes, all of them.
//! - `roles`: every `Role` constant (`native/kit/src/typeface.rs`): size, line, weight and face.
//! - `roles-same`: the roles that share one style, all of them.
//! - `mod FILE NAME`: every `pub const` of `pub mod NAME` in FILE.
//! - `consts`: a row cites a file and a constant, and its value is that constant's.
//! - `lines`: a row cites a file and a line of code, and the file holds that line.
//!
//! The brand's `tokens.json` lists the main colour roles and text styles too. Two more tests read those against the
//! same source, so the json cannot keep an older value.

use seq_guards::repo_root;
use std::collections::BTreeMap;
use std::path::Path;

const PAGE: &str = "docs/design/TOKENS.md";
const THEME: &str = "native/kit/src/theme.rs";
const TYPEFACE: &str = "native/kit/src/typeface.rs";
const JSON: &str = "docs/brand/concepts/good-company/tokens.json";

/// `typeface::line_of`'s code, comments dropped: [`line_of`] here mirrors it, so a change to one asks for the other.
const LINE_OF: &str = "let size = role.size.round() as u32; if role.mono { return match size { 0..=11 => 14.0, 12 => 16.0, _ => 20.0, }; } match size { 0..=12 => 16.0, 14 if role.weight == FontWeight::NORMAL => MESSAGE_LINE, 13 | 14 => 18.0, 15 => 24.0, 16 => 22.0, 17 => 24.0, n => (n as f32).max(28.0), }";

/// A colour as the page writes it: a hex, and an alpha of 1 unless it says "at N%".
type Colour = (u32, f64);

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap_or_default()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A cell without its code ticks.
fn bare(s: &str) -> String {
    s.replace('`', "").trim().to_string()
}

fn float(s: &str) -> Option<f64> {
    s.trim().trim_end_matches('.').parse().ok()
}

/// A number as the page writes it: `10.0` is "10", `0.85` is "0.85".
fn num(v: f64) -> String {
    format!("{v}")
}

fn hex6(s: &str) -> Option<u32> {
    let s = s.trim();
    let digits = s.strip_prefix("0x").or_else(|| s.strip_prefix('#'))?;
    if digits.len() != 6 {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

fn show(c: Colour) -> String {
    if c.1 == 1.0 {
        format!("#{:06x}", c.0)
    } else {
        format!("#{:06x} at {}%", c.0, num((c.1 * 1000.0).round() / 10.0))
    }
}

fn page_colour(cell: &str) -> Option<Colour> {
    let cell = bare(cell);
    match cell.split_once(" at ") {
        Some((hex, alpha)) => Some((hex6(hex)?, float(alpha.trim().strip_suffix('%')?)? / 100.0)),
        None => Some((hex6(&cell)?, 1.0)),
    }
}

/// The text between `from` and the next `to`.
fn between<'a>(src: &'a str, from: &str, to: &str) -> Result<&'a str, String> {
    let at = src
        .find(from)
        .ok_or_else(|| format!("the source has no `{from}`"))?
        + from.len();
    let end = src[at..]
        .find(to)
        .ok_or_else(|| format!("`{from}` never closes"))?;
    Ok(&src[at..at + end])
}

fn unread(expr: &str) -> String {
    format!("token_map cannot read the colour `{expr}`: teach `colour` this form")
}

/// The value of one colour expression of `theme.rs`: `hex(0x141414)`, a local name, a local closure over a base
/// colour (`ink(0.06)`), a grey (`hsla(0., 0., 1., 0.16)`) or a colour at an alpha (`Hsla { a: 0.15, ..hex(..) }`).
fn colour(expr: &str, local: &BTreeMap<String, Colour>) -> Result<Colour, String> {
    let e = expr.trim();
    if let Some(c) = local.get(e) {
        return Ok(*c);
    }
    if let Some(rest) = e.strip_prefix("Hsla { a:") {
        let (alpha, base) = rest.split_once(", ..").ok_or_else(|| unread(e))?;
        let base = base.trim().strip_suffix('}').ok_or_else(|| unread(e))?;
        return Ok((
            colour(base, local)?.0,
            float(alpha).ok_or_else(|| unread(e))?,
        ));
    }
    let (name, args) = e
        .strip_suffix(')')
        .and_then(|r| r.split_once('('))
        .ok_or_else(|| unread(e))?;
    match name {
        "hex" => hex6(args).map(|v| (v, 1.0)).ok_or_else(|| unread(e)),
        "hsla" => {
            let p: Vec<f64> = args.split(',').filter_map(float).collect();
            if p.len() != 4 || p[1] != 0.0 {
                return Err(unread(e));
            }
            let v = (p[2] * 255.0).round() as u32;
            Ok(((v << 16) | (v << 8) | v, p[3]))
        }
        _ => match (local.get(name), float(args)) {
            (Some(base), Some(alpha)) => Ok((base.0, alpha)),
            _ => Err(unread(e)),
        },
    }
}

/// The colours `Theme::light()` or `Theme::dark()` sets, by field.
fn mode(src: &str, name: &str) -> Result<BTreeMap<String, Colour>, String> {
    let body = between(src, &format!("pub fn {name}() -> Self {{"), "\n    }\n")?;
    let (lets, fields) = body
        .split_once("\n        Self {\n")
        .ok_or_else(|| format!("Theme::{name}() builds no `Self`"))?;
    let mut local: BTreeMap<String, Colour> = BTreeMap::new();
    for l in lets.lines().map(str::trim) {
        let Some((names, value)) = l
            .strip_prefix("let ")
            .and_then(|r| r.strip_suffix(';'))
            .and_then(|r| r.split_once(" = "))
        else {
            continue;
        };
        if let Some(base) = value
            .strip_prefix("|a: f32| Hsla { a, ..")
            .and_then(|v| v.strip_suffix(" }"))
        {
            let c = colour(base, &local)?;
            local.insert(names.to_string(), c);
        } else if let (Some(names), Some(values)) = (
            names.strip_prefix('(').and_then(|n| n.strip_suffix(')')),
            value.strip_prefix('(').and_then(|v| v.strip_suffix(')')),
        ) {
            for (n, v) in names.split(", ").zip(values.split(", ")) {
                let c = colour(v, &local)?;
                local.insert(n.to_string(), c);
            }
        }
    }
    let mut out = BTreeMap::new();
    for l in fields.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("//") || l == "}" {
            continue;
        }
        let Some((field, expr)) = l.strip_suffix(',').and_then(|r| r.split_once(": ")) else {
            return Err(format!("Theme::{name}(): token_map cannot read `{l}`"));
        };
        if field != "mode" {
            out.insert(field.to_string(), colour(expr, &local)?);
        }
    }
    Ok(out)
}

/// Every colour role of `Theme` with its light and its dark value.
fn theme(src: &str) -> Result<Vec<(String, Colour, Colour)>, String> {
    let (light, dark) = (mode(src, "light")?, mode(src, "dark")?);
    let mut out = vec![];
    for l in between(src, "pub struct Theme {", "\n}")?.lines() {
        let Some(field) = l
            .trim()
            .strip_prefix("pub ")
            .and_then(|r| r.strip_suffix(": Hsla,"))
        else {
            continue;
        };
        let in_light = *light
            .get(field)
            .ok_or_else(|| format!("Theme::light() sets no `{field}`"))?;
        let in_dark = *dark
            .get(field)
            .ok_or_else(|| format!("Theme::dark() sets no `{field}`"))?;
        out.push((field.to_string(), in_light, in_dark));
    }
    Ok(out)
}

/// Every `const NAME: T = RHS;` of `src`, in order, as (NAME, RHS).
fn consts(src: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for part in src.split("const ").skip(1) {
        let Some((head, rest)) = part.split_once(" = ") else {
            continue;
        };
        let Some((name, _)) = head.split_once(':') else {
            continue;
        };
        if name.is_empty() || name.contains(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            continue;
        }
        out.push((
            name.to_string(),
            squash(rest.split(';').next().unwrap_or_default()),
        ));
    }
    out
}

/// A constant's right-hand side as the page writes it: `Ease::ms(120, Curve::EaseOut)` is "120" and "EaseOut",
/// `Duration::from_secs(15)` is "15000", `0x0b63bd` is "#0b63bd", and a constant of `known` stands for its own value.
fn atoms(rhs: &str, known: &[(String, String)]) -> Vec<String> {
    let secs = rhs.starts_with("Duration::from_secs(");
    let inner = match (rhs.find('('), rhs.rfind(')')) {
        (Some(a), Some(b)) if a < b => &rhs[a + 1..b],
        _ => rhs,
    };
    let mut out = vec![];
    for arg in inner.split(',').map(str::trim) {
        let arg = arg.strip_prefix("Curve::").unwrap_or(arg);
        if arg.starts_with("0x") {
            out.push(hex6(arg).map_or(arg.to_string(), |v| format!("#{v:06x}")));
        } else if let Some(v) = float(arg) {
            out.push(num(if secs { v * 1000.0 } else { v }));
        } else if let Some((_, alias)) = known.iter().find(|(n, r)| n == arg && r != rhs) {
            out.extend(atoms(alias, known));
        } else {
            out.push(arg.to_string());
        }
    }
    out
}

/// The `pub const`s of `pub mod NAME { .. }`, each with its values.
fn module(src: &str, name: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let raw = consts(between(src, &format!("pub mod {name} {{"), "\n}\n")?);
    Ok(raw
        .iter()
        .map(|(n, rhs)| (n.clone(), atoms(rhs, &raw)))
        .collect())
}

/// `typeface::line_of`, mirrored ([`LINE_OF`]): the line a role's text sets.
fn line_of(size: f64, weight: f64, mono: bool, message_line: f64) -> f64 {
    let s = size.round() as u32;
    if mono {
        return match s {
            0..=11 => 14.0,
            12 => 16.0,
            _ => 20.0,
        };
    }
    match s {
        0..=12 => 16.0,
        14 if weight == 400.0 => message_line,
        13 | 14 => 18.0,
        15 => 24.0,
        16 => 22.0,
        17 => 24.0,
        n => f64::from(n).max(28.0),
    }
}

/// One `Role` constant as (size, weight, mono).
fn role(name: &str, raw: &[(String, String)], ui_weight: f64) -> Result<(f64, f64, bool), String> {
    let cannot = || format!("type: token_map cannot read `Role::{name}`");
    let rhs = &raw.iter().find(|(n, _)| n == name).ok_or_else(cannot)?.1;
    let weight = |w: &str| match w.trim() {
        "UI_WEIGHT" => Ok(ui_weight),
        "FontWeight::NORMAL" => Ok(400.0),
        "FontWeight::MEDIUM" => Ok(500.0),
        "FontWeight::SEMIBOLD" => Ok(600.0),
        other => Err(format!(
            "type: `Role::{name}` has the weight `{other}`, which token_map does not know"
        )),
    };
    if let Some(alias) = rhs.strip_prefix("Role::") {
        return role(alias, raw, ui_weight);
    }
    if let Some((size, w)) = rhs
        .strip_prefix("role(")
        .and_then(|r| r.strip_suffix(')'))
        .and_then(|r| r.split_once(", "))
    {
        return Ok((float(size).ok_or_else(cannot)?, weight(w)?, false));
    }
    let body = rhs
        .strip_prefix("Role {")
        .and_then(|r| r.strip_suffix('}'))
        .ok_or_else(cannot)?;
    let field = |key: &str| {
        body.split(',')
            .find_map(|p| p.trim().strip_prefix(key).map(str::trim))
    };
    let size = field("size:").and_then(float).ok_or_else(cannot)?;
    Ok((
        size,
        weight(field("weight:").ok_or_else(cannot)?)?,
        field("mono:") == Some("true"),
    ))
}

/// Every `Role` constant as the page writes it: (name, "size / line", weight, face).
fn roles(src: &str) -> Result<Vec<(String, String, String, String)>, String> {
    let code: Vec<&str> = between(src, "pub fn line_of(role: Role) -> f32 {", "\n}\n")?
        .lines()
        .filter(|l| !l.trim().starts_with("//"))
        .collect();
    if squash(&code.join("\n")) != LINE_OF {
        return Err("type: `typeface::line_of` changed: mirror it in token_map's `line_of` and `LINE_OF`, then check the page's lines".to_string());
    }
    let all = consts(src);
    let number = |name: &str| {
        all.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, rhs)| float(atoms(rhs, &[]).first()?))
            .ok_or_else(|| format!("type: typeface.rs has no `{name}`"))
    };
    let (ui_weight, display_from, message_line) = (
        number("UI_WEIGHT")?,
        number("DISPLAY_FROM")?,
        number("MESSAGE_LINE")?,
    );
    let mut raw: Vec<(String, String)> = vec![];
    for part in between(src, "impl Role {", "\n}\n")?
        .split("pub const ")
        .skip(1)
    {
        if let Some((name, rest)) = part.split_once(": Role = ") {
            raw.push((
                name.trim().to_string(),
                squash(rest.split(';').next().unwrap_or_default()),
            ));
        }
    }
    let mut out = vec![];
    for (name, _) in &raw {
        let (size, weight, mono) = role(name, &raw, ui_weight)?;
        let face = if mono {
            "Geist Mono"
        } else if size >= display_from {
            "Funnel Display"
        } else {
            "Inter"
        };
        out.push((
            name.clone(),
            format!(
                "{} / {}",
                num(size),
                num(line_of(size, weight, mono, message_line))
            ),
            num(weight),
            face.to_string(),
        ));
    }
    Ok(out)
}

struct Table {
    kind: String,
    rows: Vec<Vec<String>>,
}

/// A table row's cells. `\|` is a bar inside a cell.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim().replace("\\|", "\u{1}");
    let inner = line.strip_prefix('|').unwrap_or(&line);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner
        .split('|')
        .map(|c| c.trim().replace('\u{1}', "|"))
        .collect()
}

/// The page's checked tables: each `<!-- check: KIND -->` line and the rows of the table under it.
fn tables(page: &str) -> Vec<Table> {
    let lines: Vec<&str> = page.lines().collect();
    let mut out = vec![];
    for (i, l) in lines.iter().enumerate() {
        let Some(kind) = l
            .trim()
            .strip_prefix("<!-- check:")
            .and_then(|r| r.strip_suffix("-->"))
        else {
            continue;
        };
        let rows = lines[i + 1..]
            .iter()
            .take_while(|l| l.starts_with('|'))
            .skip(2)
            .map(|l| cells(l))
            .collect();
        out.push(Table {
            kind: kind.trim().to_string(),
            rows,
        });
    }
    out
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// What differs between the names that share one value in the code and the rows of a `-same` table, whose last cell
/// is the names.
fn shared(family: &str, values: Vec<(String, String)>, rows: &[&Vec<String>]) -> Vec<String> {
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (value, name) in values {
        by.entry(value).or_default().push(name);
    }
    let mut code: Vec<Vec<String>> = by
        .into_values()
        .filter(|g| g.len() > 1)
        .map(sorted)
        .collect();
    let mut page: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            sorted(
                bare(r.last().map_or("", |c| c.as_str()))
                    .split(", ")
                    .map(str::to_string)
                    .collect(),
            )
        })
        .collect();
    code.sort();
    page.sort();
    if code == page {
        vec![]
    } else {
        vec![format!(
            "{family}: the roles that share one value are {code:?}; the page lists {page:?}"
        )]
    }
}

/// The checks a table can ask for, beside `mod FILE NAME`. The page has at least one table of each.
const KINDS: [&str; 6] = [
    "theme",
    "theme-same",
    "roles",
    "roles-same",
    "consts",
    "lines",
];

/// The rows of every table of one kind.
fn rows_of<'a>(all: &'a [Table], kind: &str) -> Vec<&'a Vec<String>> {
    all.iter()
        .filter(|t| t.kind == kind)
        .flat_map(|t| t.rows.iter())
        .collect()
}

/// Every place `page` and the code under `root` disagree.
fn problems(page: &str, root: &Path) -> Vec<String> {
    let mut bad = vec![];
    let all = tables(page);
    let of = |kind: &str| rows_of(&all, kind);
    for t in &all {
        let known = KINDS.contains(&t.kind.as_str()) || t.kind.starts_with("mod ");
        if !known {
            bad.push(format!(
                "`<!-- check: {} -->` is not a check token_map knows",
                t.kind
            ));
        } else if t.rows.is_empty() {
            bad.push(format!(
                "`<!-- check: {} -->` has no table under it",
                t.kind
            ));
        }
    }
    for kind in KINDS {
        if of(kind).is_empty() {
            bad.push(format!("the page has no `<!-- check: {kind} -->` table"));
        }
    }

    match theme(&read(root, THEME)) {
        Err(e) => bad.push(e),
        Ok(code) => {
            let rows = of("theme");
            for (name, light, dark) in &code {
                let Some(row) = rows.iter().find(|r| bare(&r[0]) == *name) else {
                    bad.push(format!("colour: `{name}` has no row"));
                    continue;
                };
                for (which, cell, want) in
                    [("light", row.get(1), *light), ("dark", row.get(2), *dark)]
                {
                    let same = cell
                        .and_then(|c| page_colour(c))
                        .is_some_and(|got| got.0 == want.0 && (got.1 - want.1).abs() < 0.0005);
                    if !same {
                        bad.push(format!(
                            "colour: `{name}` is {} in {which}; the page says {}",
                            show(want),
                            cell.map_or("nothing", |c| c.as_str())
                        ));
                    }
                }
            }
            for row in &rows {
                if !code.iter().any(|(n, ..)| *n == bare(&row[0])) {
                    bad.push(format!(
                        "colour: the page lists `{}`, which `Theme` does not have",
                        bare(&row[0])
                    ));
                }
            }
            let values = code
                .iter()
                .map(|(n, l, d)| (format!("{} {}", show(*l), show(*d)), n.clone()))
                .collect();
            bad.extend(shared("colour", values, &of("theme-same")));
        }
    }

    match roles(&read(root, TYPEFACE)) {
        Err(e) => bad.push(e),
        Ok(code) => {
            let rows = of("roles");
            for (name, size_line, weight, face) in &code {
                let Some(row) = rows.iter().find(|r| bare(&r[0]) == *name) else {
                    bad.push(format!("type: `{name}` has no row"));
                    continue;
                };
                let got: Vec<String> = row.iter().skip(1).take(3).map(|c| bare(c)).collect();
                if got != [size_line.clone(), weight.clone(), face.clone()] {
                    bad.push(format!(
                        "type: `{name}` is {size_line}, {weight}, {face}; the page says {}",
                        got.join(", ")
                    ));
                }
            }
            for row in &rows {
                if !code.iter().any(|(n, ..)| *n == bare(&row[0])) {
                    bad.push(format!(
                        "type: the page lists `{}`, which is not a `Role`",
                        bare(&row[0])
                    ));
                }
            }
            let values = code
                .iter()
                .map(|(n, s, w, f)| (format!("{s} {w} {f}"), n.clone()))
                .collect();
            bad.extend(shared("type", values, &of("roles-same")));
        }
    }

    for t in all.iter().filter(|t| t.kind.starts_with("mod ")) {
        let mut words = t.kind.split_whitespace().skip(1);
        let (Some(file), Some(name)) = (words.next(), words.next()) else {
            bad.push(format!(
                "`<!-- check: {} -->` names no file and module",
                t.kind
            ));
            continue;
        };
        let code = match module(&read(root, file), name) {
            Ok(code) => code,
            Err(e) => {
                bad.push(format!("`{file}`: {e}"));
                continue;
            }
        };
        for (n, values) in &code {
            let Some(row) = t.rows.iter().find(|r| bare(&r[0]) == *n) else {
                bad.push(format!("`{name}::{n}` has no row"));
                continue;
            };
            let got: Vec<String> = row
                .iter()
                .skip(1)
                .take(values.len())
                .map(|c| bare(c))
                .collect();
            if got != *values {
                bad.push(format!(
                    "`{name}::{n}` is {}; the page says {}",
                    values.join(", "),
                    got.join(", ")
                ));
            }
        }
        for row in &t.rows {
            if !code.iter().any(|(n, _)| *n == bare(&row[0])) {
                bad.push(format!(
                    "the page lists `{name}::{}`, which `{file}` does not have",
                    bare(&row[0])
                ));
            }
        }
    }

    for row in of("consts") {
        let cited = bare(row.get(2).map_or("", |c| c.as_str()));
        let mut words = cited.split_whitespace();
        let (Some(file), Some(name)) = (words.next(), words.next()) else {
            bad.push(format!("the row `{}` cites no file and constant", row[0]));
            continue;
        };
        let said = bare(row.get(1).map_or("", |c| c.as_str()));
        match consts(&read(root, file)).iter().find(|(n, _)| n == name) {
            None => bad.push(format!("`{file}` has no constant `{name}`")),
            Some((_, rhs)) => {
                let code = atoms(rhs, &[]);
                if code != [said.clone()] {
                    bad.push(format!(
                        "`{file}` `{name}` is {}; the page says {said}",
                        code.join(", ")
                    ));
                }
            }
        }
    }

    for row in of("lines") {
        let cited = row
            .iter()
            .position(|c| bare(c).starts_with("native/") || bare(c).starts_with("crates/"));
        let (Some(file), Some(code)) = (
            cited.map(|i| bare(&row[i])),
            cited.and_then(|i| row.get(i + 1)).map(|c| bare(c)),
        ) else {
            bad.push(format!("the row `{}` cites no file and line", row[0]));
            continue;
        };
        if code.is_empty() || !squash(&read(root, &file)).contains(&squash(&code)) {
            bad.push(format!("`{file}` does not hold the line `{code}`"));
        }
    }
    bad
}

#[test]
fn the_token_page_says_what_the_code_says() {
    let root = repo_root();
    let page = read(&root, PAGE);
    // Controls: each planted drift is caught, and named. (what the page says, what it is changed to, what the
    // problem names)
    let planted = [
        ("| `bg` | `#ffffff` |", "| `bg` | `#fffffe` |", "`bg`"),
        (
            "| `text1` | `#141414` | `#f5f5f5` |",
            "| `text1` | `#141414` | `#f5f5f4` |",
            "`text1`",
        ),
        (
            "| `hairline` | `#141414 at 6%` |",
            "| `hairline` | `#141414 at 8%` |",
            "`hairline`",
        ),
        (
            "| `bg` | `#ffffff` |",
            "| `made_up` | `#000000` | `#000000` | A role nobody has. |\n| `bg` | `#ffffff` |",
            "`made_up`",
        ),
        ("`ok`, `ok_dot`", "`ok`", "share one value"),
        (
            "| `NAME` | 14 / 18 | 500 |",
            "| `NAME` | 14 / 18 | 600 |",
            "`NAME`",
        ),
        (
            "| `MESSAGE` | 14 / 20 |",
            "| `MESSAGE` | 14 / 18 |",
            "`MESSAGE`",
        ),
        ("| `sp_4` | 8 |", "| `sp_44` | 8 |", "`sp::sp_4` has no row"),
        (
            "| `HOVER` | 120 | EaseOut |",
            "| `HOVER` | 121 | EaseOut |",
            "`ease::HOVER`",
        ),
        (
            "| `HOVER` | 120 | EaseOut |",
            "| `HOVER` | 120 | Soft |",
            "`ease::HOVER`",
        ),
        ("| Top bar | 56 |", "| Top bar | 57 |", "`HEADER_H`"),
        (
            "`PillSize::Small => 28.0,`",
            "`PillSize::Small => 29.0,`",
            "29.0",
        ),
        (
            "<!-- check: theme-same -->",
            "<!-- check: colours -->",
            "not a check",
        ),
    ];
    for (says, changed, names) in planted {
        assert!(page.contains(says), "control: the page says {says:?}");
        let found = problems(&page.replacen(says, changed, 1), &root);
        assert!(
            found.iter().any(|p| p.contains(names)),
            "control: {says:?} changed to {changed:?} is caught: {found:#?}"
        );
    }
    let found = problems(&page, &root);
    assert!(
        found.is_empty(),
        "{PAGE} and the code disagree. Change the page to say what the code says:\n{}",
        found.join("\n")
    );
}

/// A role of the json's `colour.roles` and the `Theme` role it is.
const JSON_ROLES: [(&str, &str); 13] = [
    ("ground", "bg"),
    ("sidebar", "sidebar"),
    ("grey", "fill"),
    ("selected", "selected"),
    ("text", "text1"),
    ("text2", "text2"),
    ("text3", "text3"),
    ("link", "primary"),
    ("ok", "ok"),
    ("warn", "warn"),
    ("bad", "bad"),
    ("hairline", "hairline"),
    ("border", "border_card"),
];

/// A colour of the json's `colour.core`, and the role and mode that draw it.
const JSON_CORE: [(&str, &str, bool); 6] = [
    ("ink", "text1", false),
    ("paper", "bg", false),
    ("grey", "fill", false),
    ("skyDeep", "primary", false),
    ("night", "bg", true),
    ("sky", "primary", true),
];

/// The `"key": "value"` lines of the object at `path` in the json. Read as text: this crate has no parser, and the
/// objects it reads hold no object of their own.
fn json_object(src: &str, path: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut at = src;
    for key in path {
        at = at
            .split_once(&format!("\"{key}\": {{"))
            .ok_or_else(|| format!("{JSON} has no `{}`", path.join(".")))?
            .1;
    }
    let body = at.split_once('}').map_or(at, |(body, _)| body);
    Ok(body
        .lines()
        .filter_map(|l| {
            let (k, v) = l.trim().trim_end_matches(',').split_once(": ")?;
            Some((
                k.trim_matches('"').to_string(),
                v.trim_matches('"').to_string(),
            ))
        })
        .collect())
}

/// A colour as the json writes it: a hex, or "ink at 6%" and "white at 7%".
fn json_colour(v: &str, ink: u32) -> Option<Colour> {
    match v.split_once(" at ") {
        Some((base, alpha)) => {
            let base = match base {
                "ink" => ink,
                "white" => 0xffffff,
                _ => return None,
            };
            Some((base, float(alpha.strip_suffix('%')?)? / 100.0))
        }
        None => Some((hex6(v)?, 1.0)),
    }
}

fn same(a: Colour, b: Colour) -> bool {
    a.0 == b.0 && (a.1 - b.1).abs() < 0.0005
}

/// Every colour the brand's json and the theme disagree on.
fn json_problems(json: &str, root: &Path) -> Vec<String> {
    let src = read(root, THEME);
    let code = match theme(&src) {
        Ok(code) => code,
        Err(e) => return vec![e],
    };
    let of = |role: &str, dark: bool| {
        code.iter()
            .find(|(n, ..)| n == role)
            .map(|(_, l, d)| if dark { *d } else { *l })
    };
    let mut bad = vec![];
    if !json.contains("\"status\": \"adopted") {
        bad.push(format!(
            "{JSON}: `status` does not say adopted, and the app draws from these values"
        ));
    }
    let core = json_object(json, &["colour", "core"]).unwrap_or_else(|e| {
        bad.push(e);
        vec![]
    });
    let ink = core
        .iter()
        .find(|(k, _)| k == "ink")
        .and_then(|(_, v)| hex6(v))
        .unwrap_or(0);
    for (key, role, dark) in JSON_CORE {
        let said = core.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        let (Some(want), Some(said)) = (of(role, dark), said) else {
            bad.push(format!(
                "{JSON}: `colour.core` has no `{key}`, or `Theme` no `{role}`"
            ));
            continue;
        };
        if !json_colour(said, ink).is_some_and(|got| same(got, want)) {
            bad.push(format!(
                "{JSON}: `colour.core.{key}` is {said}; `{role}` is {}",
                show(want)
            ));
        }
    }
    let fills = consts(&src);
    for (mode, dark) in [("light", false), ("dark", true)] {
        let rows = match json_object(json, &["colour", "roles", mode]) {
            Ok(rows) => rows,
            Err(e) => {
                bad.push(e);
                continue;
            }
        };
        for (key, role) in JSON_ROLES {
            if !rows.iter().any(|(k, _)| k == key) {
                bad.push(format!(
                    "{JSON}: `colour.roles.{mode}` has no `{key}` (the theme's `{role}`)"
                ));
            }
        }
        for (key, said) in &rows {
            let want = if key == "approvalFill" {
                // Not a field: `Theme::approval_fill` draws ink, or white in dark, at one of two constants.
                let name = if dark {
                    "APPROVAL_FILL_DARK"
                } else {
                    "APPROVAL_FILL_LIGHT"
                };
                let alpha = fills
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, v)| float(v));
                alpha.map(|a| (if dark { 0xffffff } else { ink }, a))
            } else {
                let Some(&(_, role)) = JSON_ROLES.iter().find(|(k, _)| *k == key.as_str()) else {
                    bad.push(format!(
                        "{JSON}: `colour.roles.{mode}.{key}` is a role token_map does not know: add it to JSON_ROLES with the `Theme` role it is"
                    ));
                    continue;
                };
                of(role, dark)
            };
            let Some(want) = want else {
                bad.push(format!(
                    "{JSON}: the code has no value for `colour.roles.{mode}.{key}`"
                ));
                continue;
            };
            if !json_colour(said, ink).is_some_and(|got| same(got, want)) {
                bad.push(format!(
                    "{JSON}: `colour.roles.{mode}.{key}` is {said}; the code draws {}",
                    show(want)
                ));
            }
        }
    }
    bad
}

#[test]
fn the_brand_json_lists_the_colours_the_theme_draws() {
    let root = repo_root();
    let json = read(&root, JSON);
    // Controls: each planted drift is caught, and named. (what the json says, what it is changed to, what the problem
    // names)
    let planted = [
        (
            "\"hairline\": \"ink at 6%\"",
            "\"hairline\": \"ink at 8%\"",
            "roles.light.hairline",
        ),
        (
            "\"hairline\": \"white at 7%\"",
            "\"hairline\": \"white at 8%\"",
            "roles.dark.hairline",
        ),
        (
            "\"night\": \"#121212\"",
            "\"night\": \"#0c0c0c\"",
            "core.night",
        ),
        (
            "\"border\": \"#303030\"",
            "\"border\": \"white at 14%\"",
            "roles.dark.border",
        ),
        ("\"warn\": \"#a8560c\",", "", "has no `warn`"),
        (
            "\"ok\": \"#14753f\",",
            "\"ok\": \"#14753f\",\n        \"made_up\": \"#000000\",",
            "`colour.roles.light.made_up`",
        ),
        (
            "\"approvalFill\": \"ink at 3.5%\"",
            "\"approvalFill\": \"ink at 4%\"",
            "roles.light.approvalFill",
        ),
        (
            "\"status\": \"adopted",
            "\"status\": \"concept, not adopted",
            "`status`",
        ),
    ];
    for (says, changed, names) in planted {
        assert!(json.contains(says), "control: the json says {says:?}");
        let found = json_problems(&json.replacen(says, changed, 1), &root);
        assert!(
            found.iter().any(|p| p.contains(names)),
            "control: {says:?} changed to {changed:?} is caught: {found:#?}"
        );
    }
    let found = json_problems(&json, &root);
    assert!(
        found.is_empty(),
        "{JSON} and the theme disagree. Change the json to say what the code says:\n{}",
        found.join("\n")
    );
}

/// A line of the json's `type.product` and the `Role` it is.
const JSON_TYPE: [(&str, &str); 13] = [
    ("screenTitle", "NAME"),
    ("badgeName", "PAGE_HEAD"),
    ("message", "MESSAGE"),
    ("sender", "NAME"),
    ("pilotName", "NAME"),
    ("sidebarRow", "ROW"),
    ("workingLine", "WORKING"),
    ("button", "BUTTON"),
    ("mark", "MARK"),
    ("chip", "CONTROL"),
    ("meta", "META"),
    ("lastLine", "CAPTION"),
    ("code", "CODE"),
];

/// The lines of `type.product` that are not a role: its note, and two styles the kit has no role for.
const JSON_TYPE_UNCHECKED: [&str; 3] = ["note", "step", "label"];

/// Every text style the brand's json and the roles disagree on.
fn json_type_problems(json: &str, root: &Path) -> Vec<String> {
    let code = match roles(&read(root, TYPEFACE)) {
        Ok(code) => code,
        Err(e) => return vec![e],
    };
    let rows = match json_object(json, &["type", "product"]) {
        Ok(rows) => rows,
        Err(e) => return vec![e],
    };
    let mut bad = vec![];
    for (key, _) in JSON_TYPE {
        if !rows.iter().any(|(k, _)| k == key) {
            bad.push(format!("{JSON}: `type.product` has no `{key}`"));
        }
    }
    for (key, said) in &rows {
        if JSON_TYPE_UNCHECKED.contains(&key.as_str()) {
            continue;
        }
        let Some(&(_, role)) = JSON_TYPE.iter().find(|(k, _)| *k == key.as_str()) else {
            bad.push(format!(
                "{JSON}: `type.product.{key}` is a line token_map does not know: add it to JSON_TYPE with the `Role` it is"
            ));
            continue;
        };
        let Some((_, size_line, weight, face)) = code.iter().find(|(n, ..)| n == role) else {
            bad.push(format!(
                "`Role::{role}` is gone: `type.product.{key}` names it"
            ));
            continue;
        };
        // "14/18 Inter 500", then the colour it is drawn in.
        let want = format!("{} {face} {weight}", size_line.replace(' ', ""));
        if said != &want && !said.starts_with(&format!("{want} ")) {
            bad.push(format!(
                "{JSON}: `type.product.{key}` is {said}; `Role::{role}` is {want}"
            ));
        }
    }
    // The weights the reading face is drawn at.
    let listed = between(json, "\"type\": {", "\"mono\": {")
        .and_then(|text| between(text, "\"weights\": [", "]"))
        .map(|list| sorted(list.split(',').map(|w| w.trim().to_string()).collect()));
    let mut drawn: Vec<String> = code
        .iter()
        .filter(|(_, _, _, face)| face == "Inter")
        .map(|(_, _, weight, _)| weight.clone())
        .collect();
    drawn = sorted(drawn);
    drawn.dedup();
    match listed {
        Err(e) => bad.push(format!("{JSON}: `type.text.weights`: {e}")),
        Ok(listed) if listed != drawn => bad.push(format!(
            "{JSON}: `type.text.weights` is {listed:?}; the roles are drawn at {drawn:?}"
        )),
        Ok(_) => {}
    }
    bad
}

#[test]
fn the_brand_json_lists_the_text_styles_the_roles_draw() {
    let root = repo_root();
    let json = read(&root, JSON);
    // Controls: each planted drift is caught, and named. (what the json says, what it is changed to, what the problem
    // names)
    let planted = [
        (
            "\"sender\": \"14/18 Inter 500 text\"",
            "\"sender\": \"14/18 Inter 600 text\"",
            "type.product.sender",
        ),
        (
            "\"message\": \"14/20 Inter 400 text\"",
            "\"message\": \"14/18 Inter 400 text\"",
            "type.product.message",
        ),
        (
            "\"code\": \"13/20 Geist Mono 400 text\"",
            "\"code\": \"13/20 Inter 400 text\"",
            "type.product.code",
        ),
        ("\"meta\": \"12/16 Inter 400 text3\",", "", "has no `meta`"),
        (
            "\"meta\": \"12/16 Inter 400 text3\",",
            "\"meta\": \"12/16 Inter 400 text3\",\n      \"made_up\": \"12/16 Inter 400 text3\",",
            "`type.product.made_up`",
        ),
        ("        420,\n", "", "type.text.weights"),
    ];
    for (says, changed, names) in planted {
        assert!(json.contains(says), "control: the json says {says:?}");
        let found = json_type_problems(&json.replacen(says, changed, 1), &root);
        assert!(
            found.iter().any(|p| p.contains(names)),
            "control: {says:?} changed to {changed:?} is caught: {found:#?}"
        );
    }
    let found = json_type_problems(&json, &root);
    assert!(
        found.is_empty(),
        "{JSON} and the roles disagree. Change the json to say what the code says:\n{}",
        found.join("\n")
    );
}
