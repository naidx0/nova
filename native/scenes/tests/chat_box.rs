//! Max, Nov 27 walk: one chat box on every chat surface. Nothing stands under it, the model (or a channel's work) is
//! the quiet words inside it, and the rest lives in Details: Workspace, Working, Usage and Context, each only when it
//! has something. Rewrites the Nov 26 one-strip tests (the strip under the box is gone).

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::Nova;
use nova_shell::{Chrome, Kind, Route};

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    vcx.run_until_parked();
    draw(vcx);
    vcx
}

fn at(cx: &mut VisualTestContext, sel: String) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"))
}

fn seen(cx: &mut VisualTestContext, sel: String) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

/// Every surface the sample sidebar opens, with its kind and its chat box's key: derived from the sidebar's model.
fn surfaces() -> Vec<(String, Kind, Route, String)> {
    let m = nova_scenes::fixtures::sample_sidebar();
    let mut out = Vec::new();
    for s in &m.sections {
        for c in &s.channels {
            out.push((format!("{} / {}", s.title, c.name), c.kind, c.route(), c.key.to_string()));
        }
    }
    for d in &m.direct {
        out.push((format!("direct / {}", d.name), Kind::Chat, Route::Dm(d.key.clone()), format!("dm:{}", d.key)));
    }
    out
}

/// What stands under the box: the window's floor less the box's bottom, over the one foot.
fn under(window_h: f32, box_bottom: f32) -> f32 {
    window_h - box_bottom - nova_scenes::chat::view::COMPOSER_FOOT
}

fn bare(window_h: f32, box_bottom: f32) -> bool {
    under(window_h, box_bottom).abs() < 0.5
}

const OLD_PARTS: [&str; 4] = ["thread-strip", "strip-live", "strip-model", "strip-context"];

#[gpui::test]
fn nothing_stands_under_the_box_on_any_surface(cx: &mut TestAppContext) {
    let all = surfaces();
    assert!(all.len() >= 6, "control: the sample sidebar lists several surfaces");
    assert!(nova_scenes::chat::view::COMPOSER_FOOT <= nova_kit::units::sp_8, "the one foot has no room for a row");
    for (name, _kind, route, key) in all {
        let cx = open(cx, route);
        let boxed = at(cx, format!("composer-{key}-box"));
        let h = cx.update(|w, _| f32::from(w.viewport_size().height));
        assert!(bare(h, f32::from(boxed.bottom())), "{name}: {} under the box", under(h, f32::from(boxed.bottom())));
        for part in OLD_PARTS {
            assert!(seen(cx, part.into()).is_none(), "{name}: no {part}");
        }
        cx.update(|w, _| w.remove_window());
    }
    // New keeps its place picks, under the box.
    let cx = open(cx, Route::NewThread);
    let boxed = at(cx, "composer-new-box".into());
    // Contract change (owner's third walk, Nov 28): the computer and project picks sit under the box (were on the hero
    // row over it).
    let picks = at(cx, "start-line".into());
    assert!(picks.top() >= boxed.bottom(), "New's picks sit under the box: {picks:?} under {boxed:?}");
}

#[test]
fn the_under_box_check_refuses_a_planted_row() {
    let h = 864.0;
    let foot = nova_scenes::chat::view::COMPOSER_FOOT;
    assert!(bare(h, h - foot), "control: a box on the one foot is bare");
    assert!(!bare(h, h - foot - 20.0), "a 20 row under the box is caught");
}

