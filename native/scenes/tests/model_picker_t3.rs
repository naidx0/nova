//! The composer's model picker in T3 Code's shape, on our own kit. Search filters across providers and
//! groups the matches by provider; the list holds only providers Settings has switched on (`providers.off`); the keys
//! pick; "Manage providers" opens Settings > Providers. Scene data; points the UI settings at a test folder.
//!
//! The layered picker (as in T3 Code: provider, favourites, models and reasoning levels, with the permission access
//! modes at the bottom): a rail
//! of the Favourites star and the agents, the chosen agent's current models, the highlighted model's reasoning levels,
//! and a bar with the access button under them.

use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_data::seq_shell::agents::AUTO;
use nova_data::testing::TestDir;
use nova_kit::overlays::{self, Align, Placement, Rect, Side};
use nova_scenes::pages::foundations::composer::{levels_of, shared_picker, OnPick, SELECTOR_ID};
use nova_scenes::pages::foundations::{model_menu, settings};
/// Settings > Providers' key for the providers switched off.
const OFF_KEY: &str = "providers.off";
/// Settings > Models' stars: each test starts with none (a star is a favourite at the menu's top).
const STARRED_KEY: &str = "models.starred";
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

static TURN: Mutex<()> = Mutex::new(());

type Heard = std::rc::Rc<std::cell::RefCell<Vec<(String, usize)>>>;

fn data_dir() {
    static DIR: std::sync::OnceLock<TestDir> = std::sync::OnceLock::new();
    let d = DIR.get_or_init(|| TestDir::new(format!("picker-t3-{}", std::process::id())));
    std::env::set_var("SEQUENCE_DATA", d.path());
    settings::enable_for_this_test();
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        });
    }
}

fn drawn(cx: &mut VisualTestContext, s: &str) -> bool {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some()
}

fn at(cx: &mut VisualTestContext, s: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()))
}

fn click(cx: &mut VisualTestContext, s: &str) {
    let b = cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    frames(cx);
}

fn point(cx: &mut VisualTestContext, s: &str) {
    let b = at(cx, s).unwrap_or_else(|| panic!("{s} is drawn"));
    cx.simulate_mouse_move(b.center(), None, Modifiers::none());
    frames(cx);
}

fn open<'a>(off: &str, cx: &'a mut TestAppContext) -> (Entity<Nova>, &'a mut VisualTestContext, Heard) {
    data_dir();
    settings::set(OFF_KEY, off);
    settings::set(STARRED_KEY, "");
    cx.update(nova_kit::init);
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    frames(cx);
    let heard: Heard = Default::default();
    let sink = heard.clone();
    let on_pick: OnPick = std::rc::Rc::new(move |name, _, effort, _, _, _| sink.borrow_mut().push((name.to_string(), effort)));
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        model_menu::open(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "Sonnet 5.5", on_pick, None, w, cx);
    });
    frames(cx);
    (nova, cx, heard)
}

type Set = std::rc::Rc<std::cell::RefCell<Vec<(String, &'static str)>>>;

/// Opens the picker over `anchor` (from the layer's size) on `side`, as the composer does: the real registry with every
/// agent offered, the thread on Opus 5.5, and the box's access, Claude Code's runs at Auto now; every level an agent
/// takes is heard in `set`, every pick in `heard`.
fn menu_at(cx: &mut VisualTestContext, anchor: impl Fn(f32, f32) -> Rect, side: Side, heard: &Heard, set: &Set) {
    let (sink, said) = (heard.clone(), set.clone());
    let on_pick: OnPick = std::rc::Rc::new(move |name, _, effort, _, _, _| sink.borrow_mut().push((name.to_string(), effort)));
    let access = model_menu::Access {
        now: std::rc::Rc::new(|_, _| Some(&AUTO)),
        set: std::rc::Rc::new(move |kind, level, _, _| said.borrow_mut().push((kind.to_string(), level.id))),
    };
    let hooks = model_menu::Hooks { access: Some(access), ids: Some(("claude".into(), "claude-opus-5-5".into())), ..Default::default() };
    cx.update(|w, cx| {
        overlays::close_all(w, cx);
        let (lw, lh) = overlays::layer_size(cx);
        model_menu::open_with(anchor(lw, lh), Placement::new(side, Align::End).gap(8.0), "Opus 5.5", on_pick, hooks, None, w, cx);
        shared_picker(cx).update(cx, |p, _| p.connected = None);
    });
    frames(cx);
}

/// [`open`] on the real registry with every agent offered, and the box's access ([`menu_at`] over a thread's box).
fn open_with_access<'a>(tag: &str, cx: &'a mut TestAppContext) -> (Entity<Nova>, &'a mut VisualTestContext, Heard, Set) {
    data_dir();
    settings::set(OFF_KEY, "");
    settings::set(STARRED_KEY, "");
    cx.update(nova_kit::init);
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp(tag), cx));
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.simulate_resize(size(px(nova_kit::units::WINDOW_W), px(nova_kit::units::WINDOW_H)));
    frames(cx);
    let (heard, set): (Heard, Set) = Default::default();
    menu_at(cx, |lw, lh| Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Side::Top, &heard, &set);
    (nova, cx, heard, set)
}

/// Scrolls the list, as a wheel does, until the row `s` is whole inside it.
fn scroll_to(cx: &mut VisualTestContext, s: &str) {
    for _ in 0..12 {
        let (list, row) = (at(cx, "model-menu-list").expect("the list"), at(cx, s).unwrap_or_else(|| panic!("{s} is drawn")));
        if row.top() >= list.top() - px(0.5) && row.bottom() <= list.bottom() + px(0.5) {
            return;
        }
        let by = if row.top() < list.top() { 60. } else { -60. };
        cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(by))), ..Default::default() });
        frames(cx);
    }
    panic!("{s} scrolls into the list");
}

/// The names the list draws, top to bottom.
fn rows_drawn(cx: &mut VisualTestContext, names: &[String]) -> Vec<String> {
    let mut on: Vec<(gpui::Pixels, String)> = names.iter().filter_map(|n| at(cx, &format!("model-menu-row-{n}")).map(|b| (b.top(), n.clone()))).collect();
    on.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    on.into_iter().map(|(_, n)| n).collect()
}

/// Every model name the registry lists for `agent`, as the picker shows it.
fn names_of(cx: &mut VisualTestContext, agent: &str) -> Vec<String> {
    let listed = cx.update(|_, cx| nova_scenes::pages::foundations::data::model_providers(cx.global::<nova_kit::Theme>().text1));
    listed.iter().filter(|p| p.agent.as_ref() == agent).flat_map(|p| p.models.iter().map(|m| m.0.to_string())).collect()
}

