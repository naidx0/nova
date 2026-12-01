//! One choice, one look (walk r6 audit, gap 11: "switching a view looks different on every page"). Switching a view, or
//! picking one value of a few, is floating pills (owner, Nov 30 walk r6): no track, the chosen item a filled pill.
//! Narrowing a list is a row of chips. Every view switch in the native source is found in the code, built with the same
//! builder calls, drawn, and read back from the painted quads: a track or an underline fails it.

use std::path::{Path, PathBuf};

use gpui::{div, AnyElement, App, Bounds, Context, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Render, SharedString, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::Segmented;
use nova_kit::theme::{ActiveTheme, Mode};

type Build = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Host(Build);

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().p(gpui::px(20.)).flex().flex_col().items_start().child((self.0)(window, cx))
    }
}

fn draw(cx: &mut TestAppContext, mode: Mode, build: Build) -> &mut VisualTestContext {
    cx.update(|cx| {
        cx.set_global(nova_kit::theme::Theme::for_mode(mode));
        cx.set_reduce_motion(true);
    });
    let (_, vcx) = cx.add_window_view(move |_, _| Host(build));
    for _ in 0..2 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    vcx.run_until_parked();
    vcx
}

fn named(cx: &mut VisualTestContext, name: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(name.into_boxed_str()))
}

/// A painted quad in window pixels: its box, its solid fill, its border colour and width, and its top-left radius.
#[derive(Debug, Clone, Copy)]
struct Paint {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: Option<Hsla>,
    edge: Hsla,
    edge_w: f32,
    r: f32,
}

fn quads(cx: &mut VisualTestContext) -> Vec<Paint> {
    cx.update(|w, _| {
        let s = w.scale_factor();
        w.painted_quads()
            .iter()
            .map(|q| Paint {
                x: q.bounds.origin.x.0 / s,
                y: q.bounds.origin.y.0 / s,
                w: q.bounds.size.width.0 / s,
                h: q.bounds.size.height.0 / s,
                fill: q.background.as_solid().filter(|c| c.a > 0.0),
                edge: q.border_color,
                edge_w: q.border_widths.top.0 / s,
                r: q.corner_radii.top_left.0 / s,
            })
            .collect()
    })
}