#[gpui::test]
fn the_model_is_words_inside_the_box_with_no_logo(cx: &mut TestAppContext) {
    let coding = nova_scenes::pages::surfaces::SAMPLE_THREAD;
    // Contract change ("It doesn't make sense to change or configure the agent's model and
    // effort in the chat box if you already have it set up for them by default"): a Pilot chat's box is the plus, the
    // words and send, its model in Details; a coding thread keeps its model words.
    {
        let cx = open(cx, Route::Dm("Lead".into()));
        assert!(seen(cx, "composer-dm:Lead-model".into()).is_none(), "pilot: no model in the box");
        assert!(seen(cx, "composer-dm:Lead-send-slot".into()).is_some(), "control: pilot: its box and send are drawn");
        cx.update(|w, _| w.remove_window());
    }
    for (name, route, key) in [("coding", nova_scenes::pages::surfaces::scene_route("changes"), coding.to_string())] {
        let cx = open(cx, route);
        let boxed = at(cx, format!("composer-{key}-box"));
        let model = at(cx, format!("composer-{key}-model"));
        assert!(model.left() >= boxed.left() && model.right() <= boxed.right() && model.top() >= boxed.top() && model.bottom() <= boxed.bottom(), "{name}: the model {model:?} is inside the box {boxed:?}");
        let words = at(cx, format!("composer-{key}-model-name"));
        assert!(words.left() >= model.left(), "{name}: the words lead the control");
        for logo in ["strip-model-logo", "composer-model-logo"] {
            assert!(seen(cx, logo.into()).is_none(), "{name}: no {logo}");
        }
        let send = at(cx, format!("composer-{key}-send-slot"));
        assert!(model.right() <= send.left(), "{name}: the model stands before send");
        cx.update(|w, _| w.remove_window());
    }
}

#[gpui::test]
fn a_channel_says_how_many_are_working_only_when_some_are_and_opens_them(cx: &mut TestAppContext) {
    let cx2 = open(cx, Route::Channel("release-notes".into()));
    assert!(seen(cx2, "composer-release-notes-box".into()).is_some(), "control: the quiet channel draws its box");
    assert!(seen(cx2, "composer-release-notes-working".into()).is_none(), "no work, no words");
    assert!(seen(cx2, "composer-release-notes-model".into()).is_none(), "a channel has no model");
    cx2.update(|w, _| w.remove_window());

    nova_scenes::chat::stage(nova_scenes::chat::Moment::Sessions3);
    let cx = open(cx, Route::Channel("site-launch".into()));
    let working = at(cx, "composer-site-launch-working".into());
    let boxed = at(cx, "composer-site-launch-box".into());
    assert!(working.top() >= boxed.top() && working.bottom() <= boxed.bottom(), "the count is inside the box");
    cx.simulate_click(working.center(), gpui::Modifiers::none());
    draw(cx);
    assert!(seen(cx, "sessions-panel".into()).is_some(), "a click opens the running sub-threads");
}

#[gpui::test]
fn details_shows_only_the_blocks_that_have_something(cx: &mut TestAppContext) {
    nova_scenes::chat::stage(nova_scenes::chat::Moment::Sessions3);
    let cx2 = open(cx, Route::Channel("site-launch".into()));
    let toggle = at(cx2, "hdr-pane".into());
    cx2.simulate_click(toggle.center(), gpui::Modifiers::none());
    draw(cx2);
    for block in ["details-workspace", "details-workspace-folder", "details-working"] {
        assert!(seen(cx2, block.into()).is_some(), "channel: {block}");
    }
    // Contract change (Max, 17:39 walk, P1): Usage is the plan the thread runs on; a channel runs none of its own.
    for block in ["details-context", "details-usage"] {
        assert!(seen(cx2, block.into()).is_none(), "channel: no {block} of its own");
    }
    cx2.update(|w, _| w.remove_window());

    let cx = open(cx, Route::Dm("Priya Shah".into()));
    let toggle = at(cx, "hdr-pane".into());
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    draw(cx);
    for block in ["details-workspace", "details-working", "details-context", "details-usage"] {
        assert!(seen(cx, block.into()).is_none(), "a person's DM: no {block}");
    }
}

fn builds(l: &str) -> bool {
    l.contains("debug_selector") || l.contains("Button::") || l.contains(".id(")
}

/// What builds a chat box, a strip or a model control outside the kit: a pill of the box's height, the old strip, or a
/// model chip of its own.
fn offences(src: &str) -> Vec<String> {
    let rules: [(&str, fn(&str) -> bool); 3] = [
        ("a box of the kit's pill height", |l| l.contains(".h(") && l.contains("composer::PILL_H")),
        ("a strip under the box", |l| (l.contains("\"thread-strip\"") && builds(l)) || l.contains("fn under_box")),
        // B2 (Max, Nov 27 1255 walk, shot 06): the model is chosen in the box only; a header's model chip is one more.
        ("a model control", |l| ["\"strip-model\"", "\"composer-model\"", "\"hdr-chips\"", "\"hdr-model\"", "\"model-chip\""].iter().any(|s| l.contains(s)) && builds(l)),
    ];
    let mut out = Vec::new();
    for (n, line) in src.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") || code.starts_with("assert") {
            continue;
        }
        for (what, hit) in rules {
            if hit(code) {
                out.push(format!("line {}: {what}", n + 1));
            }
        }
    }
    out
}


fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_scene_builds_its_own_chat_box() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(files.len() > 50, "control: the scan reads the scenes ({})", files.len());
    let mut found = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let hits = offences(&std::fs::read_to_string(&f).unwrap());
        found.extend(hits.into_iter().map(|h| format!("{rel} {h}")));
    }
    assert!(found.is_empty(), "chat boxes outside the kit:\n{}", found.join("\n"));
}

#[test]
fn the_chat_box_scan_catches_planted_ones() {
    let planted = [
        "    let b = div().h(u(nova_kit::controls::composer::PILL_H)).rounded_full();",
        "    div().debug_selector(|| \"thread-strip\".into())",
        "    fn under_box(&self) -> Div {",
        "    Button::new(\"strip-model\", ButtonKind::Text)",
        "    div().id(\"hdr-chips\").child(model)",
        "    .debug_selector(|| \"hdr-model\".into())",
    ];
    for p in planted {
        assert_eq!(offences(p).len(), 1, "planted: {p}");
    }
    assert!(offences("    let c = Composer::new(\"composer\", cx);\n    // the strip-model was here").is_empty(), "control: the kit composer and a comment pass");
}

/// Max, Nov 27 walk (shot 201d): Details opened on a coding thread beside its code pane left the chat a sliver, its
/// words one letter a line. Where the chat's share cannot hold the chat and Details, Details covers the chat.
#[gpui::test]
fn details_beside_the_code_pane_never_leaves_the_chat_a_sliver(cx: &mut TestAppContext) {
    let key = nova_scenes::pages::surfaces::SAMPLE_THREAD;
    let cx = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    assert!(seen(cx, "pane-close".into()).is_some(), "control: the code pane is open");
    cx.update(|_, cx| nova_scenes::chat::thread(key, cx).update(cx, |v, cx| v.toggle_details(cx)));
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert!(seen(cx, "details-pane".into()).is_some(), "Details is open");
    let pane = at(cx, "details-pane".into());
    if let Some(boxed) = seen(cx, format!("composer-{key}-box")) {
        let w = f32::from(boxed.size.width);
        // Covered: the chat's box lies under Details.
        let covered = pane.left() <= boxed.left() && boxed.right() <= pane.right();
        assert!(covered || w >= nova_scenes::chat::side::CHAT_MIN - 64.0, "the chat keeps its own width or is covered: its box is {w} wide at {boxed:?}, Details {pane:?}");
    }
}

/// Max, Nov 27 walk (#2311 follow-up): a coding thread with its code pane open had no way into Details but the
/// context warning mark. The chat column's own top-right corner carries the same toggle. Contract change (Max on r6,
/// Nov 29 22:03: "The side panel should close when any other side panel opens up", one side panel at a time): Details
/// opens and the code pane shuts, where it stood over the chat column with the pane kept.
#[gpui::test]
fn a_coding_thread_beside_its_code_pane_opens_details_from_its_header(cx: &mut TestAppContext) {
    let cx = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    assert!(seen(cx, "pane-close".into()).is_some(), "control: the code pane is open");
    let tabs = at(cx, "pane-tabs".into());
    let toggle = at(cx, "hdr-pane".into());
    assert!(toggle.right() <= tabs.left(), "the toggle stands over the chat, not the pane: {toggle:?} {tabs:?}");
    assert!(f32::from(toggle.top()) >= 0.0 && f32::from(toggle.bottom()) <= nova_kit::units::HEADER_H + 1.0, "in the header row: {toggle:?}");
    assert!(seen(cx, "details-pane".into()).is_none(), "control: Details is shut");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert!(seen(cx, "details-pane".into()).is_some(), "Details opens");
    assert!(seen(cx, "pane-close".into()).is_none() && seen(cx, "pane-tabs".into()).is_none(), "and the code pane shuts");
    let again = at(cx, "hdr-pane".into());
    cx.simulate_click(again.center(), gpui::Modifiers::none());
    draw(cx);
    nova_kit::motion::run_out();
    cx.update(|w, cx| { w.simulate_next_frame(cx); });
    draw(cx);
    assert!(seen(cx, "details-pane".into()).is_none(), "the same toggle closes it");
}