/// Access, as in T3 Code, is chosen at the model picker and routes to that agent's own permission system. Contract
/// change (the permission access modes sit at the bottom; the pills under the list were cut off by the
/// window): the bar under the picker holds one access button named for the level the chosen model's agent runs at, and
/// its popover holds that agent's own levels. Claude Code's three and its Plan; Codex's own three, Read only and no
/// Accept edits; Pi runs every call unasked, so Full access alone, lit as its nearest to Auto, and a pick of its model
/// carries that to it. Escape closes the popover before the picker.
#[gpui::test]
fn the_picker_lists_only_the_chosen_models_agents_access(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, set) = open_with_access("picker-t3-access-lists", cx);
    assert!(drawn(cx, "model-menu-access:Auto"), "the bar names the level Claude Code's runs take");
    assert!(!drawn(cx, "model-menu-access-pop") && !drawn(cx, "model-menu-access-Auto"), "the levels wait behind the button");
    click(cx, "model-menu-access");
    assert!(drawn(cx, "model-menu-access-pop"), "a press opens the popover");
    for (word, lit) in [("Full access", "off"), ("Auto", "on"), ("Accept edits", "off"), ("Plan", "off")] {
        assert!(drawn(cx, &format!("model-menu-access-{word}:{lit}")), "Claude Code: {word} {lit}");
    }
    assert!(!drawn(cx, "model-menu-access-Read only"), "Read only is Codex's");
    cx.simulate_keystrokes("escape");
    frames(cx);
    assert!(!drawn(cx, "model-menu-access-pop") && drawn(cx, "model-menu"), "Escape closes the popover, the picker stays");
    click(cx, "model-menu-tab-Codex");
    click(cx, "model-menu-access");
    for (word, lit) in [("Full access", "off"), ("Auto", "on"), ("Read only", "off")] {
        assert!(drawn(cx, &format!("model-menu-access-{word}:{lit}")), "Codex: {word} {lit}");
    }
    assert!(!drawn(cx, "model-menu-access-Accept edits") && !drawn(cx, "model-menu-access-Plan"), "Codex lacks them");
    click(cx, "model-menu-access-Read only");
    assert_eq!(set.borrow().last().cloned(), Some(("codex".to_string(), "read-only")), "Codex takes its Read only");
    assert!(drawn(cx, "model-menu-access-pop") && drawn(cx, "model-menu-access:Read only"), "the popover stays, the button says it");
    cx.simulate_input("pi default");
    frames(cx);
    assert!(drawn(cx, "model-menu-row-Pi default"), "control: the search lands on Pi's model");
    assert!(drawn(cx, "model-menu-access-Full access:on"), "Pi: Full access, lit");
    assert!(!drawn(cx, "model-menu-access-Auto") && !drawn(cx, "model-menu-access-Read only"), "Pi lacks the others");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert_eq!(heard.borrow().last().map(|h| h.0.clone()).as_deref(), Some("Pi default"), "control: Pi's model is picked");
    assert_eq!(set.borrow().last().cloned(), Some(("pi".to_string(), "skip")), "Pi takes Full access");
}

/// The access popover is a short labelled list, as T3 Code's access choice and our Reasoning column (coordinator,
/// Nov 30: "Four unlabeled icons make you hover to learn what each means"): one row a level, top to bottom, each its
/// icon and word with its one line under the word; a check on the level the agent runs at; "Default" on the level
/// its runs take with nothing picked (the box's mode on that agent).
#[gpui::test]
fn the_access_popover_lists_each_level_with_its_line_its_default_and_a_check(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, _, _) = open_with_access("picker-t3-access-rows", cx);
    click(cx, "model-menu-access");
    let levels = seq_providers::access_levels("claude");
    assert!(levels.len() >= 3, "control: Claude Code has levels to list");
    let default = cx.update(|_, cx| nova_data::seq_shell::agents::run_access("claude", nova_scenes::chat::turn::box_mode(cx), None)).expect("a default level");
    let rows: Vec<_> = levels.iter().map(|l| at(cx, &format!("model-menu-access-{}", l.word)).unwrap_or_else(|| panic!("{} has its row", l.word))).collect();
    for (pair, l) in rows.windows(2).zip(levels.iter().skip(1)) {
        assert!(pair[1].top() >= pair[0].bottom() - px(0.5) && (pair[1].left() - pair[0].left()).abs() < px(0.5), "{} under the one before, a list: {:?} {:?}", l.word, pair[0], pair[1]);
    }
    for (l, row) in levels.iter().zip(&rows) {
        let word = at(cx, &format!("model-menu-access-word-{}", l.word)).unwrap_or_else(|| panic!("{}'s word", l.word));
        let note = at(cx, &format!("model-menu-access-note-{}", l.word)).unwrap_or_else(|| panic!("{}'s line", l.word));
        assert!(note.top() >= word.bottom() - px(0.5) && note.bottom() <= row.bottom() + px(0.5), "{}: its line under its word, in its row: {word:?} {note:?} {row:?}", l.word);
        assert!(at(cx, &format!("model-menu-access-icon-{}", l.word)).is_some_and(|i| i.right() <= word.left()), "{}: its icon before its word", l.word);
        let lit = l.id == AUTO.id;
        assert_eq!(drawn(cx, &format!("model-menu-access-check-{}", l.word)), lit, "{}: a check only on the level the agent runs at", l.word);
        assert_eq!(drawn(cx, &format!("model-menu-access-default-{}", l.word)), l.id == default.id, "{}: Default only on {}", l.word, default.word);
    }
}

/// The access popover keeps its words inside its edge at every text size and at the smallest window (720 x 480): it
/// stands inside the window, and at Large every named element in it ends
/// inside its list, the list stands inside the popover's padding, and a level's line wider than its room wraps (it is
/// two lines tall or more), never runs on past the edge (coordinator, Nov 30: "Runs commands and edits without asking."
/// ran past the right border).
#[gpui::test]
fn the_access_popover_keeps_its_words_inside_at_large_text(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, _, _) = open_with_access("picker-t3-access-large", cx);
    let mut bad = Vec::new();
    // At the full window and the smallest one (720 x 480), each at Default and Large text.
    for (wide, high, size) in [(nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H), (720., 480.)].into_iter().flat_map(|(w, h)| [nova_kit::typeface::TextSize::Default, nova_kit::typeface::TextSize::Large].map(|s| (w, h, s))) {
        cx.simulate_resize(gpui::size(px(wide), px(high)));
        cx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
        let (heard, set): (Heard, Set) = Default::default();
        menu_at(cx, |lw, lh| Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Side::Top, &heard, &set);
        click(cx, "model-menu-access");
        let (pop, list) = (at(cx, "model-menu-access-pop").expect("the popover"), at(cx, "model-menu-access-list").expect("its list"));
        if pop.left() < px(0.) || pop.top() < px(0.) || pop.right() > px(wide) || pop.bottom() > px(high) {
            bad.push(format!("{wide}x{high} {size:?}: the popover {pop:?} runs out of the window"));
        }
        // Changed contract: a level's line that wraps can make the levels taller than the room over the menu's bar, and
        // then they scroll under a fade. What shows is the scroll box: it stands inside the padding, and the list runs
        // on under it only with the fade saying more is there.
        let shown = at(cx, "model-menu-access-scroll").expect("the levels' scroll box");
        if !(shown.left() > pop.left() && shown.right() < pop.right() && shown.top() > pop.top() && shown.bottom() < pop.bottom()) {
            bad.push(format!("{wide}x{high} {size:?}: the levels {shown:?} are not inside the popover's padding {pop:?}"));
        }
        if list.bottom() > shown.bottom() + px(0.5) && !drawn(cx, "model-menu-more-fade:access") {
            bad.push(format!("{wide}x{high} {size:?}: the levels {list:?} run on under {shown:?} with no fade"));
        }
        let mut notes = 0;
        for (name, b) in cx.debug_selectors() {
            // The popover's own elements (what is painted under it is the menu's).
            let own = name.starts_with("model-menu-access-") && pop.contains(&b.origin);
            if !own || name == "model-menu-access-pop" || name == "model-menu-access-list" {
                continue;
            }
            if let Some(word) = name.strip_prefix("model-menu-access-note-") {
                notes += 1;
                let level = seq_providers::access_levels("claude").iter().find(|l| l.word == word).expect("a Claude Code level");
                let z = nova_kit::units::zoom();
                let words = cx.update(|w, _| nova_kit::typeface::text_width(model_menu::access_note(level), nova_kit::controls::menu::HINT, w));
                let (room, tall) = (f32::from(b.size.width) / z, f32::from(b.size.height) / z);
                if words > room + 0.5 && tall < 2. * nova_kit::typeface::line_px(nova_kit::controls::menu::HINT) - 0.5 {
                    bad.push(format!("{wide}x{high} {size:?}: {word}'s line is {words} wide in {room} and one line tall: it runs past the edge"));
                }
            }
            if b.right() > list.right() + px(0.5) || b.bottom() > list.bottom() + px(0.5) {
                bad.push(format!("{wide}x{high} {size:?}: {name} {b:?} runs past the list {list:?}"));
            }
        }
        if notes == 0 {
            bad.push(format!("{wide}x{high} {size:?}: control: no level's line was measured"));
        }
        cx.simulate_keystrokes("escape");
        frames(cx);
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A provider's CLI runs headless, bound to its own permissions: a press is the chosen
/// model's agent's at once and keeps the menu open; a pick then carries it, or the picked agent's nearest where its CLI
/// lacks it: Claude Code's Plan is Codex's Read only (both ask). Contract change: the levels are in the bar's popover.
#[gpui::test]
fn a_pick_carries_the_pressed_access_to_the_agents_nearest(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, set) = open_with_access("picker-t3-access-carries", cx);
    click(cx, "model-menu-access");
    click(cx, "model-menu-access-Plan");
    assert_eq!(set.borrow().last().cloned(), Some(("claude".to_string(), "plan")), "Claude Code takes it");
    assert!(drawn(cx, "model-menu") && drawn(cx, "model-menu-access-Plan:on"), "the menu stays open, the press lit");
    click(cx, "model-menu-tab-Codex");
    assert!(drawn(cx, "model-menu-access:Read only"), "Codex's nearest, named on the button before the pick");
    click(cx, "model-menu-row-GPT-6.1 Sol");
    let picked = heard.borrow().last().map(|h| h.0.clone()).unwrap_or_default();
    assert_eq!(picked, "GPT-6.1 Sol", "control: the pressed Codex model is picked");
    assert_eq!(set.borrow().last().cloned(), Some(("codex".to_string(), "read-only")), "Codex lacks Plan: Read only");
}

