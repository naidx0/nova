//! The Settings sheet's rail, its numbers, helper lines, names and empty states.
//! Every subject set here is read from the code: the settings sources, the routes the app links to and the rail.

use super::*;
use gpui::AppContext as _;
use nova_kit::units::{WINDOW_H, WINDOW_MIN_W, WINDOW_W};
use std::time::{Duration, Instant};

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The string literals of `src`, comments left out, escapes read loosely (a `\` line break joins the lines).
fn literals(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
            }
            // A char literal ('"', '\'', '\u{b7}'); a lifetime ('a) is passed over.
            b'\'' => {
                let next = src[i + 1..].chars().next().map_or(1, char::len_utf8);
                if b.get(i + 1) == Some(&b'\\') {
                    i += 3;
                    while i < b.len() && b[i] != b'\'' {
                        i += 1;
                    }
                    i += 1;
                } else if b.get(i + 1 + next) == Some(&b'\'') {
                    i += 2 + next;
                } else {
                    i += 1;
                }
            }
            b'r' if (i == 0 || !ident(b[i - 1])) && matches!(b.get(i + 1), Some(b'"' | b'#')) => {
                let mut j = i + 1;
                while b.get(j) == Some(&b'#') {
                    j += 1;
                }
                if b.get(j) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let close = format!("\"{}", "#".repeat(j - i - 1));
                let rest = &src[j + 1..];
                let end = rest.find(&close).unwrap_or(rest.len());
                out.push(rest[..end].to_string());
                i = j + 1 + end + close.len();
            }
            b'"' => {
                let mut s = String::new();
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        match b.get(i + 1) {
                            Some(b'\n') => {
                                i += 2;
                                while i < b.len() && b[i].is_ascii_whitespace() {
                                    i += 1;
                                }
                                continue;
                            }
                            Some(b'n') => s.push(' '),
                            Some(&c) => s.push(c as char),
                            None => {}
                        }
                        i += 2;
                        continue;
                    }
                    let ch = src[i..].chars().next().unwrap();
                    s.push(ch);
                    i += ch.len_utf8();
                }
                out.push(s);
                i += 1;
            }
            c if ident(c) => {
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// `src` up to its test module (`#[cfg(test)] mod name {`): what ships.
fn shipped(src: &str) -> &str {
    let mut from = 0;
    while let Some(at) = src[from..].find("#[cfg(test)]") {
        let at = from + at;
        let rest = src[at + "#[cfg(test)]".len()..].trim_start();
        if let Some(m) = rest.strip_prefix("mod ") {
            let name_end = m.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(m.len());
            if m[name_end..].trim_start().starts_with('{') {
                return &src[..at];
            }
        }
        from = at + 1;
    }
    src
}

fn scenes_src() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every settings source file but the test files, as (name, shipped text).
fn settings_sources() -> Vec<(String, String)> {
    let dir = scenes_src().join("pages/settings");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs") && !p.to_string_lossy().ends_with("_tests.rs"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), shipped(&std::fs::read_to_string(&p).unwrap()).to_string()))
        .collect();
    out.sort();
    out
}

fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The literal after each `head` in `src` (`SettingsPage("tools")`, `go("agents")`).
fn args_of(src: &str, head: &str) -> Vec<String> {
    src.match_indices(head).filter_map(|(at, _)| src[at + head.len()..].split('"').next().map(str::to_string)).collect()
}

/// Every Settings page the app reaches: the routes it names anywhere (`SettingsPage("...")`, scenes included), every
/// settings link (`go("...")`), each rail row and each Models tab. A page of its own (People, Team, Skills) and New
/// Pilot's card open outside the sheet.
fn subject_slugs() -> Vec<String> {
    let mut files = Vec::new();
    rs_files(&scenes_src(), &mut files);
    let mut slugs: Vec<String> = Vec::new();
    for p in files {
        let src = std::fs::read_to_string(&p).unwrap();
        let src = shipped(&src);
        slugs.extend(args_of(src, "SettingsPage(\""));
        if p.parent().is_some_and(|d| d.ends_with("pages/settings")) {
            slugs.extend(args_of(src, " go(\""));
            slugs.extend(args_of(src, "(go(\""));
            slugs.extend(args_of(src, "super::go(\""));
        }
    }
    slugs.extend(GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0.to_string())));
    slugs.extend(developer::MODELS_TABS.iter().map(|t| t.1.to_string()));
    slugs.retain(|s| !s.is_empty() && !nova_shell::sidebar::is_page(s) && s != "pilots/new" && !s.contains('\u{2026}'));
    slugs.sort();
    slugs.dedup();
    slugs
}