#[test]
fn a_working_time_is_coarse_and_says_when_it_next_changes() {
    use nova_scenes::chat::details::{elapsed_words, next_change};
    for (secs, words, next) in [(0, "0s", 1), (45, "45s", 1), (59, "59s", 1), (60, "1m", 60), (134, "2m", 46), (3600, "1h", 60), (3900, "1h 5m", 60)] {
        assert_eq!(elapsed_words(secs), words, "{secs}");
        assert_eq!(next_change(secs), next, "{secs}");
    }
}

/// Max, Nov 27 walk (#2311 follow-up): a working row in Details said only "Working". The session's start is its
/// `spawned` record's time; the row counts from there and repaints only while Details draws it.
#[gpui::test]
fn a_working_row_counts_its_time_and_wakes_only_while_details_shows_it(cx: &mut TestAppContext) {
    use nova_scenes::chat::data::Item;
    nova_scenes::chat::stage(nova_scenes::chat::Moment::Sessions3);
    let cx = open(cx, Route::Channel("site-launch".into()));
    let view = cx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    view.update(cx, |v, cx| {
        let at = nova_data::now_ms() - 125_000;
        for i in v.model.items.iter_mut() {
            if let Item::Session { status: Some(nova_shell::SessionStatus::Working), since, .. } = i {
                *since = Some(at);
            }
        }
        cx.notify();
    });
    draw(cx);
    assert!(!view.read_with(cx, |v, _| v.details_tick.get()), "Details shut: no timer");
    let toggle = at(cx, "hdr-pane".into());
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    draw(cx);
    assert!(seen(cx, "details-working".into()).is_some(), "control: the Working block draws");
    assert!(seen(cx, "details-working-time-2m".into()).is_some(), "the row says how long it has run");
    assert!(view.read_with(cx, |v, _| v.details_tick.get()), "a repaint is armed while it shows");
}

/// Max, Nov 27 walk (201k): where the box is narrow the tail drops its effort; the model menu it opens still checks
/// the effort the thread runs on, not the last one picked anywhere.
#[gpui::test]
fn the_model_menu_checks_the_effort_the_tail_names(cx: &mut TestAppContext) {
    let key = nova_scenes::pages::surfaces::SAMPLE_THREAD;
    let cx = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    let view = cx.update(|_, cx| nova_scenes::chat::thread(key, cx));
    let levels = nova_scenes::pages::foundations::composer::levels_of("Opus 5.5");
    assert!(levels.len() >= 2, "control: the model has efforts to pick from");
    let ix = levels.iter().position(|l| !l.recommended).expect("a level that is not the default");
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| {
        c.effort = Some(ix);
        cx.notify();
    });
    view.update(cx, |_, cx| cx.notify());
    draw(cx);
    let tail = at(cx, format!("composer-{key}-model"));
    cx.simulate_click(tail.center(), gpui::Modifiers::none());
    draw(cx);
    // Contract change ("I don't like the effort picker under the model, I'd like to pop it to the right."): the levels are in the flyout Right opens.
    cx.simulate_keystrokes("right");
    draw(cx);
    let want = format!("model-menu-level-{}:on", levels[ix].label);
    assert!(seen(cx, want.clone()).is_some(), "the menu checks {}", levels[ix].label);
}

/// Max, Nov 27 walk (j4d, #2311 follow-up): in a channel's Details the Channel and Workspace words started a face's
/// width left of the People and Working names. Every row's words start on one edge.
#[gpui::test]
fn every_details_row_starts_its_words_on_one_edge(cx: &mut TestAppContext) {
    nova_scenes::chat::stage(nova_scenes::chat::Moment::Sessions3);
    let cx = open(cx, Route::Channel("site-launch".into()));
    let toggle = at(cx, "hdr-pane".into());
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    draw(cx);
    let edge = f32::from(at(cx, "details-member-0-words".into()).left());
    // Contract change: the place is one row (the device's icon, then the folder's path), so the computer has no row
    // of its own beside the folder's.
    let mut rows = vec!["hdr-search-words".to_string(), "details-board-words".into(), "details-workspace-folder-words".into()];
    let working = (0..40).map(|i| format!("details-working-{i}-words")).find(|s| seen(cx, s.clone()).is_some()).expect("a working row");
    rows.push(working);
    for r in rows {
        let left = f32::from(at(cx, r.clone()).left());
        assert!((left - edge).abs() < 0.5, "{r} starts at {left}, the names at {edge}");
    }
}