/// Every level the popover offers reaches its CLI's own setting: Claude Code's as `--permission-mode` (Accept edits
/// `acceptEdits`, Plan `plan`; Full access and Auto none, the hub answers each call), Codex's as its approval policy and
/// sandbox. The subjects are the segments the popover draws, not a list of our own.
#[gpui::test]
fn each_offered_access_level_reaches_its_clis_own_setting(cx: &mut TestAppContext) {
    use seq_providers::{access_levels, claude, codex, AccountEnv, SessionSpec};
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, _, _) = open_with_access("picker-t3-access-cli", cx);
    let offered = |cx: &mut VisualTestContext, kind: &str| -> Vec<&'static seq_providers::AccessLevel> {
        click(cx, "model-menu-access");
        let on: Vec<_> = access_levels(kind).iter().filter(|l| drawn(cx, &format!("model-menu-access-{}", l.word))).collect();
        cx.simulate_keystrokes("escape");
        frames(cx);
        on
    };
    let spec = |kind: &str, l: &seq_providers::AccessLevel| {
        let mut s = SessionSpec::new(kind, AccountEnv::default());
        s.permission = Some(l.mode);
        s.access = Some(l.id);
        s
    };
    let claude_levels = offered(cx, "claude");
    let modes: Vec<_> = claude_levels.iter().map(|l| (l.word, claude::permission_mode(&spec("claude", l)))).collect();
    assert_eq!(modes, [("Full access", None), ("Auto", None), ("Accept edits", Some("acceptEdits")), ("Plan", Some("plan"))], "Claude Code");
    click(cx, "model-menu-tab-Codex");
    let codex_levels = offered(cx, "codex");
    let policies: Vec<_> = codex_levels
        .iter()
        .map(|l| {
            let p = codex::thread_start_params(&spec("codex", l));
            (l.word, p["approvalPolicy"].as_str().map(str::to_string), p["sandbox"].as_str().map(str::to_string))
        })
        .collect();
    let s = |v: &str| Some(v.to_string());
    assert_eq!(
        policies,
        [("Full access", s("never"), s("danger-full-access")), ("Auto", s("on-request"), s("workspace-write")), ("Read only", s("on-request"), s("read-only"))],
        "Codex"
    );
}

/// A Favourites star stands next to the agents, a bit
/// more layered. Contract change (was the favourites over the agents in the one list, leaving their agent's): the
/// rail's first item is the Favourites star, quiet while nothing is starred (a press then changes nothing). A star on
/// a row lists that model under the star, across agents, led by its agent's logo; it stays in its own agent's list
/// where it was; a pick there picks it.
#[gpui::test]
fn a_starred_model_lists_under_the_favourites_star(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, _) = open_with_access("picker-t3-favourites", cx);
    let (star, claude) = (at(cx, "model-menu-tab-Favourites").expect("the star"), at(cx, "model-menu-tab-Claude Code").expect("Claude Code"));
    assert!(star.bottom() <= claude.top(), "the star is first in the rail: {star:?} over {claude:?}");
    click(cx, "model-menu-tab-Favourites");
    assert!(drawn(cx, "model-menu-tab-Claude Code:on") && !drawn(cx, "model-menu-favourites"), "nothing starred: the star changes nothing");
    click(cx, "model-menu-tab-Codex");
    point(cx, "model-menu-row-GPT-6 Luna");
    click(cx, "model-menu-star-GPT-6 Luna");
    let before = at(cx, "model-menu-row-Codex:GPT-6 Luna").expect("it stays in Codex's list");
    point(cx, "model-menu-search");
    assert_eq!(at(cx, "model-menu-row-Codex:GPT-6 Luna"), Some(before), "where it was: no row moves");
    click(cx, "model-menu-tab-Favourites");
    assert!(drawn(cx, "model-menu-tab-Favourites:on") && drawn(cx, "model-menu-favourites"), "the star lists the favourites");
    assert!(drawn(cx, "model-menu-fav-GPT-6 Luna") && drawn(cx, "model-menu-fav-logo-GPT-6 Luna"), "led by Codex's logo");
    assert!(!drawn(cx, "model-menu-row-Opus 5.5"), "only the favourites");
    click(cx, "model-menu-fav-GPT-6 Luna");
    assert_eq!(heard.borrow().last().map(|h| h.0.clone()).as_deref(), Some("GPT-6 Luna"), "a pick from the favourites");
    settings::set(STARRED_KEY, "");
}

/// Narrow down by provider first, then pick the model. Contract change (was one list with no rail, and
/// the number keys on the pointed row only): the rail, then the list beside it; the first nine rows wear their number
/// key without the pointer, as T3 Code's and Codex's pickers do, and cmd-2 picks the second and closes.
#[gpui::test]
fn the_rows_carry_their_number_keys_and_cmd_2_picks_the_second(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    nova_kit::keys::set_mac(true);
    let (_, cx, heard) = open("", cx);
    let (menu, rail, list) = (at(cx, "model-menu").expect("the menu"), at(cx, "model-menu-rail").expect("the rail"), at(cx, "model-menu-list").expect("the list"));
    assert!(rail.right() <= list.left() + px(0.5) && rail.left() >= menu.left() && list.right() <= menu.right(), "rail, then list, in the menu: {rail:?} {list:?} {menu:?}");
    let row = at(cx, "model-menu-row-Sonnet 5.5").expect("a model row");
    assert_eq!(row.size.height, px(32.), "a model is a 32 row, as Reason's");
    point(cx, "model-menu-search");
    for (n, name) in ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"].iter().enumerate() {
        let key = at(cx, &format!("model-menu-key-{}:\u{2318}{}", n + 1, n + 1)).unwrap_or_else(|| panic!("{name} wears cmd-{}", n + 1));
        let row = at(cx, &format!("model-menu-row-{name}")).unwrap();
        assert!(row.contains(&key.center()), "{name}: its key is on its row");
    }
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-2" } else { "ctrl-2" });
    frames(cx);
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "cmd-2 picks and closes");
    assert_eq!(heard.borrow().iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["Sonnet 5.5"], "the second row");
}

