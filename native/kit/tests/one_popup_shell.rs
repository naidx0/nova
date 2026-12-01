//! One type and spacing system for every screen and pop-up (Max, Dec 1: "make sure screens are consistent. The pop-ups
//! are consistent. They follow our kind of protocols. Typography is a big one there").
//!
//! - Every pop-up the app opens (a sheet, a card over the screen) is drawn on the kit's one shell,
//!   `controls::dialog`: one title, one padding, one radius, one button row, one x.
//! - A screen or pop-up never writes a raw font size where a type role draws it, or a raw corner where a radius role
//!   names it; a pop-up never writes a raw spacing number where a spacing token holds it.
//!
//! The pop-ups are found in the code (each file that opens one), the roles and tokens read from the kit's own source.

use std::path::{Path, PathBuf};

fn native() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `src` without its `#[cfg(test)]` items.
fn without_tests(src: &str) -> String {
    let mut out = String::new();
    let mut rest = src;
    while let Some(at) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(open) = after.find('{') else { return out };
        let (mut depth, mut close) = (0usize, after.len());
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

fn number_after(s: &str) -> Option<f32> {
    let n: String = s.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.trim_end_matches('.').parse().ok()
}

fn weight_of(word: &str) -> Option<f32> {
    let w = word.trim().trim_start_matches("gpui::").trim_start_matches("FontWeight::");
    match w {
        "NORMAL" => Some(400.),
        "MEDIUM" => Some(500.),
        "SEMIBOLD" => Some(600.),
        "BOLD" => Some(700.),
        "UI_WEIGHT" | "nova_kit::typeface::UI_WEIGHT" | "crate::typeface::UI_WEIGHT" => Some(420.),
        _ => None,
    }
}

/// A role as the kit defines it: (name, size, weight, mono).
type RoleDef = (String, f32, f32, bool);

/// The kit's type roles, read from `typeface.rs`: `pub const NAME: Role = role(13.0, FontWeight::NORMAL);`, the
/// written-out `Role { size, weight, mono }` ones, and an alias to another role.
fn roles() -> Vec<RoleDef> {
    let src = std::fs::read_to_string(native().join("kit/src/typeface.rs")).expect("typeface.rs");
    let src = without_tests(&src);
    let mut out: Vec<RoleDef> = vec![];
    for (i, _) in src.match_indices("pub const ") {
        let rest = &src[i + 10..];
        let Some((name, body)) = rest.split_once(": Role = ") else { continue };
        if name.contains(char::is_whitespace) {
            continue;
        }
        let body: String = body.chars().take_while(|c| *c != ';').collect();
        if let Some(args) = body.strip_prefix("role(") {
            let (s, w) = args.trim_end_matches(')').split_once(',').expect("role(size, weight)");
            out.push((name.to_string(), number_after(s).expect("a size"), weight_of(w).expect("a weight"), false));
        } else if body.starts_with("Role {") {
            if let Some(r) = literal(&body, &out) {
                out.push((name.to_string(), r.0, r.1, r.2));
            }
        } else if let Some(other) = body.trim().strip_prefix("Role::") {
            if let Some(r) = out.iter().find(|r| r.0 == other.trim()).cloned() {
                out.push((name.to_string(), r.1, r.2, r.3));
            }
        }
    }
    out
}

/// A written-out role, `Role { size: 13.0, ..Role::SECONDARY }` or with its weight and mono, as (size, weight, mono);
/// `None` when its size is not a plain number.
fn literal(body: &str, roles: &[RoleDef]) -> Option<(f32, f32, bool)> {
    let inner: String = body.trim_start().strip_prefix("Role {")?.chars().take_while(|c| *c != '}').collect();
    let mut size = None;
    let (mut weight, mut mono) = (None, None);
    for part in inner.split(',') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("size:") {
            size = Some(number_after(v)?);
        } else if let Some(v) = part.strip_prefix("weight:") {
            weight = weight_of(v);
        } else if let Some(v) = part.strip_prefix("mono:") {
            mono = Some(v.trim() == "true");
        } else if let Some(base) = part.strip_prefix("..") {
            let base = base.trim().rsplit("Role::").next().unwrap_or("");
            if let Some(r) = roles.iter().find(|r| r.0 == base) {
                weight = weight.or(Some(r.2));
                mono = mono.or(Some(r.3));
            }
        }
    }
    Some((size?, weight?, mono.unwrap_or(false)))
}