/// A window `w` by `h` on Home with the Settings sheet open on `slug`, in place (reduced motion).
fn sheet_at(slug: &str, w: f32, h: f32, cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
    cx.update(nova_kit::theme::init);
    let size = gpui::size(gpui::px(w), gpui::px(h));
    let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
    let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::Home, nova_shell::Chrome::Mac))).unwrap());
    let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    let slug = slug.to_string();
    vcx.update(|w, cx| open_sheet(&slug, w, cx));
    settle(&mut vcx);
    vcx
}

fn settle(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..3 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        vcx.run_until_parked();
    }
}

/// What one page drew in the sheet: every handle with its bounds, and (on the Mac, whose text system measures as
/// it draws) each row's second line laid out.
struct Drawn {
    slug: String,
    sels: Vec<(String, gpui::Bounds<gpui::Pixels>)>,
    #[cfg(target_os = "macos")]
    details: Vec<(String, String, Role)>,
    /// Each second line's shaped width.
    #[cfg(target_os = "macos")]
    widths: Vec<f32>,
}

impl Drawn {
    fn has(&self, sel: &str) -> bool {
        self.sels.iter().any(|(s, _)| s == sel)
    }
    fn get(&self, sel: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.sels.iter().rev().find(|(s, _)| s == sel).map(|(_, b)| *b)
    }
    /// The rail row drawn marked, by its label.
    fn lit_row(&self) -> Option<&'static str> {
        let sel = self.get("settings-nav-selected")?;
        GROUPS.iter().flat_map(|(_, rows)| rows.iter()).find(|r| self.get(&format!("settings-nav-{}-label", r.0)).is_some_and(|b| sel.contains(&b.center()))).map(|r| r.3)
    }
    /// The Models tab the chosen pill stands on.
    fn lit_tab(&self) -> Option<usize> {
        let pill = self.get("models-tabs-glide")?;
        (0..developer::MODELS_TABS.len()).find(|i| self.get(&format!("models-tabs-seg{i}")).is_some_and(|b| b.left() <= pill.center().x && pill.center().x <= b.right()))
    }
}

/// Each subject page drawn in the sheet at the default window, one after another in one window.
fn every_page(cx: &mut gpui::TestAppContext) -> Vec<Drawn> {
    let mut vcx = sheet_at("general", WINDOW_W, WINDOW_H, cx);
    let mut t = Instant::now();
    let mut out = Vec::new();
    for slug in subject_slugs() {
        t += Duration::from_secs(5);
        nova_kit::motion::set_virtual_now(Some(t));
        let route = Route::SettingsPage(slug.clone().into());
        vcx.update(|w, cx| open_for(&route, &Route::Home, w, cx));
        settle(&mut vcx);
        if vcx.update(|_, cx| sheet::shown(cx)).as_deref() != Some(slug.as_str()) {
            continue;
        }
        ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        #[cfg(target_os = "macos")]
        let details = ui::DRAWN_DETAILS.with(|d| d.borrow().clone());
        #[cfg(target_os = "macos")]
        let widths = vcx.update(|w, _| details.iter().map(|(_, s, role)| ui::text_w(s, *role, w)).collect());
        out.push(Drawn {
            slug,
            sels: vcx.debug_selectors(),
            #[cfg(target_os = "macos")]
            details,
            #[cfg(target_os = "macos")]
            widths,
        });
    }
    nova_kit::motion::set_virtual_now(None);
    out
}