fn same(a: Hsla, b: Hsla) -> bool {
    (a.h - b.h).abs() < 1e-3 && (a.s - b.s).abs() < 1e-3 && (a.l - b.l).abs() < 1e-3 && (a.a - b.a).abs() < 1e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn holds(p: &Paint, b: &Bounds<Pixels>) -> bool {
    p.x <= f32::from(b.left()) + 0.6 && p.y <= f32::from(b.top()) + 0.6 && p.x + p.w >= f32::from(b.right()) - 0.6 && p.y + p.h >= f32::from(b.bottom()) - 0.6
}

/// The floating pills, as painted. Contract change (owner, Nov 30 walk r6, on Details | Library: "I don't even mind
/// like the floating hills like you know without the kind of the surrounding things around it... make sure everything
/// is uniform and actually get consistent"): no grey track around the segments, which this test used to require; the
/// chosen one a filled pill on the kit's `pill` grey with no outline; never an underline. Every segment keeps the old
/// thumb's height, so no hit area shrank.
fn draws_floating_pills(cx: &mut VisualTestContext, id: &str, n: usize) -> Result<(), String> {
    let t = cx.update(|_, cx| cx.theme().clone());
    let thumb = named(cx, format!("{id}-glide")).ok_or("no chosen item drawn")?;
    let painted = quads(cx);
    let fill = |p: &Paint, c: Hsla| p.fill.is_some_and(|f| same(f, c));
    let thumb_quad = painted
        .iter()
        .find(|p| near(p.x, f32::from(thumb.left())) && near(p.y, f32::from(thumb.top())) && near(p.w, f32::from(thumb.size.width)) && near(p.h, f32::from(thumb.size.height)))
        .ok_or("the chosen item paints nothing")?;
    if !fill(thumb_quad, t.pill) || !near(thumb_quad.r, thumb_quad.h / 2.0) || thumb_quad.edge_w > 0.0 {
        return Err(format!("the chosen item is not a filled pill on the pill grey: {thumb_quad:?}"));
    }
    if let Some(track) = painted.iter().find(|p| p.fill.is_some() && p.h > thumb_quad.h + 0.6 && holds(p, &thumb)) {
        return Err(format!("a track is drawn around the chosen item: {track:?}"));
    }
    for i in 0..n {
        let seg = named(cx, format!("{id}-seg{i}")).ok_or_else(|| format!("segment {i} not drawn"))?;
        if !near(f32::from(seg.size.height), thumb_quad.h) || f32::from(seg.size.width) < 24.0 {
            return Err(format!("segment {i}'s hit area shrank: {seg:?}"));
        }
    }
    if let Some(line) = painted.iter().find(|p| p.h < 2.0 && p.w > 8.0 && fill(p, t.text1)) {
        return Err(format!("an underline is drawn: {line:?}"));
    }
    Ok(())
}

/// A filter, as painted: each item its own outlined pill, apart from the next, the chosen one on the strong outline; no
/// grey track and no sliding thumb.
fn draws_chips(cx: &mut VisualTestContext, id: &str, n: usize, chosen: usize) -> Result<(), String> {
    let t = cx.update(|_, cx| cx.theme().clone());
    if named(cx, format!("{id}-glide")).is_some() {
        return Err("a filter draws a sliding thumb".into());
    }
    let painted = quads(cx);
    let mut right = f32::MIN;
    for i in 0..n {
        let seg = named(cx, format!("{id}-seg{i}")).ok_or_else(|| format!("chip {i} not drawn"))?;
        if painted.iter().any(|p| p.fill.is_some_and(|f| same(f, t.segmented_track)) && holds(p, &seg)) {
            return Err(format!("chip {i} sits in a grey track"));
        }
        let pill = painted
            .iter()
            .find(|p| p.edge_w > 0.0 && near(p.x, f32::from(seg.left())) && near(p.w, f32::from(seg.size.width)) && near(p.h, f32::from(seg.size.height)))
            .ok_or_else(|| format!("chip {i} is not an outlined pill"))?;
        if !near(pill.r, pill.h / 2.0) {
            return Err(format!("chip {i} is not a pill: {pill:?}"));
        }
        let strong = same(pill.edge, t.border_strong);
        if strong != (i == chosen) {
            return Err(format!("chip {i}: strong outline {strong}, chosen {chosen}"));
        }
        if f32::from(seg.left()) <= right {
            return Err(format!("chip {i} touches the one before it"));
        }
        right = f32::from(seg.right());
    }
    Ok(())
}

const WORDS: [&str; 3] = ["One", "A longer one", "Three"];

fn view_of(id: &'static str, chosen: usize) -> Build {
    Box::new(move |_, _| Segmented::view(id, WORDS, chosen).on_change(|_, _, _| {}).into_any_element())
}

#[gpui::test]
fn a_view_switch_draws_floating_pills_in_both_themes(cx: &mut TestAppContext) {
    for mode in [Mode::Light, Mode::Dark] {
        let vcx = draw(cx, mode, view_of("v", 1));
        assert_eq!(draws_floating_pills(vcx, "v", 3), Ok(()), "{mode:?}");
    }
}

/// The chosen pill reads one token in both themes (`pill`), and it stands apart from the page and a raised card in each.
#[gpui::test]
fn the_chosen_pill_reads_the_pill_token_in_light_and_dark(cx: &mut TestAppContext) {
    for mode in [Mode::Light, Mode::Dark] {
        let vcx = draw(cx, mode, view_of("tok", 0));
        let t = vcx.update(|_, cx| cx.theme().clone());
        let thumb = named(vcx, "tok-glide".into()).expect("the chosen pill");
        let painted = quads(vcx);
        let pill = painted.iter().find(|p| near(p.x, f32::from(thumb.left())) && near(p.w, f32::from(thumb.size.width)) && p.fill.is_some()).expect("painted");
        assert!(same(pill.fill.unwrap(), t.pill), "{mode:?}: the pill is the pill grey");
        for (under, what) in [(t.bg, "the page"), (t.raised, "a raised card"), (t.fill, "a filled card")] {
            assert!((t.pill.l - under.l).abs() >= 0.03, "{mode:?}: the pill stands apart from {what}");
        }
    }
}

/// The tint pill tabs (101's "Coding thread | Chat channel", 401's "Home | Docs | Usage", 621's ranges) and the card
/// segments: one switch, one look. The old calls stay only as wrappers that draw the pills.
#[gpui::test]
#[allow(deprecated)]
fn the_old_tint_and_card_calls_draw_the_pills(cx: &mut TestAppContext) {
    let vcx = draw(cx, Mode::Light, Box::new(|_, _| Segmented::new("tint", WORDS, 0).tint().on_change(|_, _, _| {}).into_any_element()));
    assert_eq!(draws_floating_pills(vcx, "tint", 3), Ok(()), "tint()");
    let vcx = draw(cx, Mode::Light, Box::new(|_, _| Segmented::new("card", WORDS, 2).in_card().on_change(|_, _, _| {}).into_any_element()));
    assert_eq!(draws_floating_pills(vcx, "card", 3), Ok(()), "in_card()");
}

/// The underline tabs (609 and 611's "Providers | Agents | Rules") are a view switch too.
#[gpui::test]
#[allow(deprecated)]
fn the_old_underline_tabs_draw_the_pills(cx: &mut TestAppContext) {
    let vcx = draw(cx, Mode::Light, Box::new(|w, cx| nova_kit::controls::underline_tabs("tabs", &WORDS, 1, w, cx).into_any_element()));
    assert_eq!(draws_floating_pills(vcx, "tabs", 3), Ok(()));
}

/// 612's filter: chips with counts, the chosen one outlined strong.
#[gpui::test]
fn a_filter_draws_chips(cx: &mut TestAppContext) {
    for mode in [Mode::Light, Mode::Dark] {
        let build: Build = Box::new(|_, _| {
            Segmented::filter("f", ["All", "Research", "Code"], 1)
                .counts([Some(SharedString::from("9")), Some("2".into()), Some("2".into())])
                .on_change(|_, _, _| {})
                .into_any_element()
        });
        let vcx = draw(cx, mode, build);
        assert_eq!(draws_chips(vcx, "f", 3, 1), Ok(()), "{mode:?}");
    }
}

/// The two checks tell the looks apart: a hand-built track (the look before Nov 30) and a hand-built underline fail the
/// pills, and the pills fail the chips (the negative controls); the kit's own view and filter pass (the positive ones).
#[gpui::test]
fn the_checks_catch_a_planted_track_and_underline(cx: &mut TestAppContext) {
    let track: Build = Box::new(|_, cx| {
        let t = cx.theme().clone();
        let thumb = div().debug_selector(|| "planted-glide".into()).w(gpui::px(60.)).h(gpui::px(27.)).rounded(gpui::px(13.5)).bg(t.pill);
        let row = div().debug_selector(|| "planted-seg0".into()).p(gpui::px(1.5)).rounded(gpui::px(15.)).bg(t.segmented_track).child(thumb);
        div().flex().child(row).into_any_element()
    });
    let vcx = draw(cx, Mode::Light, track);
    assert!(draws_floating_pills(vcx, "planted", 1).is_err_and(|e| e.contains("track")), "a planted track is caught");
    let line: Build = Box::new(|_, cx| {
        let t = cx.theme().clone();
        let thumb = div().debug_selector(|| "under-glide".into()).w(gpui::px(60.)).h(gpui::px(27.)).rounded(gpui::px(13.5)).bg(t.pill);
        let seg = div().debug_selector(|| "under-seg0".into()).child(thumb);
        div().flex().flex_col().child(seg).child(div().w(gpui::px(60.)).h(gpui::px(1.5)).bg(t.text1)).into_any_element()
    });
    let vcx = draw(cx, Mode::Light, line);
    assert!(draws_floating_pills(vcx, "under", 1).is_err_and(|e| e.contains("underline")), "a planted underline is caught");
    let vcx = draw(cx, Mode::Light, view_of("pos", 0));
    assert_eq!(draws_floating_pills(vcx, "pos", 3), Ok(()), "the kit's view passes");
    assert!(draws_chips(vcx, "pos", 3, 0).is_err(), "and is no filter");
}

// --- every view switch in the native source ---

/// One place in the source that builds a segmented control: its constructor and the builder calls chained on it.
#[derive(Debug, PartialEq, Clone)]
struct Site {
    at: String,
    ctor: String,
    chain: Vec<String>,
}

/// The source with its string, char and comment bytes blanked to spaces, so a scan reads code only (a test's
/// `"Segmented::new(\"auto-trigger\""` is not a call). Lifetimes stay code.
fn code_only(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                out.push(blank(b[i]));
                i += 1;
            }
            out.push_str("  ");
            i += 2;
        } else if c == 'r' && (b.get(i + 1) == Some(&'"') || (b.get(i + 1) == Some(&'#') && !b.get(i.wrapping_sub(1)).is_some_and(|p| p.is_alphanumeric() || *p == '_'))) {
            let hashes = b[i + 1..].iter().take_while(|c| **c == '#').count();
            if b.get(i + 1 + hashes) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            let close: String = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
            let start = i;
            i += 2 + hashes;
            while i < b.len() && !b[i..].iter().take(close.len()).copied().eq(close.chars()) {
                i += 1;
            }
            i = (i + close.len()).min(b.len());
            out.extend(b[start..i].iter().map(|c| blank(*c)));
        } else if c == '"' {
            out.push(' ');
            i += 1;
            while i < b.len() && b[i] != '"' {
                if b[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                if i < b.len() {
                    out.push(blank(b[i]));
                    i += 1;
                }
            }
            out.push(' ');
            i += 1;
        } else if c == '\'' && (b.get(i + 1) == Some(&'\\') || b.get(i + 2) == Some(&'\'')) {
            let start = i;
            i += if b[i + 1] == '\\' { 3 } else { 2 };
            while i < b.len() && b[i] != '\'' {
                i += 1;
            }
            i += 1;
            out.extend(b[start..i.min(b.len())].iter().map(|c| blank(*c)));
        } else {
            // What is left is code, and ASCII: byte and char offsets agree.
            out.push(if c.is_ascii() { c } else { ' ' });
            i += 1;
        }
    }
    out
}