/// The kit's spacing tokens (`sp_4` is 8) from `units.rs`.
fn space_tokens() -> Vec<f32> {
    let src = std::fs::read_to_string(native().join("kit/src/units.rs")).expect("units.rs");
    src.lines().filter_map(|l| l.trim().strip_prefix("pub const sp_").and_then(|r| r.split_once(": f32 =")).and_then(|(_, v)| number_after(v))).collect()
}

/// The radius roles a screen rounds by (`units::radius`): a row, a card or group, an input or ticket, a bubble, a
/// tray. A window's own corners and a bubble's one tail corner are the chrome's and the bubble's, not roles to pick.
fn radius_roles() -> Vec<f32> {
    let src = std::fs::read_to_string(native().join("kit/src/units.rs")).expect("units.rs");
    let from = src.find("pub mod radius").expect("units::radius");
    let body = &src[from..from + src[from..].find("\n}").expect("its end")];
    let mut out: Vec<f32> = body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("pub const ").and_then(|r| r.split_once(": f32 =")))
        .filter(|(name, _)| !name.starts_with("WINDOW") && *name != "BUBBLE_TAIL" && *name != "PILL")
        .filter_map(|(_, v)| number_after(v))
        .collect();
    out.sort_by(f32::total_cmp);
    out.dedup();
    out
}

/// Each raw size or corner in `src` that a role draws, as "what: context".
fn raw_roles(src: &str, roles: &[RoleDef], radii: &[f32]) -> Vec<String> {
    let src = without_tests(src);
    let context = |i: usize| -> String { src[i..].chars().take(80).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ") };
    let mut out = vec![];
    for (i, _) in src.match_indices("Role {") {
        let Some((size, weight, mono)) = literal(&src[i..], roles) else { continue };
        if let Some(r) = roles.iter().find(|r| r.1 == size && r.2 == weight && r.3 == mono) {
            out.push(format!("Role::{} written out: {}", r.0, context(i)));
        }
    }
    for (i, _) in src.match_indices("text_size(u(") {
        if let Some(v) = number_after(&src[i + 12..]) {
            if let Some(r) = roles.iter().find(|r| r.1 == v) {
                out.push(format!("size {v} is Role::{}'s: {}", r.0, context(i)));
            }
        }
    }
    for key in [".rounded(u(", ".rounded_t(u(", ".rounded_b(u(", ".rounded_l(u(", ".rounded_r(u("] {
        for (i, _) in src.match_indices(key) {
            if let Some(v) = number_after(&src[i + key.len()..]) {
                if radii.contains(&v) {
                    out.push(format!("corner {v} is a radius role's: {}", context(i)));
                }
            }
        }
    }
    out
}

const SPACE_CALLS: [&str; 17] = ["gap", "gap_x", "gap_y", "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr"];

/// Each raw spacing number in `src` that a spacing token holds (`.gap(u(8.))` where `sp_4` is 8).
fn raw_space(src: &str, tokens: &[f32]) -> Vec<String> {
    let src = without_tests(src);
    let mut out = vec![];
    for call in SPACE_CALLS {
        let key = format!(".{call}(u(");
        for (i, _) in src.match_indices(&key) {
            if let Some(v) = number_after(&src[i + key.len()..]) {
                if v != 0.0 && tokens.contains(&v) {
                    out.push(format!("{v}: {}", src[i..].chars().take(60).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")));
                }
            }
        }
    }
    out
}

/// Whether `src` opens a pop-up: a sheet over the screen or a card in the layer.
fn opens_popup(src: &str) -> bool {
    ["Overlay::sheet(", "modal::open(", "modal::overlay_plain("].iter().any(|k| src.contains(k))
}

/// Whether `src` draws on the one shell: the kit's `controls::dialog`, or Settings' step dialog built on it
/// (`master_detail::dialog`), and not the old card title.
fn on_the_shell(src: &str) -> bool {
    (src.contains("dialog::") || src.contains("md::dialog(") || src.contains("master_detail::dialog(")) && !src.contains("card::title(")
}

/// Pop-ups in files other lanes own until they merge, each with why: an entry goes when its file is on the shell.
/// Empty since walk r6 lane CS2 put the sandbox sheets and the search palette on it.
const OWED_SHELL: [(&str, &str); 0] = [];

/// Raw sizes, corners and pop-up spacing in files other lanes own, with how many: the count may only fall.
const OWED_RAW: [(&str, &str, usize); 0] = [];

fn app_sources() -> Vec<(String, String)> {
    let root = native();
    let mut files = vec![];
    for krate in std::fs::read_dir(&root).expect("native").flatten() {
        sources(&krate.path().join("src"), &mut files);
    }
    files
        .into_iter()
        .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&f).unwrap()))
        .collect()
}

