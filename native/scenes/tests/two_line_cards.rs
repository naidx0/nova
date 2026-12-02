//! #506: two-line cards — (the Add provider presets are one-line tiles since Nov 22) every two-line card in
//! the scene source goes through `card::title_detail` (found by a scan of the source).
//! #571: the scan also sees rows that place a title line and a detail line one by one at one x, and
//! (round 2) it is keyed on the property, not on a style name: `two_line_scan/mod.rs` states the
//! property, the rules and the blind spots that remain.

#[path = "two_line_scan/mod.rs"]
mod two_line_scan;

use gpui::{px, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use two_line_scan::{
    files_under, placed, stacked, test_module_files, title_over_detail, without_test_modules, Kit,
    NL,
};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    cx
}

fn b(cx: &mut VisualTestContext, s: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"))
}

/// Contract change (T3 Code's Add provider): a preset is a one-line tile in the provider grid, its name
/// centred in the tile; its plain words moved to the note under the grid.
#[gpui::test]
fn the_add_provider_preset_is_a_one_line_tile(cx: &mut TestAppContext) {
    let cx = open(cx, Route::SettingsPage("providers/add-menu".into()));
    let tile = b(cx, "add-preset-Ollama");
    let name = b(cx, "add-preset-Ollama-name");
    assert_eq!(tile.size.height, px(nova_scenes::pages::settings::master_detail::TILE_H), "one tile height");
    let (tc, nc) = (f32::from(tile.center().y), f32::from(name.center().y));
    assert!((tc - nc).abs() <= 1.0, "the name sits centred in its tile: {tc} vs {nc}");
}

#[gpui::test]
fn the_workspace_switcher_row_stands_two_lines_tall(cx: &mut TestAppContext) {
    let cx = open(cx, Route::Foundation("009"));
    assert_eq!(
        b(cx, "ws-row-0").size.height,
        px(nova_kit::controls::card::TWO_LINE_ROW_H),
        "a name over its role is a two-line row"
    );
}