/// The rail had 21 rows plus 2 group labels: at 864 high the last row, Devices, was clipped by the
/// sheet's bottom edge, and the rail showed no scroll cue. The rail scrolls inside the sheet,
/// under the kit's fold fade at its foot while rows are below and at its top once scrolled, at the same row pitch; its
/// last row is reachable at the default window and at the smallest.
/// Contract change (Memory is Home's fourth view, so Settings > Memory leaves the rail): the rail's
/// rows now fit the default window, where the last row stands whole with no fade; the smallest still scrolls under one.
#[gpui::test]
fn the_rail_scrolls_to_its_last_row_under_a_fade(cx: &mut gpui::TestAppContext) {
    let last = GROUPS.last().unwrap().1.last().unwrap().0;
    let label_sel = leak(format!("settings-nav-{last}-label"));
    {
        let mut vcx = sheet_at("general", WINDOW_W, WINDOW_H, cx);
        vcx.update(|_, cx| nav_scroll(cx).set_offset(gpui::point(gpui::px(0.), gpui::px(0.))));
        settle(&mut vcx);
        let (rail, row) = (vcx.debug_bounds("settings-nav").expect("the rail"), vcx.debug_bounds(label_sel).expect("the last row"));
        assert!(row.top() >= rail.top() && row.bottom() <= rail.bottom(), "the default window: {last} is whole unscrolled ({row:?} in {rail:?})");
        assert!(vcx.debug_bounds("settings-nav-fade-bottom").is_none() && vcx.debug_bounds("settings-nav-fade-top").is_none(), "nothing below or above, so no fade");
        vcx.update(|w, _| w.remove_window());
        vcx.run_until_parked();
    }
    {
        let (w, h) = (WINDOW_MIN_W, 480.);
        let mut vcx = sheet_at("general", w, h, cx);
        // The rail keeps its place between openings (one handle for the app): each size starts at the top.
        vcx.update(|_, cx| nav_scroll(cx).set_offset(gpui::point(gpui::px(0.), gpui::px(0.))));
        settle(&mut vcx);
        let rail = vcx.debug_bounds("settings-nav").expect("the rail");
        let row = vcx.debug_bounds(label_sel).expect("the last row");
        assert!(row.bottom() > rail.bottom(), "control: at {w}x{h} the rows run past the rail ({row:?} in {rail:?})");
        assert!(vcx.debug_bounds("settings-nav-fade-bottom").is_some(), "{w}x{h}: rows below, so the rail's foot fades");
        assert!(vcx.debug_bounds("settings-nav-fade-top").is_none(), "{w}x{h}: at its top, no fade there");
        vcx.simulate_event(gpui::ScrollEvent { position: rail.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-100_000.))), ..Default::default() });
        settle(&mut vcx);
        let (rail, row) = (vcx.debug_bounds("settings-nav").unwrap(), vcx.debug_bounds(label_sel).unwrap());
        assert!(row.top() >= rail.top() && row.bottom() <= rail.bottom(), "{w}x{h}: scrolled, {last} is whole in the rail ({row:?} in {rail:?})");
        assert!(vcx.debug_bounds("settings-nav-fade-bottom").is_none(), "{w}x{h}: at the foot, no fade there");
        assert!(vcx.debug_bounds("settings-nav-fade-top").is_some(), "{w}x{h}: scrolled, the rail's top fades");
        // One window at a time: a window left open lays the shared handle out at its own size.
        vcx.update(|w, _| w.remove_window());
        vcx.run_until_parked();
    }
    assert_eq!(NAV_ROW, 34.0, "the row pitch is kept");
}

/// The metric each drawn handle names (Usage's cards `usage-stat-<name>:<value>`, the Runs section's
/// `metrics-stat-<name>`), and the ones named twice.
fn twice(sels: &[String]) -> Vec<String> {
    let mut names: Vec<String> = sels
        .iter()
        .filter_map(|s| s.strip_prefix("usage-stat-").and_then(|r| r.split_once(':')).map(|(n, _)| n).or_else(|| s.strip_prefix("metrics-stat-")))
        .map(str::to_string)
        .collect();
    names.sort();
    let mut seen = names.clone();
    seen.dedup();
    for n in &seen {
        let at = names.iter().position(|m| m == n).unwrap();
        names.remove(at);
    }
    names.dedup();
    names
}

/// The Runs card said 2,314 and the Runs section 27, both under "Last 30 days" (an earlier change removed
/// exactly this duplicate). One Runs figure; the top cards keep Tokens. No settings page draws
/// the same metric twice.
#[gpui::test]
fn no_settings_page_draws_a_metric_twice(cx: &mut gpui::TestAppContext) {
    // Planted control: a card and a section naming runs are caught, a card and a value of another name are not.
    assert_eq!(twice(&["usage-stat-runs:12".into(), "metrics-stat-runs".into(), "usage-stat-0".into(), "metrics-stat-done".into()]), ["runs"]);
    let pages = every_page(cx);
    assert!(pages.iter().any(|p| p.has("metrics-summary")), "control: a page draws the Runs section");
    let bad: Vec<String> = pages.iter().filter_map(|p| {
        let twice = twice(&p.sels.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>());
        (!twice.is_empty()).then(|| format!("{}: {twice:?}", p.slug))
    }).collect();
    assert!(bad.is_empty(), "the same metric drawn twice: {bad:?}");
}