/// The Pilot's Model row said Medium while the menu it opens checked High. A menu opened with the thread's
/// own level checks that level, whatever the saved preference says. Contract change (provider, favourites, models,
/// reasoning levels): the levels stand in the reasoning column beside the list, no row says its effort.
#[gpui::test]
fn a_menu_opened_with_the_threads_level_checks_that_level(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let levels = levels_of("Sonnet 5.5");
    let (_, cx, _) = open("", cx);
    let saved = levels.iter().find(|l| drawn(cx, &format!("model-menu-level-{}:on", l.label))).expect("one level is checked").clone();
    let other = levels.iter().find(|l| l.id != saved.id).expect("a second level").clone();
    cx.update(overlays::close_all);
    frames(cx);
    let on_pick: OnPick = std::rc::Rc::new(|_, _, _, _, _, _| {});
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        let hooks = model_menu::Hooks { level: Some(other.id.clone()), ..Default::default() };
        model_menu::open_with(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "Sonnet 5.5", on_pick, hooks, None, w, cx);
    });
    frames(cx);
    assert!(drawn(cx, &format!("model-menu-level-{}:on", other.label)), "the thread's {} is checked", other.label);
    assert!(!drawn(cx, &format!("model-menu-level-{}:on", saved.label)), "not the saved {}", saved.label);
    assert!(!drawn(cx, &format!("model-menu-row-effort-Sonnet 5.5:{}", other.label)), "the row itself says no effort");
}

/// Rows were too small to click: a model row is as wide as its list less the padding and a row high,
/// and a level is a row of its column. Contract change (a bit more layered): the list is the middle column.
#[gpui::test]
fn the_rows_and_levels_are_big_enough_to_click(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    let (list, b) = (at(cx, "model-menu-list").expect("the list"), at(cx, "model-menu-row-Sonnet 5.5").expect("a model row"));
    assert!(b.size.width >= list.size.width - px(12.5) && b.size.width >= px(240.) && b.size.height >= px(32.), "a model row is {:?} in {list:?}", b.size);
    let level = levels_of("Sonnet 5.5").first().map(|l| l.label.to_string()).expect("a level");
    let row = at(cx, &format!("model-menu-level-{level}")).expect("a level row");
    assert!(row.size.height >= px(28.) && row.size.width >= px(140.), "a level row is {:?}", row.size);
}

/// After T3 Code's picker: the menu keeps its size. Contract change (the menu veered off and was hard to
/// navigate): the highlight walks every model of two agents,
/// with levels and without, and the menu never changes size; the reasoning column shows the highlighted model's levels
/// and nothing for a model with none (no note: "People aren't stupid... minimal friction for their interfaces").
#[gpui::test]
fn the_menu_holds_its_size_while_the_highlight_walks(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, _, _) = open_with_access("picker-t3-holds-size", cx);
    click(cx, "model-menu-older");
    let size = at(cx, "model-menu").expect("the menu").size;
    let (mut bare, mut with) = (0, 0);
    for k in 0..24 {
        if k == 14 {
            click(cx, "model-menu-tab-Codex");
        }
        cx.simulate_keystrokes("down");
        frames(cx);
        assert_eq!(at(cx, "model-menu").expect("the menu").size, size, "the menu holds its size on step {k}");
        assert!(!drawn(cx, "model-menu-no-levels"), "no note for a model with no levels");
        if drawn(cx, "model-menu-reasoning") {
            with += 1;
        } else {
            bare += 1;
        }
    }
    assert!(with > 0 && bare > 0, "the walk met models with levels ({with}) and without ({bare})");
}

/// The menu looked too busy, a lot at once. Contract
/// change (was the number key and the effort on the pointed row): a row is its name, its number key and, chosen, its
/// check; the pointer adds its star. No row says Default or its effort; the levels are the column's.
#[gpui::test]
fn a_row_is_its_name_its_key_and_its_check(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    nova_kit::keys::set_mac(true);
    let (_, cx, _) = open("", cx);
    point(cx, "model-menu-search");
    for (n, name) in ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"].iter().enumerate() {
        assert!(drawn(cx, &format!("model-menu-row-{name}")), "{name} is listed");
        assert!(!drawn(cx, &format!("model-menu-default-tag-{name}")), "{name}: no Default word");
        assert!(!drawn(cx, &format!("model-menu-star-{name}")), "{name}: no star with the pointer away");
        assert!(!drawn(cx, &format!("model-menu-row-chevron-{name}")), "{name}: no chevron");
        assert!(!levels_of(name).iter().any(|l| drawn(cx, &format!("model-menu-row-effort-{name}:{}", l.label))), "{name}: no effort on the row");
        assert!(drawn(cx, &format!("model-menu-key-{}:\u{2318}{}", n + 1, n + 1)), "{name}: its number key");
    }
    point(cx, "model-menu-row-Haiku 5.5");
    assert!(drawn(cx, "model-menu-star-Haiku 5.5"), "the pointed row's star");
    assert!(!drawn(cx, "model-menu-star-Opus 5.5"), "Opus stays its name and key");
}

/// As T3 Code layers provider, favourites, models and reasoning levels. Contract change (was
/// a flyout out of the menu, and no panel): the reasoning column stands right of the list, in the menu, headed by its
/// model; it lists the highlighted model's own levels in the registry's order, its recommended one tagged Default, the
/// level in use checked. The chosen model is highlighted on open.
#[gpui::test]
fn the_reasoning_column_lists_the_highlighted_models_own_levels(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    let (menu, list, col) = (at(cx, "model-menu").expect("the menu"), at(cx, "model-menu-list").expect("the list"), at(cx, "model-menu-reasoning").expect("the column"));
    assert!(col.left() >= list.right() - px(0.5) && col.right() <= menu.right() + px(0.5), "right of the list, in the menu: {col:?} {list:?} {menu:?}");
    assert!(drawn(cx, "model-menu-reasoning-model:Sonnet 5.5"), "headed by the chosen model");
    let levels = levels_of("Sonnet 5.5");
    let tops: Vec<_> = levels.iter().map(|l| at(cx, &format!("model-menu-level-{}", l.label)).unwrap_or_else(|| panic!("{} is listed", l.label)).top()).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "in the registry's order: {tops:?}");
    for l in &levels {
        assert_eq!(drawn(cx, &format!("model-menu-level-default-{}", l.label)), l.recommended, "{}: Default only on the recommended", l.label);
    }
    assert_eq!(levels.iter().filter(|l| drawn(cx, &format!("model-menu-level-{}:on", l.label))).count(), 1, "one level is checked");
    assert!(!drawn(cx, "model-menu-flyout"), "nothing hangs out of the menu");
}

/// The levels follow the model the pointer is on, and a level pressed picks that model at it and closes the
/// menu. Contract change (was a flyout): the column is the menu's own; a path from a row to the column that crosses
/// another row keeps the column on the first (the pointer heads for the column), and the crossed row takes it once the
/// pointer rests there.
#[gpui::test]
fn the_column_follows_the_pointer_and_a_level_press_picks(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, heard) = open("", cx);
    point(cx, "model-menu-row-Opus 5.5");
    assert!(drawn(cx, "model-menu-reasoning-model:Opus 5.5"), "the column follows the pointer");
    let (haiku, col) = (at(cx, "model-menu-row-Haiku 5.5").expect("Haiku"), at(cx, "model-menu-reasoning").expect("the column"));
    assert!(haiku.right() <= col.left() + px(0.5), "control: Haiku's row is left of the column");
    cx.simulate_mouse_move(gpui::point(haiku.right() - px(2.), haiku.center().y), None, Modifiers::none());
    frames(cx);
    assert!(drawn(cx, "model-menu-reasoning-model:Opus 5.5"), "heading for the column over Haiku keeps Opus's levels");
    cx.executor().advance_clock(Duration::from_millis(600));
    frames(cx);
    assert!(drawn(cx, "model-menu-reasoning-model:Haiku 5.5"), "resting on Haiku gives it the column");
    point(cx, "model-menu-row-Opus 5.5");
    let levels = levels_of("Opus 5.5");
    let last = levels.last().expect("Opus has levels");
    click(cx, &format!("model-menu-level-{}", last.label));
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "a level press picks and closes");
    assert_eq!(heard.borrow().as_slice(), &[("Opus 5.5".to_string(), levels.len() - 1)], "Opus at the pressed level");
}

