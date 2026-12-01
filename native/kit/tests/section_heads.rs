//! Section heads follow Reason (owner, Nov 30, asked whether the sidebar's heads should be raised for contrast: "follow
//! reason machines and go from there (i think sizing might also play factors here apart from just color)"). Reason draws
//! its heads in its third ink at two sizes, measured on its live app (`~/dev/lanes/reason-ref/live`, shots 02 and 07):
//! its section name over a list (the sidebar's "Reasons" and "Sessions", Search's groups) at 13 / 420, and its panel head
//! in a side pane (Details: "Computer", "Loops") at 14 / 420. Every label the app draws in the head ink is one of the
//! two, and every head role is drawn in the head ink. The set is read from the source, not listed here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Reason's two heads (size, weight): its section name and its panel head.
const REASON_HEADS: [(f32, f32); 2] = [(13.0, 420.0), (14.0, 420.0)];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("tests.rs")) {
            out.push(p);
        }
    }
}

/// `src` without its `#[cfg(test)]` items; a bodiless one (`#[cfg(test)] mod x;`) ends at its semicolon.
fn without_tests(src: &str) -> String {
    let mut out = String::new();
    let mut rest = src;
    while let Some(at) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let (open, semi) = (after.find('{'), after.find(';'));
        let Some(open) = open.filter(|o| semi.is_none_or(|s| *o < s)) else {
            rest = &after[semi.map_or(after.len(), |s| s + 1)..];
            continue;
        };
        let mut depth = 0usize;
        let mut close = after.len();
        for (i, c) in after[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &after[close..];
    }
    out.push_str(rest);
    out
}

/// The arguments of every three-argument `label(` call in `src` (not a method `.label(`, not `menu_label(`), with its
/// line.
fn label_calls(src: &str) -> Vec<(usize, Vec<String>)> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut from = 0;
    while let Some(at) = src[from..].find("label(") {
        let start = from + at;
        from = start + 6;
        let before = if start == 0 { b' ' } else { bytes[start - 1] };
        if before.is_ascii_alphanumeric() || before == b'_' || before == b'.' || src[..start].ends_with("fn ") {
            continue;
        }
        let (mut depth, mut args, mut cur, mut end, mut quoted, mut escaped) = (1usize, Vec::new(), String::new(), None, false, false);
        for (i, c) in src[from..].char_indices() {
            if quoted {
                cur.push(c);
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => quoted = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '"' => {
                    quoted = true;
                    cur.push(c);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(c);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                    cur.push(c);
                }
                ',' if depth == 1 => args.push(std::mem::take(&mut cur).trim().to_string()),
                _ => cur.push(c),
            }
        }
        if end.is_none() {
            continue;
        }
        if !cur.trim().is_empty() {
            args.push(cur.trim().to_string());
        }
        if args.len() == 3 {
            out.push((src[..start].lines().count(), args));
        }
    }
    out
}

/// A weight token's number.
fn weight(tok: &str) -> Option<f32> {
    let tok = tok.trim();
    let last = tok.rsplit("::").next().unwrap_or(tok);
    match last {
        "UI_WEIGHT" => Some(420.0),
        "NORMAL" => Some(400.0),
        "MEDIUM" => Some(500.0),
        "SEMIBOLD" => Some(600.0),
        "BOLD" => Some(700.0),
        _ => last.strip_prefix("FontWeight(").and_then(|n| n.trim_end_matches(')').parse().ok()),
    }
}

/// Every role the code names, each as what defines it: the kit's `pub const X: Role = ...` as `Role::X`, every other
/// `const X: Role = ...` and `let x = Role...` by its bare name.
fn definitions(files: &[(PathBuf, String)]) -> BTreeMap<String, String> {
    let mut defs = BTreeMap::new();
    for (path, src) in files {
        let kit = path.ends_with("kit/src/typeface.rs");
        for stmt in src.split(';') {
            let s = stmt.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            let s = s.trim();
            let Some(at) = [s.rfind("const "), s.rfind("let ")].into_iter().flatten().max() else { continue };
            let decl = &s[at..];
            let Some((lhs, rhs)) = decl.split_once('=') else { continue };
            let name = lhs.trim_start_matches("const ").trim_start_matches("let ").split(':').next().unwrap_or("").trim().to_string();
            let typed = lhs.contains(": Role");
            let rhs = rhs.trim().to_string();
            if name.is_empty() || !(typed || rhs.starts_with("Role")) {
                continue;
            }
            let public = s[..at].trim_end().ends_with("pub");
            let key = if kit && public { format!("Role::{name}") } else { name };
            defs.entry(key).or_insert(rhs);
        }
    }
    defs
}

/// A role token's (size, weight) and the kit role it is, following names to their definitions.
fn resolve(tok: &str, defs: &BTreeMap<String, String>, depth: usize) -> Option<((f32, f32), Option<String>)> {
    if depth > 8 {
        return None;
    }
    let tok = tok.trim();
    if let Some(args) = tok.strip_prefix("role(") {
        let (s, w) = args.trim_end_matches(')').split_once(',')?;
        return Some(((s.trim().parse().ok()?, weight(w)?), None));
    }
    if tok.starts_with("Role {") || tok.starts_with("Role{") {
        let body = tok.split_once('{')?.1.trim_end_matches('}');
        let field = |f: &str| body.split(',').find_map(|p| p.trim().strip_prefix(f).map(|v| v.trim_start_matches(':').trim().to_string()));
        let base = body.split(',').find_map(|p| p.trim().strip_prefix("..").map(str::to_string));
        let from = base.as_deref().and_then(|b| resolve(b, defs, depth + 1));
        let size = field("size").and_then(|s| s.trim_end_matches(".0").parse::<f32>().ok()).or(from.as_ref().map(|f| f.0 .0))?;
        let w = field("weight").and_then(|w| weight(&w)).or(from.as_ref().map(|f| f.0 .1))?;
        return Some(((size, w), None));
    }
    let parts: Vec<&str> = tok.split("::").collect();
    let last = parts.last()?.trim();
    let key = if parts.len() >= 2 && parts[parts.len() - 2].trim() == "Role" { format!("Role::{last}") } else { last.to_string() };
    let def = defs.get(&key)?;
    let (sw, kit) = resolve(def, defs, depth + 1)?;
    Some((sw, kit.or_else(|| key.strip_prefix("Role::").map(str::to_string))))
}