#[test]
fn every_popup_opens_on_the_one_shell() {
    // Controls: a sheet built by hand is caught; one on the shell, and a file that opens nothing, are not.
    let hand = "fn f() { Overlay::sheet(ID, 90., 480., |_, cx| div().p(u(16.)).child(label(\"New\", Role::SECTION, t.text1))) }";
    let titled = "fn f() { Overlay::sheet(ID, 90., 480., |_, cx| card::title(None, \"New\", cx)) }";
    let shell = "fn f() { Overlay::sheet(ID, 90., dialog::WIDTH, |_, cx| dialog::shell(\"new\", \"New\", None, body, foot, cx)) }";
    assert!(opens_popup(hand) && !on_the_shell(hand), "control: a hand-built sheet is caught");
    assert!(!on_the_shell(titled), "control: the old card title is caught");
    assert!(opens_popup(shell) && on_the_shell(shell), "control: a sheet on the shell passes");
    assert!(!opens_popup("fn f() { div() }"), "control: a file that opens nothing is no pop-up");

    let files = app_sources();
    assert!(files.len() > 100, "control: the scan reads the app's source ({} files)", files.len());
    let popups: Vec<&(String, String)> = files.iter().filter(|(rel, src)| !rel.starts_with("kit/src/overlays/") && opens_popup(&without_tests(src))).collect();
    assert!(popups.len() >= 15, "control: the pop-ups are found in the code ({})", popups.len());
    let mut off = vec![];
    let mut owed_now = vec![];
    for (rel, src) in &popups {
        let on = on_the_shell(&without_tests(src));
        match OWED_SHELL.iter().find(|(p, _)| p == rel) {
            Some((_, lane)) if on => owed_now.push(format!("{rel} ({lane}) is on the shell now: drop it from OWED_SHELL")),
            Some(_) => {}
            None if !on => off.push(rel.clone()),
            None => {}
        }
    }
    for (p, lane) in OWED_SHELL {
        if !popups.iter().any(|(rel, _)| rel == p) {
            owed_now.push(format!("{p} ({lane}) opens no pop-up now: drop it"));
        }
    }
    // The kit's own small sheets (a confirm, a name prompt) are drawn on it too.
    let context = files.iter().find(|(rel, _)| rel == "kit/src/overlays/context.rs").expect("context.rs");
    assert!(on_the_shell(&without_tests(&context.1)), "the kit's confirm and prompt draw on the one shell");
    assert!(owed_now.is_empty(), "{}", owed_now.join("\n"));
    assert!(off.is_empty(), "pop-ups drawn off the kit's one shell (`controls::dialog`):\n{}", off.join("\n"));
}

#[test]
fn screens_and_popups_use_the_kit_roles_not_raw_numbers() {
    let roles = roles();
    let radii = radius_roles();
    let tokens = space_tokens();
    assert!(roles.iter().any(|r| r.0 == "SECONDARY" && r.1 == 13. && r.2 == 400.) && roles.iter().any(|r| r.0 == "CODE" && r.3), "the roles read: {roles:?}");
    assert!(radii.contains(&12.) && radii.contains(&16.) && !radii.contains(&999.), "the radius roles read: {radii:?}");
    assert!(tokens.contains(&8.) && tokens.contains(&24.), "the tokens read: {tokens:?}");
    // Controls: a role written out, a raw size a role has, a raw corner a role names, and a raw gap a token holds are
    // each caught once; the role, its size by name, a corner no role names, and an off-token value are not.
    for planted in [
        "label(s, Role { size: 13.0, ..Role::SECONDARY }, c)",
        "label(s, Role {\n    size: 12.0,\n    weight: FontWeight::NORMAL,\n    mono: false,\n}, c)",
        "d.text_size(u(15.))",
        "d.rounded(u(12.))",
        "d.rounded_t(u(16.))",
    ] {
        assert_eq!(raw_roles(planted, &roles, &radii).len(), 1, "control: {planted}");
    }
    for fine in [
        "label(s, Role::SECONDARY, c)",
        "d.text_size(u(Role::BODY.size))",
        "label(s, Role { size: 11.0, weight: FontWeight::SEMIBOLD, mono: false }, c)",
        "d.rounded(u(radius::CARD)).rounded(u(7.))",
        "#[cfg(test)]\nmod a {\n    fn f() { d.text_size(u(14.)) }\n}",
    ] {
        assert!(raw_roles(fine, &roles, &radii).is_empty(), "control: {fine}");
    }
    assert_eq!(raw_space("d.gap(u(8.)).p(u(sp_8)).mt(u(1.5)).px(u(0.))", &tokens).len(), 1, "control: a raw 8 is caught, sp_8 and off-token values are not");

    let files = app_sources();
    let mut wrong = vec![];
    let mut owed_now = vec![];
    for (rel, src) in &files {
        if rel == "kit/src/typeface.rs" {
            continue; // it defines the roles
        }
        let mut found = raw_roles(src, &roles, &radii);
        if opens_popup(&without_tests(src)) && !rel.starts_with("kit/src/overlays/") {
            found.extend(raw_space(src, &tokens));
        }
        match OWED_RAW.iter().find(|(p, ..)| p == rel) {
            Some((_, lane, n)) => {
                if found.len() > *n || (found.is_empty() && *n > 0) {
                    owed_now.push(format!("{rel} ({lane}): owed {n}, found {}: {found:#?}", found.len()));
                }
            }
            None => wrong.extend(found.into_iter().map(|o| format!("{rel}: {o}"))),
        }
    }
    assert!(
        owed_now.is_empty() && wrong.is_empty(),
        "an owed file is clean (drop it) or carries more than it owes:\n{}\n\nraw numbers where the kit has a role or a token:\n{}",
        owed_now.join("\n"),
        wrong.join("\n")
    );
}