/// The keys (narrow down by provider first, then the model, then the rest).
/// Contract change (was Right opening a flyout): Tab and Shift-Tab, Left and Right move between the rail, the
/// list and the reasoning column. In the list Up and Down move the model and the column follows; in the column they step
/// its levels and Enter picks the model at the level; in the rail they change the agent and the list follows. Escape
/// with nothing open closes the picker.
#[gpui::test]
fn the_keys_walk_rail_list_and_reasoning(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let levels = levels_of("Sonnet 5.5");
    assert!(levels.len() >= 2, "control: Sonnet has levels to step");
    let (_, cx, heard) = open("", cx);
    assert!(drawn(cx, "model-menu-zone:list"), "the keys start in the list");
    cx.simulate_keystrokes("down");
    frames(cx);
    assert!(drawn(cx, "model-menu-reasoning-model:Haiku 5.5"), "Down moves to Haiku and the column follows");
    cx.simulate_keystrokes("up");
    frames(cx);
    assert!(drawn(cx, "model-menu-reasoning-model:Sonnet 5.5"), "Up moves back");
    let lit = |cx: &mut VisualTestContext| levels.iter().position(|l| drawn(cx, &format!("model-menu-level-{}:on", l.label))).expect("a lit level");
    let before = lit(cx);
    cx.simulate_keystrokes("tab");
    frames(cx);
    assert!(drawn(cx, "model-menu-zone:reasoning"), "Tab moves into the reasoning column");
    let step = if before + 1 < levels.len() { "down" } else { "up" };
    cx.simulate_keystrokes(step);
    frames(cx);
    let want = lit(cx);
    assert_ne!(want, before, "{step} steps the level");
    assert!(drawn(cx, "model-menu-reasoning-model:Sonnet 5.5"), "the keys stayed on Sonnet");
    cx.simulate_keystrokes("left");
    frames(cx);
    assert!(drawn(cx, "model-menu-zone:list"), "Left goes back to the list");
    cx.simulate_keystrokes("right");
    frames(cx);
    assert!(drawn(cx, "model-menu-zone:reasoning") && lit(cx) == want, "Right comes back to the stepped level");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "Enter picks and closes");
    assert_eq!(heard.borrow().as_slice(), &[("Sonnet 5.5".to_string(), want)], "Sonnet at the stepped level");

    let on_pick: OnPick = {
        let sink = heard.clone();
        std::rc::Rc::new(move |name, _, effort, _, _, _| sink.borrow_mut().push((name.to_string(), effort)))
    };
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        model_menu::open(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "Sonnet 5.5", on_pick, None, w, cx);
    });
    frames(cx);
    cx.simulate_keystrokes("shift-tab");
    frames(cx);
    assert!(drawn(cx, "model-menu-zone:rail"), "Shift-Tab moves to the rail");
    cx.simulate_keystrokes("down");
    frames(cx);
    assert!(drawn(cx, "model-menu-tab-Cursor:on") && drawn(cx, "model-menu-row-Composer 2"), "Down chooses the next agent and lists its models");
    assert!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "choosing an agent picks nothing");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert!(drawn(cx, "model-menu-zone:list"), "Enter goes into the agent's list");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert_eq!(heard.borrow().last().map(|h| h.0.clone()).as_deref(), Some("Composer 2"), "Enter picks its first model");
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        model_menu::open(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "Sonnet 5.5", Rc::new(|_, _, _, _, _, _| {}), None, w, cx);
    });
    frames(cx);
    cx.simulate_keystrokes("escape");
    frames(cx);
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "Escape with nothing open closes the picker");
}

/// The old picker meant scrolling through too much: the agent is chosen first. Contract change (narrow down by
/// provider first, then the model; was a row of agent tabs over the list): the agents are a rail on the left; the list
/// holds the chosen agent's models; the reasoning column is right of it. The menu stays within the brand's 420 high.
#[gpui::test]
fn the_picker_is_rail_then_list_then_reasoning(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, heard) = open("", cx);
    let (rail, search, list, col) = (at(cx, "model-menu-rail").expect("the rail"), at(cx, "model-menu-search").expect("the search"), at(cx, "model-menu-list").expect("the list"), at(cx, "model-menu-reasoning").expect("the column"));
    assert!(rail.right() <= list.left() + px(0.5) && list.right() <= col.left() + px(0.5), "rail, list, reasoning: {rail:?} {list:?} {col:?}");
    assert!(search.bottom() <= list.top() + px(0.5) && search.left() >= rail.right() - px(0.5), "the search heads the list: {search:?} {list:?}");
    for a in ["Claude Code", "Cursor"] {
        let tab = at(cx, &format!("model-menu-tab-{a}")).unwrap_or_else(|| panic!("{a}'s rail item"));
        assert!(rail.contains(&tab.center()), "{a} is in the rail");
    }
    assert!(drawn(cx, "model-menu-tab-Claude Code:on"), "the thread's agent is chosen");
    assert!(drawn(cx, "model-menu-row-Sonnet 5.5") && !drawn(cx, "model-menu-row-Composer 2"), "its models are listed, no other agent's");
    let menu = at(cx, "model-menu").expect("the menu");
    assert!(menu.size.height <= px(420.5), "compact: {menu:?}");
    click(cx, "model-menu-tab-Cursor");
    assert!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "choosing an agent is not a pick");
    assert!(drawn(cx, "model-menu-tab-Cursor:on") && !drawn(cx, "model-menu-tab-Claude Code:on"), "Cursor is chosen now");
    assert!(drawn(cx, "model-menu-row-Composer 2") && !drawn(cx, "model-menu-row-Sonnet 5.5"), "Cursor's models replace Claude Code's");
    assert_eq!(at(cx, "model-menu").expect("the menu"), menu, "the menu holds still");
    assert!(heard.borrow().is_empty(), "nothing picked yet");
    click(cx, "model-menu-row-Composer 2");
    assert_eq!(heard.borrow().last().map(|h| h.0.as_str()), Some("Composer 2"), "a model of the chosen agent picks");
}

/// The agents are many providers, not just Claude Code and Codex. Contract change (next to Claude Code
/// or Codex; was a sideways row of tabs): every registry agent offered is a logo in the rail, its name
/// on hover; the rail never spills out of the menu, it scrolls, and its far end is in reach. The subjects come from the
/// registry, not a hand list.
#[gpui::test]
fn the_rail_holds_every_connected_agent_within_the_menu(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, _) = open_with_access("picker-t3-rail", cx);
    let listed = cx.update(|_, cx| nova_scenes::pages::foundations::data::model_providers(cx.global::<nova_kit::Theme>().text1));
    let agents: Vec<String> = listed.iter().skip(1).map(|p| model_menu::agent_label(&p.name)).filter(|a| drawn(cx, &format!("model-menu-tab-{a}"))).collect();
    assert!(agents.len() >= 5, "control: five or more agents offered: {agents:?}");
    let (menu, rail) = (at(cx, "model-menu").expect("the menu"), at(cx, "model-menu-rail").expect("the rail"));
    assert!(rail.top() >= menu.top() - px(0.5) && rail.bottom() <= menu.bottom() + px(0.5) && rail.left() >= menu.left(), "the rail stays in the menu: {rail:?} in {menu:?}");
    for a in &agents {
        assert!(drawn(cx, &format!("model-menu-logo-{a}")), "{a} carries its logo");
    }
    let last = agents.last().unwrap().clone();
    let list = at(cx, "model-menu-rail-list").expect("the rail's list");
    let whole = |tab: gpui::Bounds<gpui::Pixels>| tab.top() >= list.top() - px(0.5) && tab.bottom() <= list.bottom() + px(0.5);
    for _ in 0..8 {
        let tab = at(cx, &format!("model-menu-tab-{last}")).expect("the last agent");
        if whole(tab) {
            break;
        }
        cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-120.))), ..Default::default() });
        frames(cx);
    }
    let tab = at(cx, &format!("model-menu-tab-{last}")).expect("the last agent");
    assert!(whole(tab), "the rail scrolls its far end into reach: {tab:?} in {list:?}");
    click(cx, &format!("model-menu-tab-{last}"));
    assert!(drawn(cx, &format!("model-menu-tab-{last}:on")), "the last agent is chosen");
    assert!(heard.borrow().is_empty(), "choosing an agent picks nothing");
}