/// Each second line drawn narrower than its words (by more than a pixel), as "page: words".
#[cfg(target_os = "macos")]
fn cut_lines(p: &Drawn) -> Vec<String> {
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    let mut out = Vec::new();
    for ((sel, words, _), want) in p.details.iter().zip(&p.widths) {
        let k = seen.entry(sel.as_str()).or_default();
        let clip = format!("{sel}-clip");
        let Some(b) = p.sels.iter().filter(|(s, _)| *s == clip).nth(*k).map(|(_, b)| *b) else { continue };
        *k += 1;
        let w = f32::from(b.size.width);
        if w > 0.0 && w + 1.0 < *want {
            out.push(format!("{}: {words:?} ({w:.0} of {want:.0})", p.slug));
        }
    }
    out
}

/// 601h: "New worktree branches are named seq/ plus the chat's number, such as seq/42. Press Enter
/// t..." was cut. One short line each, and a helper line is never cut. No row's second line on any
/// settings page is cut at the default window. The Mac's text system and the app's own face, so the words measure as
/// they draw (the test text system gives every letter one width, wider than Inter's).
#[cfg(target_os = "macos")]
#[test]
fn no_helper_line_is_cut_at_the_default_window() {
    // Planted control: a line laid out narrower than its words is caught, one with room is not.
    let probe = |w: f32| Drawn { slug: "probe".into(), sels: vec![("r-detail-clip".into(), gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(w), gpui::px(18.))))], details: vec![("r-detail".into(), "words".into(), Role::META)], widths: vec![120.] };
    assert_eq!(cut_lines(&probe(80.)).len(), 1);
    assert!(cut_lines(&probe(120.)).is_empty());
    let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
    app.update(nova_kit::typeface::register);
    let pages = every_page(&mut app);
    assert!(pages.iter().map(|p| p.details.len()).sum::<usize>() > 50, "control: the pages draw second lines");
    let cut: Vec<String> = pages.iter().flat_map(cut_lines).collect();
    assert!(cut.is_empty(), "helper lines cut at {WINDOW_W}x{WINDOW_H}: {cut:#?}");
}

/// Every page title written in the settings code (`column("...")`).
fn literal_titles() -> Vec<String> {
    let mut out: Vec<String> = settings_sources().iter().flat_map(|(_, src)| args_of(src, "column(\"")).collect();
    out.sort();
    out.dedup();
    out
}

/// 625: a page titled "Developer" under a lit Providers row. The rail lights
/// the row you are on. A page under a title the code writes lights the rail row of that name, or none.
#[gpui::test]
fn each_rail_row_lights_only_on_its_own_page(cx: &mut gpui::TestAppContext) {
    let titles = literal_titles();
    assert!(titles.iter().any(|t| t == "Providers") && titles.iter().any(|t| t == "Usage"), "control: the titles are read: {titles:?}");
    let pages = every_page(cx);
    let mut checked = 0;
    let mut bad = Vec::new();
    for p in &pages {
        let Some(title) = p.sels.iter().find_map(|(s, _)| s.strip_prefix("settings-title:")) else { continue };
        if !titles.iter().any(|t| t == title) {
            continue;
        }
        checked += 1;
        match p.lit_row() {
            Some(row) if row != title => bad.push(format!("{}: titled {title:?} under the lit {row:?} row", p.slug)),
            _ => {}
        }
    }
    assert!(checked > 20, "control: most pages are checked ({checked})");
    assert!(pages.iter().any(|p| p.lit_row() == Some("Providers")), "control: a lit row is read");
    assert!(bad.is_empty(), "a page under another row's light: {bad:#?}");
}

/// 610: a model list under the highlighted Providers tab. The model list has its
/// own tab, "Models". Every page that draws the Models tabs lights the tab that opens that page.
#[gpui::test]
fn every_models_tab_page_lights_its_own_tab(cx: &mut gpui::TestAppContext) {
    let pages = every_page(cx);
    let tabbed: Vec<&Drawn> = pages.iter().filter(|p| p.has("models-tabs-glide")).collect();
    assert!(tabbed.len() >= developer::MODELS_TABS.len(), "control: each tab's page draws the tabs ({})", tabbed.len());
    let bad: Vec<String> = tabbed
        .iter()
        .filter_map(|p| {
            let lit = p.lit_tab().map(|i| developer::MODELS_TABS[i]);
            match lit {
                Some((_, slug)) if parse(slug).0 == parse(&p.slug).0 => None,
                _ => Some(format!("{}: the {:?} tab lit", p.slug, lit.map(|t| t.0))),
            }
        })
        .collect();
    assert!(bad.is_empty(), "a Models tab lit over another tab's page: {bad:#?}");
}