/// The shell's measures are the brand book's: a floating surface's corners (BRAND 16 Menu, 12), a page's head for the
/// title (BRAND 5, 17 / 24), the 24 between groups for its inset (BRAND 6), and UI-RULES 5's x.
#[test]
fn the_shell_is_measured_from_the_book() {
    use nova_kit::controls::dialog;
    use nova_kit::typeface::{line_of, Role};
    assert_eq!(dialog::RADIUS, nova_kit::units::radius::POPOVER);
    assert_eq!((dialog::TITLE.size, line_of(dialog::TITLE)), (17., 24.));
    assert_eq!(dialog::TITLE, Role::PAGE_TITLE);
    assert_eq!((dialog::PAD, dialog::GAP, dialog::ROW_GAP), (24., 16., 8.));
    assert_eq!((dialog::CLOSE, dialog::CLOSE_INSET), (28., 12.));
}

/// A toast follows the shell's rules (Max, Dec 1: "The pop-ups are consistent. They follow our kind of protocols"):
/// a floating surface's corners, the same inset on both sides, its text on its role's own line, and its buttons one
/// pill size with the decision first and the quiet Later after it, as the shell's foot orders them.
#[gpui::test]
fn a_toast_follows_the_shell(cx: &mut gpui::TestAppContext) {
    use gpui::{div, px, size, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window};
    use nova_kit::controls::dialog;
    use nova_kit::overlays::{self, layer, Toast};
    struct Root {
        focus: FocusHandle,
    }
    impl Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().track_focus(&self.focus).child(layer(cx))
        }
    }
    assert_eq!(nova_kit::units::radius::TOAST, dialog::RADIUS, "a toast rounds as the shell does");
    cx.update(nova_kit::theme::init);
    let (_root, cx) = cx.add_window_view(|_, cx| Root { focus: cx.focus_handle() });
    cx.simulate_resize(size(px(1000.), px(700.)));
    let t0 = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    cx.update(|_, cx| overlays::toast(Toast::info("Nova 9.1.0 is available").ttl(None).later("Later", |_, _| {}).action("Update", None, |_, _| {}), cx));
    nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(1000)));
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let mut b = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    let (toast, icon, text, act, later) = (b("toast-1"), b("toast-1-icon"), b("toast-1-text"), b("toast-1-action"), b("toast-1-later"));
    nova_kit::motion::set_virtual_now(None);
    let left = f32::from(icon.left() - toast.left());
    let right = f32::from(toast.right() - later.right());
    assert!((left - right).abs() < 0.6, "one inset on both sides: {left} and {right}");
    assert!(act.right() <= later.left(), "the decision first, the quiet Later after it: {act:?} {later:?}");
    assert!((f32::from(act.size.height) - f32::from(later.size.height)).abs() < 0.6, "one pill size: {act:?} {later:?}");
    assert!(f32::from(later.size.width) > f32::from(later.size.height), "Later is a pill, not bare words: {later:?}");
    let (lines, line) = (f32::from(text.size.height) - 2. * 8., nova_kit::typeface::line_of(nova_kit::typeface::Role::CONTROL));
    assert!(lines >= line && (lines / line).fract().abs() < 0.01, "the text on its role's line: {lines} in lines of {line}");
}