/// Max, Nov 27 1255 walk (B1, shots 03 and 22): the model picker drawn under the box with its provider logo on New and
/// beside the work panel. Every chat surface, New (chat, code and channel) and the coding thread with its pane open, at
/// the full window and the least: a model control, where there is one, lies inside its box, and no old part draws.
#[gpui::test]
fn the_model_is_inside_the_box_on_every_surface_at_every_width(cx: &mut TestAppContext) {
    use nova_scenes::chat::Moment;
    let mut cases: Vec<(String, Option<Moment>, Route, String)> = surfaces().into_iter().map(|(n, _, r, k)| (n, None, r, k)).collect();
    for (n, m) in [("new chat", Moment::Thread102), ("new code", Moment::Code101k), ("new channel", Moment::Channel101c)] {
        cases.push((n.into(), Some(m), Route::NewThread, "new".into()));
    }
    let coding = nova_scenes::pages::surfaces::SAMPLE_THREAD;
    cases.push(("coding, work panel open".into(), None, nova_scenes::pages::surfaces::scene_route("changes"), coding.into()));
    let mut models = 0;
    for w in [WINDOW_W, 1200., 1040., 900., 800., nova_kit::units::WINDOW_MIN_W] {
        for (name, moment, route, key) in &cases {
            if let Some(m) = moment {
                nova_scenes::chat::stage(*m);
            }
            let cx = open(cx, route.clone());
            cx.simulate_resize(size(px(w), px(WINDOW_H)));
            draw(cx);
            let name = format!("{name} at {w}");
            for part in OLD_PARTS.iter().chain(["strip-model-logo", "composer-model-logo", "hdr-chips", "model-chip"].iter()) {
                assert!(seen(cx, part.to_string()).is_none(), "{name}: no {part}");
            }
            // Under COVER_BELOW the code pane covers the chat: its column is drawn 0 wide and clips all of it.
            let covered = seen(cx, "pane-chat".into()).is_some_and(|c| f32::from(c.size.width) < 1.0);
            if let Some(model) = seen(cx, format!("composer-{key}-model")).filter(|_| !covered) {
                models += 1;
                let boxed = at(cx, format!("composer-{key}-box"));
                assert!(
                    model.left() >= boxed.left() && model.right() <= boxed.right() && model.top() >= boxed.top() && model.bottom() <= boxed.bottom(),
                    "{name}: the model {model:?} lies inside the box {boxed:?}"
                );
            }
            cx.update(|w, _| w.remove_window());
        }
    }
    assert!(models >= 4, "control: the model shows on New's code box and the coding thread at both widths ({models})");
}

/// The kit's box has no model under it (B1): the old "model item under the box" switch is gone, not just unused.
#[test]
fn the_kit_box_keeps_no_switch_for_a_model_under_it() {
    let src = include_str!("../../kit/src/controls/composer.rs");
    assert!(src.contains("fn tail_part"), "control: the scan reads the kit composer");
    for gone in ["model_below", "set_model_below"] {
        assert!(!src.contains(gone), "the kit composer still carries {gone}");
    }
}