/// The index past the bracket that closes the one at `open`.
fn close(code: &[char], open: usize) -> usize {
    let (o, c) = (code[open], if code[open] == '(' { ')' } else { '}' });
    let mut depth = 0;
    for (k, ch) in code.iter().enumerate().skip(open) {
        if *ch == o {
            depth += 1;
        } else if *ch == c {
            depth -= 1;
            if depth == 0 {
                return k + 1;
            }
        }
    }
    code.len()
}

/// Every `Segmented::<ctor>(...)` in `src` with the calls chained on it, and every `underline_tabs(...)` call.
fn sites(file: &str, src: &str) -> Vec<Site> {
    let code: Vec<char> = code_only(src).chars().collect();
    let text: String = code.iter().collect();
    let line_of = |k: usize| code[..k].iter().filter(|c| **c == '\n').count() + 1;
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = text[from..].find("Segmented::").map(|k| k + from) {
        from = k + 1;
        let rest = &code[k + "Segmented::".len()..];
        let ctor: String = rest.iter().take_while(|c| c.is_alphanumeric() || **c == '_').collect();
        let mut at = k + "Segmented::".len() + ctor.len();
        if code.get(at) != Some(&'(') {
            continue;
        }
        at = close(&code, at);
        let mut chain = Vec::new();
        loop {
            let mut j = at;
            while code.get(j).is_some_and(|c| c.is_whitespace()) {
                j += 1;
            }
            if code.get(j) != Some(&'.') {
                break;
            }
            let name: String = code[j + 1..].iter().take_while(|c| c.is_alphanumeric() || **c == '_').collect();
            let open = j + 1 + name.len();
            if name.is_empty() || code.get(open) != Some(&'(') {
                break;
            }
            chain.push(name);
            at = close(&code, open);
        }
        out.push(Site { at: format!("{file}:{}", line_of(k)), ctor, chain });
    }
    for (k, _) in text.match_indices("underline_tabs(") {
        let named = text[..k].trim_end().ends_with("fn") || text[..k].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        if !named {
            out.push(Site { at: format!("{file}:{}", line_of(k)), ctor: "underline_tabs".into(), chain: Vec::new() });
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Every segmented control the native crates build: each crate's `src` under native/ (the vendored GPUI aside).
fn native_sites() -> Vec<Site> {
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for e in std::fs::read_dir(&native).unwrap().flatten() {
        let src = e.path().join("src");
        if e.file_name() != "vendor" && src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&native).unwrap().display().to_string();
        out.extend(sites(&rel, &std::fs::read_to_string(&f).unwrap()));
    }
    out
}

/// The builder calls `impl Segmented` offers (each `pub fn` taking `self`), read from its source.
fn builders() -> Vec<String> {
    let src = include_str!("../src/controls/segmented.rs");
    let body = &src[src.find("impl Segmented {").expect("impl Segmented")..];
    let body = &body[..body.find("\n}\n").expect("the impl's end")];
    body.match_indices("pub fn ")
        .filter_map(|(k, _)| {
            let rest = &body[k + 7..];
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            rest[name.len()..].trim_start_matches('(').trim_start().trim_start_matches("mut ").starts_with("self").then_some(name)
        })
        .collect()
}

/// The control a site builds, with the site's own builder calls and stand-in words.
#[allow(deprecated)]
fn rebuild(site: &Site, id: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    if site.ctor == "underline_tabs" {
        return nova_kit::controls::underline_tabs(&id, &WORDS, 1, window, cx).into_any_element();
    }
    let mut s = match site.ctor.as_str() {
        "view" => Segmented::view(id, WORDS, 1),
        "filter" => Segmented::filter(id, WORDS, 1),
        "new" => Segmented::new(id, WORDS, 1),
        other => panic!("{}: Segmented::{other} is new to this test: say how it draws", site.at),
    };
    for call in &site.chain {
        s = match call.as_str() {
            "tint" => s.tint(),
            "in_card" => s.in_card(),
            "icons" => s.icons(&["laptop", "laptop", "laptop"]),
            "counts" => s.counts([Some(SharedString::from("3")), None, Some("1".into())]),
            "glide" => s.glide(96.),
            "segment_width" => s.segment_width(96.),
            "label_size" => s.label_size(13.),
            "padding" => s.padding(12.),
            "on_change" => s.on_change(|_, _, _| {}),
            _ => break,
        };
    }
    s.into_any_element()
}

#[test]
fn the_scan_reads_a_chain_through_lines_comments_and_strings() {
    let planted = "fn f() {\n    let s = Segmented::new(\n        \"planted (\",\n        [\"A\", \"B\"],\n        0,\n    )\n    // a note (with a bracket\n    .tint()\n    .on_change(|i, w, cx| go(i, '(', w))\n    .into_any_element();\n    let quoted = \"Segmented::new(\\\"x\\\"\";\n    underline_tabs(\"k\", &w, 0, window, cx);\n}\n";
    let found = sites("planted.rs", planted);
    assert_eq!(
        found,
        vec![
            Site { at: "planted.rs:2".into(), ctor: "new".into(), chain: vec!["tint".into(), "on_change".into(), "into_any_element".into()] },
            Site { at: "planted.rs:12".into(), ctor: "underline_tabs".into(), chain: vec![] },
        ],
        "one segmented and one underline row; the one in a string is not a call"
    );
}

/// Each call in `src` to a wrapper the kit keeps for old callers: `Segmented::new`, `.tint()`, `.in_card()`,
/// `underline_tabs`, `tab_widths` and `tab_underline`. A caller says which look it means instead (`Segmented::view` or
/// `Segmented::filter`); their definitions are not calls.
fn wrapper_calls(file: &str, src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for s in sites(file, src) {
        if s.ctor == "new" || s.ctor == "underline_tabs" {
            out.push(format!("{} {}", s.at, s.ctor));
        }
        out.extend(s.chain.iter().filter(|c| matches!(c.as_str(), "tint" | "in_card")).map(|c| format!("{} .{c}()", s.at)));
    }
    let text = code_only(src);
    for name in ["tab_widths", "tab_underline"] {
        for (k, _) in text.match_indices(&format!("{name}(")) {
            let before = &text[..k];
            if !before.trim_end().ends_with("fn") && !before.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                out.push(format!("{file}:{} {name}", before.matches('\n').count() + 1));
            }
        }
    }
    out
}

/// Walk r6 (gap 11, one choice one look): every caller says which look it means. No native source outside the chat
/// surfaces calls the wrappers; the chat surfaces switch with their own change, and the kit keeps the wrappers until
/// then. Control: a planted wrapper of each kind is found, and a view, a filter, a string and a definition are not.
#[test]
fn no_caller_outside_chat_calls_the_old_wrappers() {
    let planted = "fn f() {\n    let a = Segmented::new(\"a\", X, 0).in_card();\n    let b = Segmented::view(\"b\", X, 0)\n        .tint()\n        .on_change(go);\n    let w = nova_kit::controls::tab_widths(&n, r, window);\n    row.child(tab_underline(\"k\", &w, 0, window, cx));\n    let c = Segmented::filter(\"c\", X, 0).counts(n);\n    let s = \"Segmented::new(\";\n}\npub fn tab_widths(items: &[&str]) {}\n";
    assert_eq!(
        wrapper_calls("planted.rs", planted),
        ["planted.rs:2 new", "planted.rs:2 .in_card()", "planted.rs:3 .tint()", "planted.rs:6 tab_widths", "planted.rs:7 tab_underline"],
        "control: each planted wrapper call is found, and nothing else"
    );
    let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for e in std::fs::read_dir(&native).unwrap().flatten() {
        let src = e.path().join("src");
        if e.file_name() != "vendor" && src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 100, "the scan reads the native source: {} files", files.len());
    let mut left = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&native).unwrap().display().to_string().replace('\\', "/");
        if !rel.starts_with("scenes/src/chat/") {
            left.extend(wrapper_calls(&rel, &std::fs::read_to_string(&f).unwrap()));
        }
    }
    assert!(left.is_empty(), "say view or filter instead of the old wrappers:\n{}", left.join("\n"));
}