/// The access row under the list was cut off by the window. The
/// picker sizes itself to the room the window gives it: at the smallest window (720 by 480) and the default one, over a
/// thread's box at the foot and over New's box in the middle, the menu is whole in the window, its bar under the list
/// and whole, its list scrolling inside, and the open access popover in the window too.
#[gpui::test]
fn the_picker_and_its_access_popover_stay_inside_the_window(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, set) = open_with_access("picker-t3-fits", cx);
    let inside = |b: gpui::Bounds<gpui::Pixels>, win: gpui::Size<gpui::Pixels>| b.left() >= px(0.) && b.top() >= px(0.) && b.right() <= win.width && b.bottom() <= win.height;
    for (w, h) in [(nova_kit::units::WINDOW_MIN_W, 480.), (nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H)] {
        cx.simulate_resize(size(px(w), px(h)));
        frames(cx);
        let thread = |lw: f32, lh: f32| Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0);
        let new = |lw: f32, lh: f32| Rect::new(lw / 2.0, lh / 2.0 - 40.0, 120.0, 28.0);
        for (case, anchor, side) in [("thread", &thread as &dyn Fn(f32, f32) -> Rect, Side::Top), ("new", &new, Side::Bottom)] {
            menu_at(cx, anchor, side, &heard, &set);
            let win = cx.update(|w, _| w.viewport_size());
            let (menu, list, bar) = (at(cx, "model-menu").expect("the menu"), at(cx, "model-menu-list").expect("the list"), at(cx, "model-menu-bar").expect("the bar"));
            assert!(inside(menu, win), "{w}x{h} {case}: the menu is in the window: {menu:?} {win:?}");
            assert!(bar.top() >= list.bottom() - px(0.5) && bar.bottom() <= menu.bottom() + px(0.5) && bar.size.height >= px(40.), "{w}x{h} {case}: the bar is under the list and whole: {bar:?} {list:?} {menu:?}");
            assert!(!drawn(cx, "overlay-more-fade"), "{w}x{h} {case}: the surface is not cut");
            click(cx, "model-menu-access");
            let pop = at(cx, "model-menu-access-pop").expect("the popover");
            assert!(inside(pop, win), "{w}x{h} {case}: the popover is in the window: {pop:?} {win:?}");
            cx.simulate_keystrokes("escape");
            frames(cx);
        }
    }
    cx.simulate_resize(size(px(nova_kit::units::WINDOW_MIN_W), px(480.)));
    frames(cx);
    menu_at(cx, |lw, lh| Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Side::Top, &heard, &set);
    click(cx, "model-menu-older");
    let (list, last) = (at(cx, "model-menu-list").expect("the list"), names_of(cx, "claude").last().cloned().expect("a Claude model"));
    let far = at(cx, &format!("model-menu-row-{last}"));
    assert!(far.is_none_or(|r| r.top() >= list.bottom() - px(1.)), "control: the expanded list runs past the room: {far:?} {list:?}");
    for _ in 0..12 {
        cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-120.))), ..Default::default() });
        frames(cx);
    }
    let far = at(cx, &format!("model-menu-row-{last}")).expect("the last model");
    assert!(far.bottom() <= list.bottom() + px(0.5) && far.top() >= list.top() - px(0.5), "the list scrolls inside to its last row: {far:?} {list:?}");
    assert!(at(cx, "model-menu-bar").is_some_and(|b| b.top() >= list.bottom() - px(0.5)), "the bar stays put under it");
}

/// Older models hide behind something, so the list shows the new ones. An
/// agent's list holds its current models; the ones a newer model of their family replaces sit behind one quiet "Older
/// models" row at the end, which a press expands in place. An agent with no older model has no such row. A search
/// still finds an older model. Which models are older comes from the registry's own names (see the next test).
#[gpui::test]
fn older_models_sit_behind_one_row_that_expands_in_place(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, _) = open_with_access("picker-t3-older", cx);
    let names = names_of(cx, "claude");
    let older = nova_scenes::pages::foundations::data::older_flags(&names);
    let (old, new): (Vec<_>, Vec<_>) = names.iter().cloned().zip(older).partition(|(_, o)| *o);
    let old: Vec<String> = old.into_iter().map(|(n, _)| n).collect();
    assert!(old.len() >= 3, "control: Claude Code lists older generations: {old:?}");
    for n in &old {
        assert!(!drawn(cx, &format!("model-menu-row-{n}")), "{n} waits behind the row");
    }
    for (n, _) in new.iter().filter(|(n, _)| !n.ends_with(" (default)")) {
        assert!(drawn(cx, &format!("model-menu-row-{n}")), "{n} is current and shown");
    }
    let row = at(cx, "model-menu-older:closed").expect("one Older models row");
    let shown = rows_drawn(cx, &names);
    let lowest = at(cx, &format!("model-menu-row-{}", shown.last().unwrap())).unwrap();
    assert!(row.top() >= lowest.bottom() - px(0.5), "it ends the list: {row:?} under {lowest:?}");
    click(cx, "model-menu-older");
    assert!(drawn(cx, "model-menu-older:open"), "a press opens it");
    assert_eq!(at(cx, "model-menu-older").map(|b| b.top()), Some(row.top()), "in place: the row holds still");
    for n in &old {
        let b = at(cx, &format!("model-menu-row-{n}")).unwrap_or_else(|| panic!("{n} is shown"));
        assert!(b.top() >= row.bottom() - px(0.5), "{n} under the row");
    }
    assert!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)) && heard.borrow().is_empty(), "opening it picks nothing");
    let listed = cx.update(|_, cx| nova_scenes::pages::foundations::data::model_providers(cx.global::<nova_kit::Theme>().text1));
    let plain = listed
        .iter()
        .filter(|p| !p.models.is_empty() && !nova_scenes::pages::foundations::data::older_flags(&p.models.iter().map(|m| m.0.to_string()).collect::<Vec<_>>()).contains(&true))
        .map(|p| model_menu::agent_label(&p.name))
        .find(|a| drawn(cx, &format!("model-menu-tab-{a}")))
        .expect("control: an offered agent has no older model");
    click(cx, &format!("model-menu-tab-{plain}"));
    assert!(drawn(cx, &format!("model-menu-tab-{plain}:on")), "control: {plain} is chosen");
    assert!(!drawn(cx, "model-menu-older"), "an agent with no older model has no such row");
    click(cx, "model-menu-tab-Codex");
    assert!(drawn(cx, "model-menu-older:closed") && !drawn(cx, "model-menu-row-GPT-6 Sol"), "Codex's previous Sol waits too");
    cx.simulate_input("4.8");
    frames(cx);
    assert!(drawn(cx, "model-menu-row-Opus 4.8"), "a search finds an older model");
}

/// The rule under the Older models row, on planted names: within one list, a model is older when a model of its family
/// has a higher version. A window word ("1M") and a bracketed note name no family; a name with no version is current.
#[test]
fn older_flags_mark_a_lower_version_of_a_family_older() {
    use nova_scenes::pages::foundations::data::older_flags;
    let names = ["Zeta 2 (default)", "Zeta 2", "Zeta 1.5 1M", "Zeta Plan", "Zeta Mini 1", "Eta-3.1 Sol", "Eta-3 Sol", "Eta-3 Luna", "Custom"];
    assert_eq!(older_flags(&names), [false, false, true, false, false, false, true, false, false]);
    assert_eq!(older_flags(&["Kappa 10", "Kappa 9.9"]), [false, true], "versions compare as numbers");
    assert_eq!(older_flags::<&str>(&[]), Vec::<bool>::new());
}