/// Max, Nov 27 1255 walk (B3, shot 06): Details clipped at its right edge, its round face and its title cut. Open on a
/// Pilot DM, a person's DM, a channel and a coding thread, at the full window and the least, every block lies inside
/// the pane.
#[gpui::test]
fn details_draws_whole_inside_its_pane_at_every_width(cx: &mut TestAppContext) {
    let parts = ["details-face", "details-name", "details-room-name", "details-model", "details-people", "details-workspace", "details-working", "details-usage", "details-context"];
    let mut checked = 0;
    for w in [WINDOW_W, nova_kit::units::WINDOW_MIN_W] {
        for route in [Route::Dm("Lead".into()), Route::Dm("Priya Shah".into()), Route::Channel("site-launch".into()), nova_scenes::pages::surfaces::scene_route("changes")] {
            nova_scenes::chat::stage(nova_scenes::chat::Moment::Sessions3);
            let cx = open(cx, route.clone());
            cx.simulate_resize(size(px(w), px(WINDOW_H)));
            draw(cx);
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            draw(cx);
            // A chat its code pane covers has no column to open Details over. Walk r4 (one pane at a time with a switch):
            // a covered chat is not drawn at all, the pane's back arrow standing in its place.
            let covered = match seen(cx, "pane-chat".into()) {
                Some(c) => f32::from(c.size.width) < 1.0,
                None => seen(cx, "pane-close".into()).is_some(),
            };
            if covered {
                cx.update(|w, _| w.remove_window());
                continue;
            }
            let toggle = seen(cx, "hdr-pane".into()).unwrap_or_else(|| panic!("{route:?} at {w}: no Details toggle"));
            cx.simulate_click(toggle.center(), gpui::Modifiers::none());
            draw(cx);
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            draw(cx);
            let pane = seen(cx, "details-pane".into()).unwrap_or_else(|| panic!("{route:?} at {w}: details-pane is not drawn"));
            let win = cx.update(|w, _| w.viewport_size().width);
            assert!(pane.right() <= win + px(0.5), "{route:?} at {w}: the pane {pane:?} ends inside the window {win:?}");
            for p in parts {
                if let Some(b) = seen(cx, p.into()) {
                    checked += 1;
                    assert!(b.left() >= pane.left() - px(0.5) && b.right() <= pane.right() + px(0.5), "{route:?} at {w}: {p} {b:?} lies inside the pane {pane:?}");
                }
            }
            cx.update(|w, _| w.remove_window());
        }
    }
    assert!(checked >= 16, "control: the blocks were found ({checked})");
}