/// Every segmented control the native source builds, rebuilt with its own builder calls and drawn: a view switch is
/// floating pills, a filter is chips.
#[gpui::test]
fn every_view_switch_in_native_draws_floating_pills(cx: &mut TestAppContext) {
    let all = native_sites();
    assert!(all.len() >= 40, "the scan reads the native source: {} sites", all.len());
    // Every builder `impl Segmented` offers is one the rebuild knows, so no new look slips past it.
    for b in builders() {
        let known = ["tint", "in_card", "icons", "counts", "glide", "segment_width", "label_size", "padding", "on_change"];
        assert!(known.contains(&b.as_str()), "Segmented::{b} is new to this test: say how it draws");
    }
    let mut wrong = Vec::new();
    for (k, site) in all.iter().enumerate() {
        let id: SharedString = format!("site-{k}").into();
        let (key, filter) = (id.to_string(), site.ctor == "filter");
        let build = {
            let (site, id) = (site.clone(), id.clone());
            Box::new(move |w: &mut Window, cx: &mut App| rebuild(&site, id.clone(), w, cx)) as Build
        };
        let vcx = draw(cx, Mode::Light, build);
        let got = if filter { draws_chips(vcx, &key, 3, 1) } else { draws_floating_pills(vcx, &key, 3) };
        if let Err(e) = got {
            wrong.push(format!("{} (Segmented::{} .{}): {e}", site.at, site.ctor, site.chain.join(" .")));
        }
    }
    assert!(wrong.is_empty(), "view switches not drawn as floating pills:\n{}", wrong.join("\n"));
}