/// The same rule on the shipped registry, its subjects derived from it: every row whose own description says it is a
/// previous one ("Previous Opus") is older (the positive control), and every row marked older has a newer model of its
/// family in the same agent's list.
#[test]
fn the_shipped_registry_hides_exactly_the_previous_generations() {
    use nova_scenes::pages::foundations::data::older_flags;
    let reg = nova_data::sequence_core::providers::registry();
    let mut previous = 0;
    for p in &reg.providers {
        let names: Vec<String> = p.models.iter().map(|m| m.label.clone().unwrap_or_else(|| m.name.clone())).collect();
        let flags = older_flags(&names);
        for (m, (name, old)) in p.models.iter().zip(names.iter().zip(&flags)) {
            if m.desc.starts_with("Previous") {
                previous += 1;
                assert!(old, "{}: {name} says it is a previous one", p.id);
            }
            if *old {
                let family = |n: &str| n.split([' ', '-']).filter(|w| !w.starts_with(|c: char| c.is_ascii_digit())).map(str::to_lowercase).collect::<Vec<_>>();
                assert!(names.iter().any(|n| n != name && family(n) == family(name)), "{}: {name} has a newer model of its family", p.id);
            }
        }
    }
    assert!(previous >= 3, "control: the registry names previous models: {previous}");
}

/// A CLI's own line as Claude Code writes it ("Opus 5.5 \u{b7} Best for everyday, complex tasks \u{b7} ~2x usage"): the
/// row's name it opens with goes, and its middle-dot separators read as commas (no middle dot in our type); the words
/// are the CLI's own. A line with no copy of the name keeps every word.
#[test]
fn a_clis_own_line_drops_the_name_and_reads_its_dots_as_commas() {
    use nova_scenes::pages::foundations::data::note_text;
    let cli = "Opus 5.5 \u{b7} Best for everyday, complex tasks \u{b7} ~2\u{d7} usage vs Sonnet";
    assert_eq!(note_text(cli, "Opus 5.5").as_ref(), "Best for everyday, complex tasks, ~2\u{d7} usage vs Sonnet");
    assert_eq!(note_text("Sonnet 4.6 \u{b7} Efficient for routine tasks", "Sonnet 4.6").as_ref(), "Efficient for routine tasks");
    assert_eq!(note_text("Opus 5.5, complex reasoning", "Opus 5.5").as_ref(), "Complex reasoning", "control: the registry's comma form");
    assert_eq!(note_text("Previous Opus", "Opus 4.8").as_ref(), "Previous Opus", "control: no copy of the name, every word kept");
}

/// A model's one line under the list is its own description from the CLI (less its name where the line restates it),
/// and nothing where the CLI gives none: never a line of ours.
#[gpui::test]
fn a_description_is_the_models_own_or_nothing(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, _, _) = open_with_access("picker-t3-desc", cx);
    let reg = nova_data::sequence_core::providers::registry();
    let desc = |id: &str| reg.provider("claude").and_then(|p| p.models.iter().find(|m| m.id == id)).map(|m| m.desc.clone()).expect("a registry row");
    assert!(desc("opus").starts_with("Opus 5.5"), "control: Opus's line restates its name");
    point(cx, "model-menu-row-Opus 5.5");
    let want = nova_scenes::pages::foundations::data::note_text(&desc("opus"), "Opus 5.5");
    assert!(!want.is_empty() && !want.starts_with("Opus 5.5"), "control: the name is dropped: {want}");
    let line = at(cx, &format!("model-menu-desc:{want}")).expect("Opus's own line");
    let (list, bar) = (at(cx, "model-menu-list").expect("the list"), at(cx, "model-menu-bar").expect("the bar"));
    assert!(line.top() >= list.bottom() - px(0.5) && line.bottom() <= bar.top() + px(0.5), "under the list, over the bar: {line:?}");
    click(cx, "model-menu-older");
    scroll_to(cx, "model-menu-row-Haiku 4.5");
    point(cx, "model-menu-row-Haiku 4.5");
    assert!(drawn(cx, &format!("model-menu-desc:{}", desc("claude-haiku-4-5"))), "Haiku 4.5's own line");
    cx.update(overlays::close_all);
    frames(cx);
    // A model the person added by hand: the CLI says nothing about it.
    settings::set("models.custom", "codex\tmy-tuned-model\tMy Tuned");
    let on_pick: OnPick = Rc::new(|_, _, _, _, _, _| {});
    cx.update(|w, cx| {
        let (lw, lh) = overlays::layer_size(cx);
        model_menu::open(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::new(Side::Top, Align::End).gap(8.0), "GPT-6.1 Sol", on_pick, None, w, cx);
        shared_picker(cx).update(cx, |p, _| p.connected = None);
    });
    frames(cx);
    let sol = reg.provider("codex").and_then(|p| p.models.iter().find(|m| m.id == "gpt-6.1-sol")).map(|m| m.desc.clone()).expect("Codex's Sol");
    point(cx, "model-menu-row-GPT-6.1 Sol");
    assert!(drawn(cx, &format!("model-menu-desc:{sol}")), "control: GPT-6.1 Sol's own line");
    point(cx, "model-menu-row-My Tuned");
    let none = !drawn(cx, "model-menu-desc");
    settings::set("models.custom", "");
    assert!(none, "a model the CLI says nothing about has no line");
}

/// As in Codex's picker: where the window is too narrow for the reasoning column beside the list, the levels fold
/// into a stepped slider under the list; the column is gone and the menu fits.
#[gpui::test]
fn a_narrow_window_folds_reasoning_into_a_slider(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_nova, cx, heard, set) = open_with_access("picker-t3-narrow", cx);
    assert!(drawn(cx, "model-menu-reasoning") && !drawn(cx, "model-menu-reasoning-slider"), "control: a wide window has the column");
    cx.simulate_resize(size(px(460.), px(640.)));
    frames(cx);
    menu_at(cx, |lw, lh| Rect::new(lw - 160.0, lh - 60.0, 120.0, 28.0), Side::Top, &heard, &set);
    let win = cx.update(|w, _| w.viewport_size());
    let (menu, slider, list) = (at(cx, "model-menu").expect("the menu"), at(cx, "model-menu-reasoning-slider").expect("the slider"), at(cx, "model-menu-list").expect("the list"));
    assert!(!drawn(cx, "model-menu-reasoning"), "no column");
    assert!(menu.left() >= px(0.) && menu.right() <= win.width, "the menu fits: {menu:?} {win:?}");
    assert!(slider.top() >= list.bottom() - px(0.5) && menu.contains(&slider.center()), "under the list: {slider:?}");
    let levels = levels_of("Opus 5.5");
    assert!(levels.iter().any(|l| drawn(cx, &format!("model-menu-effort:{}", l.label))), "it names the level");
}

/// A provider switched off in Settings has no group in the list, and its models never match a search. Contract change
/// (the picker redo): a search lists providers as group headers, not rows of a rail.
#[gpui::test]
fn a_switched_off_provider_is_not_offered(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("cursor", cx);
    assert!(drawn(cx, "model-menu-group-Claude Code"), "the on providers");
    assert!(!drawn(cx, "model-menu-group-Cursor"), "Cursor is off");
    cx.simulate_input("composer");
    frames(cx);
    assert!(!drawn(cx, "model-menu-row-Composer 2") && !drawn(cx, "model-menu-group-Cursor"), "nor do its models match");
}

/// T3 Code's rule: the picker offers only providers switched on AND connected. Codex is on, but its
/// sign-in expired in the sample: it is not in the rail and no search reaches its models; Settings > Providers is where
/// it is fixed. "More" names no provider Settings connects, so it goes too. Claude Code and Cursor are signed in.
#[gpui::test]
fn an_enabled_but_disconnected_provider_is_not_offered(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    assert!(drawn(cx, "model-menu-group-Claude Code") && drawn(cx, "model-menu-group-Cursor"), "control: the connected providers are listed");
    assert!(!drawn(cx, "model-menu-group-Codex"), "Codex's sign-in expired: not listed");
    assert!(!drawn(cx, "model-menu-group-More"), "no More group: it names no connected provider");
    cx.simulate_input("gpt");
    frames(cx);
    assert!(!drawn(cx, "model-menu-group-Codex"), "a search does not reach Codex's models");
    for _ in 0.."gpt".len() {
        cx.simulate_keystrokes("backspace");
    }
    cx.simulate_input("composer");
    frames(cx);
    assert!(drawn(cx, "model-menu-group-Cursor"), "control: the same search box finds a connected provider's model");
}