/// One choice, one look: a control that narrows a list is the kit's filter, a row of chips; one that
/// switches a view is the track. Tools' filter and Skills' categories narrow their lists. Control: on
/// the Tools page its own tabs, a view switch, draw the track's sliding pill.
#[gpui::test]
fn the_list_filters_are_chips(cx: &mut gpui::TestAppContext) {
    cx.update(nova_kit::theme::init);
    for (scene, id, chips) in [("614", "tool-filter", 3), ("612", "skill-filter", 3)] {
        let route = (crate::find(scene).unwrap_or_else(|| panic!("scene {scene}")).route)();
        let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        settle(vcx);
        let drawn: Vec<String> = vcx.debug_selectors().into_iter().map(|(s, _)| s).collect();
        for i in 0..chips {
            assert!(drawn.contains(&format!("{id}-seg{i}")), "{scene}: the filter's chip {i} is drawn");
        }
        assert!(!drawn.contains(&format!("{id}-glide")), "{scene}: {id} narrows a list, so it is chips with no sliding pill");
        if scene == "614" {
            assert!(drawn.iter().any(|s| s == "tools-tabs-glide"), "control: Tools' tabs, a view switch, draw the track's pill");
        }
        vcx.update(|w, _| w.remove_window());
    }
}

/// Empty-state filler: a literal starting "No", "None" or "Nothing" that says "yet".
fn says_yet(lit: &str) -> bool {
    let first = lit.split_whitespace().next().unwrap_or("");
    matches!(first, "No" | "None" | "Nothing") && lit.split(|c: char| !c.is_alphanumeric()).any(|w| w == "yet")
}

/// No empty-state filler (Reason 04 and 05 show only the add action under an
/// empty section). No settings source ships a "No X yet" line.
#[test]
fn no_settings_string_says_no_x_yet() {
    // Planted controls: the lexer reads literals past comments and char literals; the rule catches filler only.
    assert_eq!(literals("let a = '\"'; // \"No tools yet\"\nlet b = \"No one \\\n    yet\"; /* \"x\" */ let c = r#\"None yet\"#;"), ["No one yet", "None yet"]);
    assert!(says_yet("No skills yet") && says_yet("Nothing detected yet") && says_yet("None yet"));
    assert!(!says_yet("No runs") && !says_yet("Not set up yet") && !says_yet("No skills match"));
    let bad: Vec<String> = settings_sources().iter().flat_map(|(f, src)| literals(src).into_iter().filter(|l| says_yet(l)).map(move |l| format!("{f}: {l:?}"))).collect();
    assert!(bad.is_empty(), "empty-state filler: {bad:#?}");
}

/// "agents" where it means the Pilots: after "let", "run" or "to", or before what a Pilot does.
fn calls_pilots_agents(lit: &str) -> bool {
    if !lit.contains(' ') {
        return false;
    }
    let w: Vec<String> = lit.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    (0..w.len()).any(|i| {
        w[i] == "agents"
            && (i > 0 && matches!(w[i - 1].as_str(), "let" | "run" | "to")
                || w.get(i + 1).is_some_and(|n| matches!(n.as_str(), "run" | "use" | "can" | "may" | "read" | "work" | "act" | "running")))
    })
}

/// The old names for sub-threads: "side chat" and the block's "Lineage".
fn old_sub_thread_name(lit: &str) -> bool {
    lit.to_lowercase().contains("side chat") || lit.split(|c: char| !c.is_alphanumeric()).any(|w| w == "Lineage")
}