/// Walk 1739 K1: Max could not type in the box after using the plus menu, the model menu, Details and the work panel's
/// Terminal. After each one opens and closes, a key typed with nothing else focused lands in the box (no click first).
#[gpui::test]
fn typing_reaches_the_box_after_each_surface_opens_and_closes(cx: &mut TestAppContext) {
    let key = nova_scenes::pages::surfaces::SAMPLE_THREAD;
    let cx = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    // Contract change (Max, Nov 30 11:38: the pane "usually takes up almost like 60 of the page"): the pane first opens at
    // 40% of the page, where the tabs short of room go under More; this test is about the tab row with the room the pane
    // had, so the pane is widened to it first.
    cx.update(|w, cx| nova_scenes::pages::surfaces::widen_pane(w, cx));
    draw(cx);
    let view = cx.update(|_, cx| nova_scenes::chat::thread(key, cx));
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    let boxed = at(cx, format!("composer-{key}-box"));
    cx.simulate_click(boxed.center(), gpui::Modifiers::none());
    draw(cx);
    cx.simulate_keystrokes("a");
    draw(cx);
    let text = |cx: &mut VisualTestContext| composer.read_with(cx, |c, cx| c.text(cx));
    assert_eq!(text(cx), "a", "control: a key reaches the box");
    let mut typed = String::from("a");
    let mut fails = Vec::new();
    // Contract change (Max on r6, Nov 29 22:03: one side panel at a time): Details shuts the code pane, so the Terminal
    // tab is opened before it.
    let surfaces: [(&str, String, &str); 4] = [
        ("the plus menu", format!("composer-{key}-add"), "escape"),
        ("the model menu", format!("composer-{key}-model"), "escape"),
        ("the Terminal tab", "pane-tab-Terminal".into(), "pane-tab-Changes"),
        ("Details", "hdr-pane".into(), "hdr-pane"),
    ];
    for (i, (what, opener, closer)) in surfaces.iter().enumerate() {
        let b = at(cx, opener.clone());
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        draw(cx);
        if *closer == "escape" {
            cx.simulate_keystrokes("escape");
        } else {
            let c = at(cx, closer.to_string());
            cx.simulate_click(c.center(), gpui::Modifiers::none());
        }
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        draw(cx);
        let k = ["b", "c", "d", "e"][i];
        cx.simulate_keystrokes(k);
        draw(cx);
        typed.push_str(k);
        let got = text(cx);
        if got != typed {
            fails.push(format!("after {what}: the box holds {got:?}, not {typed:?}"));
            typed = got;
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Walk 1739 K7 (13.png): with the code pane shut the header held two near-identical panel icons, Details and the work
/// panel. Each door wears its own glyph, and both are drawn where the person looks for them. Contract change (Max on r6, Nov 29 22:03: the </> header button is dropped, Code is in the + menu): the work panel's
/// door is the + now.
#[gpui::test]
fn the_header_doors_to_details_and_the_work_panel_look_different(cx: &mut TestAppContext) {
    use nova_scenes::chat::{DETAILS_GLYPH, WORK_PANEL_GLYPH};
    assert_ne!(DETAILS_GLYPH, WORK_PANEL_GLYPH, "two doors, two glyphs");
    assert!(!["panel-right", "layout", "sidebar"].contains(&WORK_PANEL_GLYPH) || !["panel-right", "layout", "sidebar"].contains(&DETAILS_GLYPH), "not two panel shapes");
    let cx = open(cx, nova_scenes::pages::surfaces::scene_route("changes"));
    let close = at(cx, "pane-close".into());
    cx.simulate_click(close.center(), gpui::Modifiers::none());
    draw(cx);
    assert!(seen(cx, "hdr-pane".into()).is_some() && seen(cx, "hdr-panels".into()).is_some(), "both doors show with the pane shut");
}

/// The owner ("I said I want to migrate to the Reason Machines one where it's double lined... for
/// every type of messaging format... except for pilots and DMs"; on the Pilot box: "the circle should get bigger"):
/// each conversation kind maps to its box. A coding thread and a channel stand as the two layers at rest; a Pilot's DM,
/// a person's DM and a group chat keep the one row. Every box's send is the one bigger circle. The surfaces come from
/// the sample sidebar, the coding thread from its scene.
#[gpui::test]
fn each_conversation_kind_maps_to_its_box(cx: &mut TestAppContext) {
    use nova_kit::controls::composer::{ONE_LINE_H, PILL_H, SEND_D};
    assert!(SEND_D >= 32.0, "the send circle is bigger than walk r5's 28: {SEND_D}");
    let m = nova_scenes::fixtures::sample_sidebar();
    // (what, route, the box's key, two layers)
    let mut cases: Vec<(String, Route, String, bool)> = Vec::new();
    for sec in &m.sections {
        for c in &sec.channels {
            cases.push((format!("channel {} / {}", sec.title, c.name), c.route(), c.key.to_string(), true));
        }
    }
    for d in &m.direct {
        let kind = match d.who {
            nova_shell::DmWho::Pilot(_) => "pilot dm",
            nova_shell::DmWho::Person { .. } => "person dm",
            nova_shell::DmWho::Group(_) => "group chat",
        };
        cases.push((format!("{kind} / {}", d.name), Route::Dm(d.key.clone()), format!("dm:{}", d.key), false));
    }
    cases.push(("coding thread".into(), nova_scenes::pages::surfaces::scene_route("changes"), nova_scenes::pages::surfaces::SAMPLE_THREAD.to_string(), true));
    let mut seen_kinds = std::collections::BTreeSet::new();
    for (name, route, key, tall) in cases {
        let cx = open(cx, route);
        let (Some(boxed), Some(send)) = (seen(cx, format!("composer-{key}-box")), seen(cx, format!("composer-{key}-send"))) else {
            cx.update(|w, _| w.remove_window());
            continue;
        };
        let h = f32::from(boxed.size.height);
        let want = if tall { ONE_LINE_H } else { PILL_H };
        assert!((h - want).abs() < 1.5, "{name}: {} at rest: {h} (want {want})", if tall { "two layers" } else { "the one row" });
        assert!((f32::from(send.size.width) - SEND_D).abs() < 0.5, "{name}: send is the one {SEND_D} circle: {send:?}");
        seen_kinds.insert(name.split(" / ").next().unwrap().split(' ').take(2).collect::<Vec<_>>().join(" "));
        cx.update(|w, _| w.remove_window());
    }
    for k in ["channel", "pilot dm", "person dm", "coding thread"] {
        assert!(seen_kinds.iter().any(|s| s.starts_with(k)), "control: a {k} was measured: {seen_kinds:?}");
    }
}