/// Control for the test above: Cursor on, the same search finds Composer 2 under Cursor's heading.
#[gpui::test]
fn a_search_spans_providers_grouped_by_provider(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, heard) = open("", cx);
    assert!(drawn(cx, "model-menu-group-Cursor"));
    cx.simulate_input("composer");
    frames(cx);
    assert!(drawn(cx, "model-menu-group-Cursor") && drawn(cx, "model-menu-row-Composer 2"), "Cursor's match under its heading");
    assert!(!drawn(cx, "model-menu-row-Sonnet 5.5"), "a non-match is filtered out");
    cx.simulate_keystrokes("backspace");
    for _ in 0.."composer".len() - 1 {
        cx.simulate_keystrokes("backspace");
    }
    cx.simulate_input("o");
    frames(cx);
    let groups = ["Claude Code", "Codex", "Cursor"].iter().filter(|g| drawn(cx, &format!("model-menu-group-{g}"))).count();
    assert!(groups >= 2, "a broad search shows several provider headings: {groups}");
    // Keyboard selection: the first match is lit; Down then Enter picks the second and closes.
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("enter");
    frames(cx);
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "Enter picks and closes");
    let (name, _) = heard.borrow().last().cloned().expect("a pick");
    assert!(name.to_lowercase().contains('o'), "a match was picked: {name}");
}

/// The hover star stars a model in Settings. Contract change ("I'm seeing Sonnet and it's Default High, High"): the star
/// is the pointed row's only, starred or not. Contract change ("make favourites, we can pick favourites, and they just
/// show up simply as well"): a starred model sits in the favourites over the agents (see
/// `a_starred_model_shows_first_across_agents`).
#[gpui::test]
fn the_hover_star_stars_a_model(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    cx.simulate_input("composer");
    frames(cx);
    let row = cx.debug_bounds("model-menu-row-Composer 2").expect("Composer 2").center();
    cx.simulate_mouse_move(row, None, Modifiers::none());
    frames(cx);
    click(cx, "model-menu-star-Composer 2");
    assert!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "starring keeps the menu open");
    let away = cx.debug_bounds("model-menu-search").expect("the search").center();
    cx.simulate_mouse_move(away, None, Modifiers::none());
    frames(cx);
    assert!(!drawn(cx, "model-menu-star-Composer 2"), "with the pointer away the row is its name");
    let back = cx.debug_bounds("model-menu-row-Composer 2").expect("Composer 2").center();
    cx.simulate_mouse_move(back, None, Modifiers::none());
    frames(cx);
    assert!(drawn(cx, "model-menu-star-Composer 2"), "the pointer back on it shows its star");
    assert!(settings::get("models.starred").unwrap_or_default().lines().any(|l| l == "Composer 2"), "saved as Settings' star");
}

/// "Manage providers" closes the menu and opens Settings > Providers.
#[gpui::test]
fn manage_providers_opens_settings_providers(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (nova, cx, heard) = open("", cx);
    click(cx, "model-menu-manage");
    assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "the menu closes");
    assert!(heard.borrow().is_empty(), "with no pick");
    let _ = nova;
    assert!(drawn(cx, "settings-nav") && drawn(cx, "providers-card"), "Settings is up on Providers");
}

/// Fine lines that fade at the sides: every rule
/// in the model menu is one device pixel thick and fades out at both ends; none is a thick border.
#[gpui::test]
fn the_model_menus_rules_are_fine_and_fade_at_their_ends(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    let menu = cx.debug_bounds("model-menu").expect("the menu");
    let s = cx.update(|w, _| w.scale_factor());
    let (x0, y0) = (f32::from(menu.left()) * s, f32::from(menu.top()) * s);
    let (x1, y1) = (f32::from(menu.right()) * s, f32::from(menu.bottom()) * s);
    let quads = cx.update(|w, _| w.painted_quads());
    let inside: Vec<_> = quads
        .iter()
        .filter(|q| {
            let (o, z) = (q.bounds.origin, q.bounds.size);
            o.x.0 >= x0 - 0.5 && o.y.0 >= y0 - 0.5 && o.x.0 + z.width.0 <= x1 + 0.5 && o.y.0 + z.height.0 <= y1 + 0.5 && !(z.width.0 >= x1 - x0 - 1.0 && z.height.0 >= y1 - y0 - 1.0)
        })
        .collect();
    for q in &inside {
        let b = q.border_widths;
        assert!(b.top.0.max(b.bottom.0).max(b.left.0).max(b.right.0) <= 1.01, "no rule is a thick border: {:?}", q.bounds);
    }
    let rules: Vec<_> = inside
        .iter()
        .filter(|q| {
            let (w, h) = (q.bounds.size.width.0, q.bounds.size.height.0);
            // Long and thin: a rule, not the search field's caret.
            (h <= 2.01 && w > 60.0) || (w <= 2.01 && h > 60.0)
        })
        .collect();
    // Contract change (the picker redo, Nov 28): two rules, under the search and over Settings; the Effort row and its
    // rule are gone.
    assert!(rules.len() >= 2, "the menu's rules are drawn as fine lines: {}", rules.len());
    for q in &rules {
        assert!(q.bounds.size.width.0.min(q.bounds.size.height.0) <= 1.01, "one device pixel: {:?}", q.bounds);
    }
    let faded = rules.iter().filter(|q| q.background.as_solid().is_none()).count();
    // A fading rule is drawn as two gradient halves: the two rules are four faded quads (three rules were six).
    assert!(faded >= 4, "each rule fades out at both ends: {faded} faded of {}", rules.len());
}

/// Every row of the menu kept an empty check column at its start. Contract change
/// (Reason's submenu): a model row is its words, no empty column and no logo; the logo is on its
/// provider's group header (the picker redo, Nov 28). The chosen one is ticked after its name.
#[gpui::test]
fn a_model_row_is_its_words_and_its_provider_row_carries_the_logo(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    let at = |cx: &mut VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()));
    let row = at(cx, "model-menu-row-Sonnet 5.5").expect("the chosen row");
    assert!(at(cx, "model-menu-logo-Sonnet 5.5").is_none() && at(cx, "model-menu-logo-Opus 5.5").is_none(), "no logo on a model row");
    let logo = at(cx, "model-menu-logo-Claude Code").expect("the provider's header carries its logo");
    let agent = at(cx, "model-menu-group-Claude Code").expect("its header");
    assert!(logo.left() - agent.left() < gpui::px(24.) && agent.contains(&logo.center()), "the logo is the header's first thing");
    let tick = at(cx, "model-menu-tick").expect("the chosen row is ticked");
    assert!(tick.left() > row.left() + gpui::px(60.), "the tick follows the name");
}

/// The menu measured against Reason's live chooser: the chosen model's
/// check stands at the row's end with no fill, and the models column is near Reason's 242 (ours keeps a number key).
#[gpui::test]
fn the_chosen_model_is_checked_at_the_rows_end_as_reasons_is(cx: &mut TestAppContext) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_, cx, _) = open("", cx);
    let row = cx.debug_bounds("model-menu-row-Sonnet 5.5").expect("the chosen row");
    let tick = cx.debug_bounds("model-menu-tick").expect("the chosen row is checked");
    assert!(row.right() - tick.right() < gpui::px(16.), "the check ends the row: row {row:?}, check {tick:?}");
    let menu = cx.debug_bounds("model-menu").expect("the menu");
    assert!(row.left() >= menu.left() && row.right() <= menu.right(), "in the menu itself (the picker redo, Nov 28)");
}