/// The kit roles a head draws in: the ones whose type is one of Reason's heads.
fn head_roles(defs: &BTreeMap<String, String>) -> Vec<String> {
    defs.keys()
        .filter_map(|k| k.strip_prefix("Role::"))
        .filter(|k| k.contains("HEAD") && resolve(&format!("Role::{k}"), defs, 0).is_some_and(|(sw, _)| REASON_HEADS.contains(&sw)))
        .map(str::to_string)
        .collect()
}

/// Whether `ink` calls the kit's head ink (`head_ink(..)`, any path), not another function ending in the name.
fn calls_head_ink(ink: &str) -> bool {
    ink.match_indices("head_ink(").any(|(at, _)| !ink[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

/// Each head drawn in `src` (its tests left out) that is not one of Reason's heads in the head ink.
fn offences(file: &str, src: &str, defs: &BTreeMap<String, String>, heads: &[String], found: &mut usize) -> Vec<String> {
    let mut out = Vec::new();
    // The file's own names first: a `let` or a private const shadows one of the same name elsewhere.
    let mut defs = defs.clone();
    defs.extend(definitions(&[(PathBuf::from(file), src.to_string())]).into_iter().filter(|(k, _)| !k.starts_with("Role::")));
    let defs = &defs;
    for (line, args) in label_calls(&without_tests(src)) {
        let (role, ink) = (&args[1], &args[2]);
        let in_head_ink = calls_head_ink(ink);
        let r = resolve(role, defs, 0);
        let head_role = r.as_ref().and_then(|(_, k)| k.clone()).is_some_and(|k| heads.contains(&k));
        if !in_head_ink && !head_role {
            continue;
        }
        *found += 1;
        let at = format!("{file}:{line}: label(.., {role}, {ink})");
        match r {
            None => out.push(format!("{at}: its role does not resolve")),
            Some((sw, _)) if !REASON_HEADS.contains(&sw) => out.push(format!("{at}: drawn at {sw:?}, Reason's heads are {REASON_HEADS:?}")),
            Some(_) if !head_role => out.push(format!("{at}: a head in the head ink is not on a kit head role ({heads:?})")),
            Some(_) if !in_head_ink => out.push(format!("{at}: a head role is drawn off the head ink")),
            _ => {}
        }
    }
    out
}

fn tree() -> Vec<(PathBuf, String)> {
    let mut paths = Vec::new();
    for c in ["kit", "shell", "scenes", "app", "surfaces", "data"] {
        sources(&root().join("native").join(c).join("src"), &mut paths);
    }
    paths.sort();
    paths.into_iter().map(|p| { let s = std::fs::read_to_string(&p).unwrap(); (p, s) }).collect()
}

#[test]
fn every_section_head_is_one_of_reasons_heads_in_the_head_ink() {
    let files = tree();
    let defs = definitions(&files);
    let heads = head_roles(&defs);
    assert!(!heads.is_empty(), "the kit names Reason's heads: {:?}", defs.keys().filter(|k| k.starts_with("Role::")).collect::<Vec<_>>());
    let (mut found, mut bad, mut where_) = (0usize, Vec::new(), std::collections::BTreeSet::new());
    for (path, src) in &files {
        let file = path.strip_prefix(root().join("native")).unwrap().to_string_lossy().replace('\\', "/");
        let before = found;
        bad.extend(offences(&file, src, &defs, &heads, &mut found));
        if found > before {
            where_.insert(file.split('/').next().unwrap_or("").to_string());
        }
    }
    assert!(bad.is_empty(), "section heads off Reason's:\n{}", bad.join("\n"));
    // The set is the code's own: heads in the shell's sidebar, the kit's lists and the scenes' panes.
    assert!(["kit", "shell", "scenes"].iter().all(|c| where_.contains(*c)), "heads found in {where_:?} ({found} in all)");

    // Planted controls, through the same scan: a 12 head in the head ink, a head role off it, a 12 role named a head;
    // and a head as Reason draws it passes.
    let plant = |src: &str| offences("plant.rs", src, &defs, &heads, &mut 0);
    assert_eq!(plant("fn f() { d.child(label(group, Role::LABEL, head_ink(&t))) }").len(), 1, "a 12-px head is caught");
    assert_eq!(plant(&format!("fn f() {{ d.child(label(group, Role::{}, t.text3)) }}", heads[0])).len(), 1, "a head off the head ink is caught");
    assert_eq!(plant("const MINE: Role = Role { size: 12.0, ..Role::LABEL };\nfn f() { label(g, MINE, nova_kit::typeface::head_ink(t)) }").len(), 1, "an alias is followed");
    assert!(plant(&format!("fn f() {{ d.child(label(group, Role::{}, head_ink(&t))) }}", heads[0])).is_empty(), "Reason's head passes");
    assert!(plant("fn f() { d.child(label(n.to_string(), Role::META, t.text3)) }").is_empty(), "meta is not a head");
    assert!(plant("fn f() { d.child(label(n.to_string(), Role::META, card_head_ink(t))) }").is_empty(), "another ink of the name is not the head ink");
}