/// Child threads were called sub-threads, side chats and Lineage, and Pilots were called agents on
/// Devices and Browser. "Sub-threads" everywhere and "Pilots", never "agents", for the bots;
/// the coding CLIs stay apps. No settings string (nor the chat's block heads) says otherwise.
#[test]
fn settings_say_pilots_and_sub_threads() {
    // Planted controls: each rule catches its old word and passes the coding apps' own.
    assert!(calls_pilots_agents("Let agents use the browser") && calls_pilots_agents("Where agents run") && calls_pilots_agents("Available to agents"));
    assert!(calls_pilots_agents("{n} agents running") && calls_pilots_agents("Run agents on this computer"));
    assert!(!calls_pilots_agents("Agents allowed") && !calls_pilots_agents("Top agents") && !calls_pilots_agents("agents/rules"));
    assert!(old_sub_thread_name("Archive finished side chats") && old_sub_thread_name("Lineage"));
    assert!(!old_sub_thread_name("lineage") && !old_sub_thread_name("Sub-threads"));
    let obs = std::fs::read_to_string(scenes_src().join("chat/obs.rs")).unwrap();
    let mut files = settings_sources();
    files.push(("chat/obs.rs".into(), shipped(&obs).to_string()));
    let bad: Vec<String> = files
        .iter()
        .flat_map(|(f, src)| literals(src).into_iter().filter(|l| calls_pilots_agents(l) || old_sub_thread_name(l)).map(move |l| format!("{f}: {l:?}")))
        .collect();
    assert!(bad.is_empty(), "Pilots called agents, or sub-threads by an old name: {bad:#?}");
}

/// 620: "New chat", where the sidebar says "New". The shortcut reads as the sidebar
/// does. Each sidebar row with a shortcut is drawn on Shortcuts in the sidebar's word.
#[gpui::test]
fn shortcuts_name_an_action_as_the_sidebar_does(cx: &mut gpui::TestAppContext) {
    let vcx = &mut sheet_at("shortcuts", WINDOW_W, WINDOW_H, cx);
    let drawn: Vec<String> = vcx.debug_selectors().into_iter().map(|(s, _)| s).collect();
    let specs: Vec<&str> = data::SHORTCUTS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.1)).collect();
    let mut checked = 0;
    let mut bad = Vec::new();
    for item in crate::fixtures::sample_sidebar().nav {
        let Some(meta) = item.meta else { continue };
        let Some(i) = specs.iter().position(|k| nova_kit::shortcut(k) == meta) else { continue };
        checked += 1;
        let says = drawn.iter().find_map(|s| s.strip_prefix(&format!("shortcut-{i}-says:")).map(str::to_string));
        if says.as_deref() != Some(item.label.as_ref()) {
            bad.push(format!("the sidebar's {:?} reads {says:?}", item.label));
        }
    }
    assert!(checked >= 2, "control: the sidebar and Shortcuts share keys ({checked})");
    assert!(drawn.iter().any(|s| s.starts_with("shortcut-0-says:")), "control: the rows are read");
    assert!(bad.is_empty(), "{bad:?}");
}

/// The rail's wait for its first layout asks a few frames and then rests. A rail whose draws never saw its size for
/// all those frames, and that is laid out in a draw nothing follows, kept no fold fade, because only a later draw reads
/// its size. The draw that lays it out asks for one more frame, so the fade comes with no other redraw.
#[gpui::test]
fn a_rail_laid_out_after_its_wait_is_spent_still_gets_its_fade(cx: &mut gpui::TestAppContext) {
    let (w, h) = (WINDOW_MIN_W, 480.);
    let mut vcx = sheet_at("general", w, h, cx);
    // A fresh handle before a draw: that draw reads a rail never laid out, as one 0 high does. The frame the draw
    // before asked for is delivered first, so a draw only adds what it asks for itself.
    let unlaid = |vcx: &mut gpui::VisualTestContext| {
        vcx.update(|w, cx| {
            w.simulate_next_frame(cx);
            cx.set_global(NavScroll(gpui::ScrollHandle::new()));
            w.refresh();
            w.draw(cx).clear(cx);
        })
    };
    for _ in 0..nova_kit::motion::LAYOUT_RETRIES {
        unlaid(&mut vcx);
    }
    unlaid(&mut vcx);
    let rail = vcx.update(|_, cx| nav_scroll(cx).bounds());
    assert!(rail.size.height > gpui::px(0.), "control: the last draw laid the rail out: {rail:?}");
    // The frames asked for, delivered as the display does, until none is asked (at most 40).
    for _ in 0..40 {
        if vcx.update(|w, cx| w.simulate_next_frame(cx)) == 0 {
            break;
        }
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("settings-nav-fade-bottom").is_some(), "{w}x{h}: rows below, so the rail's foot fades");
    vcx.update(|w, _| w.remove_window());
    vcx.run_until_parked();
}
