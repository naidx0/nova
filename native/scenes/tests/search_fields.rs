//! Every search field in the app is a field a person types in, and its words narrow the list under it. Seven of them
//! were a drawn box that took no keys (the kit's `text_input`): Docs, Shortcuts, Tools, Memory, Members, Skills, and
//! "Add a model" under Agents, Models. The Docs and Skills fields are driven beside their own pages' tests; the rest
//! are driven here, on the sample data, through the window.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn open(cx: &mut TestAppContext, page: &'static str) -> (gpui::Entity<Nova>, VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let (view, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(page.into()), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
    vcx.run_until_parked();
    (view, vcx)
}

/// Clicks the search field `sel` and types `text` after what it holds.
fn type_in(vcx: &mut VisualTestContext, sel: &'static str, text: &str) {
    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.simulate_input(text);
    vcx.run_until_parked();
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

#[gpui::test]
fn the_shortcuts_search_narrows_the_list(cx: &mut TestAppContext) {
    let (_nova, mut vcx) = open(cx, "shortcuts");
    assert!(drawn(&mut vcx, "shortcut-0") && drawn(&mut vcx, "shortcut-7"), "every shortcut before a word is typed");
    type_in(&mut vcx, "search-shortcuts", "row");
    assert_eq!(vcx.update(|_, cx| nova_kit::controls::search_query("shortcuts", cx)), "row", "the field took the keys");
    assert!(drawn(&mut vcx, "shortcut-6") && drawn(&mut vcx, "shortcut-7"), "Next row and Previous row stay");
    assert!(!drawn(&mut vcx, "shortcut-0"), "New chat goes");
    type_in(&mut vcx, "search-shortcuts", "zzz");
    assert!(!drawn(&mut vcx, "shortcut-7") && drawn(&mut vcx, "shortcuts-none"), "no match, and the page says so");
}

#[gpui::test]
fn the_shortcuts_search_finds_a_whole_group_by_its_name(cx: &mut TestAppContext) {
    let (_nova, mut vcx) = open(cx, "shortcuts");
    type_in(&mut vcx, "search-shortcuts", "navigation");
    // General 0 to 3, Navigation 4 to 7.
    assert!(drawn(&mut vcx, "shortcut-4") && drawn(&mut vcx, "shortcut-7"), "the Navigation group's rows");
    assert!(!drawn(&mut vcx, "shortcut-3"), "and no other group's");
}

#[gpui::test]
fn the_members_search_narrows_the_list(cx: &mut TestAppContext) {
    let (_nova, mut vcx) = open(cx, "access");
    assert!(drawn(&mut vcx, "member-role-0"), "the members before a word is typed");
    type_in(&mut vcx, "search-members", "owner");
    assert!(drawn(&mut vcx, "member-role-0"), "the owner answers to their role");
    assert!(!drawn(&mut vcx, "member-role-1"), "and only the owner");
    type_in(&mut vcx, "search-members", " zzz");
    assert!(!drawn(&mut vcx, "member-role-0") && drawn(&mut vcx, "members-none"), "no match, and the list says so");
}

#[gpui::test]
fn the_tools_search_narrows_every_card(cx: &mut TestAppContext) {
    let (_nova, mut vcx) = open(cx, "tools");
    assert!(drawn(&mut vcx, "tools-connectors") && drawn(&mut vcx, "builtin-computer"), "every card before a word is typed");
    type_in(&mut vcx, "search-tools", "computer");
    assert!(drawn(&mut vcx, "builtin-computer"), "the Built in card answers to its rows");
    assert!(!drawn(&mut vcx, "tools-connectors"), "a card the word is not in is left out");
    type_in(&mut vcx, "search-tools", " zzz");
    assert!(!drawn(&mut vcx, "builtin-computer") && drawn(&mut vcx, "tools-none"), "no match, and the page says so");
}

#[gpui::test]
fn the_memory_search_narrows_the_notes(cx: &mut TestAppContext) {
    cx.update(|cx| nova_scenes::pages::memory::show_part(1, cx));
    let (_nova, mut vcx) = open(cx, "memory");
    assert!(!drawn(&mut vcx, "memory-none"));
    type_in(&mut vcx, "search-memory", "zzzz");
    assert_eq!(vcx.update(|_, cx| nova_kit::controls::search_query("memory", cx)), "zzzz", "the field took the keys");
    assert!(drawn(&mut vcx, "memory-none"), "no note has that word, and the page says so");
}

#[gpui::test]
fn add_a_model_under_agents_goes_to_where_a_model_is_added(cx: &mut TestAppContext) {
    let (nova, mut vcx) = open(cx, "agents/models");
    let b = vcx.debug_bounds("agents-add-model").expect("Add a model");
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(nova.read_with(&vcx, |n, _| n.route.clone()), Route::SettingsPage("providers".into()));
}

/// Every `.rs` file under `dir`.
fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The lines of `text` that draw the kit's picture of a field.
fn pictures(text: &str) -> Vec<usize> {
    // A call of `text_input` itself: a longer name that ends the same way (`has_focused_text_input`) is another thing.
    let calls = |l: &str| l.match_indices("text_input(").any(|(at, _)| !l[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_'));
    text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//") && calls(l)).map(|(i, _)| i + 1).collect()
}

/// No screen draws the kit's `text_input`, which is a picture of a field: a search box a person cannot type in.
#[test]
fn no_screen_draws_a_field_that_takes_no_keys() {
    assert_eq!(pictures("    .child(text_input(\"Search\", None, None, cx))\n    // text_input( in a note\n"), [1], "the scan finds a planted one");
    assert!(pictures("    .child(search_input(KEY, \"Search\", cx))\n").is_empty(), "and passes the real field");
    assert!(pictures("    if window.has_focused_text_input() {\n").is_empty(), "and a question about focus, which draws nothing");
    assert_eq!(pictures("    controls::text_input(\"Search\", None, None, cx)\n"), [1], "a call by its path is still found");
    let mut files = Vec::new();
    sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    assert!(files.len() > 100, "the scan read the scenes' sources: {}", files.len());
    let found: Vec<String> = files.iter().flat_map(|f| pictures(&std::fs::read_to_string(f).unwrap()).into_iter().map(move |l| format!("{}:{l}", f.display()))).collect();
    assert!(found.is_empty(), "a drawn field that takes no keys: {found:?}");
}