/// Layouts the scan finds that are not a title line over its detail line, each with why: the file,
/// a fragment of the flagged source and the reason. An entry that no longer matches anything fails.
const NOT_A_CARD: &[(&str, &str, &str)] = &[
    ("chat/items.rs", "label(\"Output\", Role::META", "a peer's message row over its Output chip line: the row and the chip's own labelled line, not a title over a detail"),
    ("chat/peer.rs", "label(p.text.clone(), Role::BODY", "a pending chat message: who said it over what was said"),
    ("pages/automations/draft.rs", "line_height(u(nova_kit::typeface::line_of(Role::MESSAGE)))", "a chat message: the sender and time over the message paragraph, which wraps on the message's 24 line"),
    ("pages/home/limits.rs", "parted(crate::chat::details::window_words(&w.label), Role::NAME", "a limit card's figure: the window's name over its big percent used, a stat like T3 Code's, not a title over a detail"),
    ("pages/home/docs.rs", ".child(head.to_string())", "a doc card's thumbnail: a picture of the doc's page, its first line over the lines after it at the page's own size, not a title over a detail"),
    ("pages/settings/account.rs", "Drop an export here", "the import drop zone: a glyph, a prompt and the file types, centred, already 8 apart"),
    ("pages/settings/skills.rs", r#"meta("Steps", cx)"#, "the skill panel: its head row, then 18 lower the label of the Steps list, a section label, not the head's detail"),
    ("pages/tokens.rs", r#"label("motion""#, "the token sheet: one label, Reduced motion, broken over two lines of the same role and ink"),
    ("pages/surfaces/preview.rs", "Launch lift", "the tool card: two form rows at x 20 whose centres are 62.6 apart (146.2 and 208.8) with a slider between"),
];

/// Title lines over a detail line that round 2 of #571 found and did not convert: real misses, each
/// still on its old gap, to be converted by #602. This list is debt, not a ruling, and a ratchet:
/// every entry (file, fragment, what it draws) must match exactly one site the scan finds, so an
/// entry cannot hide a second miss and cannot outlive its site; a miss not listed fails. An entry
/// leaves when its site goes through `card::title_detail` (or `DETAIL_GAP`); #602 empties it.
const NOT_YET: &[(&str, &str, &str)] = &[
    (
        "chat/search.rs",
        "emphasised(&r.snippet",
        "a search hit: its title over its snippet, two 17 px boxes with no gap",
    ),
    (
        "pages/automations/detail.rs",
        "auto-answer",
        "the answer card: the verdict over what it did, 4 apart",
    ),
    (
        "pages/settings/skills.rs",
        "label(s.line, Role::SECONDARY",
        "the skill tile: its name over its one-line description",
    ),
];

fn scene_files() -> Vec<(String, String)> {
    files_under(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
}

/// What the kit and the scenes say about text: read from their source, never listed here.
fn kit() -> Kit {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../kit/src");
    let mut files: Vec<_> = files_under(&root)
        .into_iter()
        .map(|(r, s)| (format!("kit:{r}"), s))
        .collect();
    files.extend(scene_files());
    Kit::read(&files)
}

/// Where a two-line row lives: every container in the scene source that stacks exactly two text
/// lines, a title over its detail, by hand (#506), and every parent that pins two at one x (#571),
/// derived by scanning, never listed. The scan reads all the non-test code of every file: only test
/// modules are cut, by their braces (or whole, when a test module is a file of its own). A new row
/// that skips `card::title_detail` (or `DETAIL_GAP`) fails here.
#[test]
fn every_two_line_row_goes_through_the_one_block() {
    let (files, kit) = (scene_files(), kit());
    let items = files
        .iter()
        .find(|(r, _)| r == "chat/items.rs")
        .map(|(_, s)| without_test_modules(s).0)
        .unwrap_or_default();
    assert!(
        items.contains("fn denied_card"),
        "the scan reads chat/items.rs past its first test marker"
    );
    assert!(
        !files.iter().any(|(r, _)| r == "pages/automations/tests.rs"),
        "a test module in its own file is left out"
    );
    let known: Vec<_> = NOT_A_CARD.iter().chain(NOT_YET).collect();
    let (mut bad, mut used) = (Vec::new(), vec![0usize; known.len()]);
    for (rel, src) in &files {
        for (line, span) in stacked(src, rel, &kit)
            .into_iter()
            .chain(placed(src, rel, &kit))
        {
            match known
                .iter()
                .position(|(f, frag, _)| f == rel && span.contains(frag))
            {
                Some(i) => used[i] += 1,
                None => bad.push(format!("{rel}:{line}")),
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new(), "two text lines stacked by hand, not through card::title_detail (a new miss is not added to NOT_YET: convert it)");
    let stale: Vec<_> = known
        .iter()
        .zip(&used)
        .filter(|(_, u)| **u == 0)
        .map(|(e, _)| (e.0, e.1))
        .collect();
    assert_eq!(
        stale,
        Vec::<(&str, &str)>::new(),
        "exceptions the scan no longer finds"
    );
    let debt: Vec<_> = NOT_YET
        .iter()
        .zip(&used[NOT_A_CARD.len()..])
        .filter(|(_, u)| **u != 1)
        .map(|(e, u)| (e.0, e.1, *u))
        .collect();
    assert_eq!(
        debt,
        Vec::<(&str, &str, usize)>::new(),
        "each NOT_YET entry names exactly one site (#602 converts them)"
    );
}

/// The instrument's controls, over the derived set: every pair of roles the source declares, planted
/// in a column and pinned at one x, is flagged exactly when the second is not larger than the first
/// (so no role can be invisible); every text maker the source declares is seen; and the rules hold.
#[test]
fn the_scan_flags_every_role_pair_and_only_rows() {
    let kit = kit();
    let declared = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../kit/src/typeface.rs"),
    )
    .expect("typeface");
    let consts = without_test_modules(&declared)
        .0
        .matches(": Role = ")
        .count();
    assert!(
        consts > 0 && kit.roles.len() >= consts,
        "every kit role is read: {} of {consts}",
        kit.roles.len()
    );
    assert_eq!(
        (kit.roles.get("BODY"), kit.roles.get("SECONDARY")),
        (Some(&Some(14.0)), Some(&Some(13.0))),
        "sizes come from the constants"
    );
    for m in ["label", "styled", "mono", "meta", "timed"] {
        assert!(
            kit.makers.contains_key(m),
            "{m} is found as a text maker (a spot check of the derivation)"
        );
    }
    let hits = |src: &str| {
        (
            stacked(src, "x.rs", &kit).len(),
            placed(src, "x.rs", &kit).len(),
        )
    };
    for (a, sa) in &kit.roles {
        for (b, sb) in &kit.roles {
            let want = usize::from(title_over_detail(*sa, *sb));
            let col = format!("fn f() {{ div().flex().flex_col().child(label(x, {a}, c)).child(label(y, {b}, c)) }}");
            assert_eq!(hits(&col), (want, 0), "{a} over {b} in a column");
            // The onboarding device row's own shape (#571 round 2), for every pair.
            let pin = format!("fn f() {{ div().relative().child(div().absolute().left(u(54.5)).top(u(17.)).h(u(20.)).flex().items_center().child(label(x, {a}, c))).child(div().absolute().left(u(54.5)).top(u(34.)).h(u(20.)).flex().items_center().child(label(y, {b}, c))) }}");
            assert_eq!(hits(&pin), (0, want), "{a} over {b} pinned at one x");
        }
    }
    for m in kit.makers.keys() {
        let col = format!("fn f() {{ div().flex_col().child({m}(x, Role::BODY, c)).child({m}(y, Role::SECONDARY, c)) }}");
        assert_eq!(hits(&col), (1, 0), "{m} over {m}");
    }
    for (found, src) in [
        ((1, 0), "div().child(label(a, Role::BODY, c)).child(label(b, Role::SECONDARY, c))"),
        ((1, 0), "rows.child(clipped(label(a, Role::NAME, c), 9.)).flex_col().when(on || off, |d| d.child(label(b, Role::BODY, c)))"),
        // Contract change: this case named Home's `line` helper, deleted as dead code; `at` (surfaces/widgets.rs) is the
        // same kind of helper, a box pinned at its first argument, so the case reads the same shape.
        ((0, 1), "div().child(at(TEXT_X, 0.).child(label(a, ROW, c))).child(at(TEXT_X, 16.).child(match h { Some(h) => label(h, Role::META, c), None => meta(b, cx) }))"),
        ((0, 0), "div().flex_col().child(card::title_detail(label(a, Role::BODY, c), Some(meta(b, cx))))"),
        ((0, 0), "div().flex_col().child(icon(g)).child(label(a, Role::BODY, c)).child(Button::secondary(i, t))"),
        ((0, 0), "div().flex_col().child(label(a, Role::META, c)).child(label(v, VALUE, c)).child(label(n, Role::META, c))"),
        ((0, 0), "div().flex().child(label(a, Role::BODY, c)).child(label(b, Role::SECONDARY, c))"),
        // #733: an optional detail line is a line (531 turned the hero's subtitle into one and the scan lost it).
        ((1, 0), "div().flex_col().child(label(a, Role::BODY, c)).children(sub.map(|s| label(s, Role::SECONDARY, c).mt(u(10.))))"),
        ((1, 0), "div().flex_col().child(label(a, Role::BODY, c)).children(on.then(|| meta(b, cx)))"),
        ((0, 0), "div().flex_col().child(label(a, Role::BODY, c)).children(rows.iter().map(|s| label(s, Role::SECONDARY, c)))"),
        ((0, 0), "let xs = rows.iter(); div().flex_col().child(label(a, Role::BODY, c)).children(xs.map(|s| label(s, Role::SECONDARY, c)))"),
        ((0, 0), "div().flex_col().child(label(a, Role::BODY, c)).children(sub.map(|s| Button::secondary(s, t)))"),
        ((0, 0), "div().flex_col().gap(u(card::DETAIL_GAP)).child(label(a, Role::BODY, c)).child(label(b, Role::SECONDARY, c))"),
        ((0, 0), "div().flex_col().child(label(a, Role::BODY, c)).child(label(b, Role::BODY, c).whitespace_normal())"),
        ((0, 0), "div().child(at_x(TEXT_X).child(card::title_detail(label(a, ROW, c), Some(label(b, Role::META, c)))))"),
        ((0, 0), "div().child(div().absolute().left(u(46.)).child(label(a, Role::BODY, c))).child(div().absolute().right(u(46.)).child(meta(b, cx)))"),
        ((0, 0), "div().child(div().absolute().left(u(9.)).top(u(4.)).child(label(a, Role::BODY, c))).child(div().absolute().left(u(9.)).top(u(26. + card::DETAIL_GAP)).child(label(b, Role::BODY, c)))"),
    ] {
        assert_eq!(hits(&format!("fn f() {{ {src} }}")), found, "{src}");
    }
}

/// The instrument's own controls (#506 round 3: the scan once stopped at a file's first test marker
/// and did not see a title under `clipped(..)`): a card after a statement's `#[cfg(test)]`, one under
/// a wrapping helper, one behind a `let` and one whose title is inked text are found; the card inside
/// a test module (with a brace in a string and in a char) is not, nor one drawn through the block.
#[test]
fn the_scan_reads_past_test_markers_and_through_wrappers() {
    let src = r##"
fn a() {
    #[cfg(test)]
    probe();
    div().flex_col().child(label(a, Role::BODY, t.text1)).child(meta(b, cx))
}
#[cfg(test)]
mod tests {
    fn f() { let s = "}"; let c = '{'; div().flex_col().child(label(a, Role::BODY, t.text1)).child(meta(b, cx)) }
}
fn b() { div().flex_col().child(clipped(label(a, Role::SECTION, t.text1), 500.)).child(label(b, Role::META, t.text3)) }
fn c() { let n = label(a, Role::BODY, t.text1); div().flex_col().child(n).child(meta(b, cx)) }
fn d() { div().flex_col().child(div().h(u(17.)).text_color(t.text1).child(emphasised(&r.title, &q))).child(label(m, Role::CAPTION, t.text3)) }
fn e() { div().flex_col().child(card::title_detail(clipped(label(a, Role::BODY, t.text1), 9.), Some(meta(b, cx)))) }
"##;
    let lines: Vec<usize> = stacked(src, "x.rs", &kit())
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(
        lines,
        [5, 11, 12, 13],
        "past the marker, wrapped, bound and inked; not in the test module, not the block"
    );
    let (_, outline) = without_test_modules(&format!(
        "#[cfg(test)]{NL}mod tests;{NL}#[cfg(test)]{NL}pub(crate) mod real_tests;"
    ));
    assert_eq!(
        outline,
        ["tests", "real_tests"],
        "test modules declared without a body"
    );
    assert_eq!(
        test_module_files("pages/automations/mod.rs", &outline[..1]),
        [
            "pages/automations/tests.rs",
            "pages/automations/tests/mod.rs"
        ]
    );
    assert_eq!(
        test_module_files("chat/view.rs", &outline[..1]),
        ["chat/view/tests.rs", "chat/view/tests/mod.rs"]
    );
}
