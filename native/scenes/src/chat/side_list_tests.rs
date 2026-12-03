//! The side panel floats at rest and lifts into one card on hover or keyboard focus. At rest a coding thread's panel is
//! what its run card holds, one plain row each on the page's ground at the thread's right, no card, no rail; a pointer
//! over them or the keyboard in them lifts the same rows into the popover card, lights the row under the pointer and
//! adds More last; moving away settles them. The rows and the thread never move while it lifts or settles. The rows
//! stand in groups with air between them, Usage last. Context opens the run card, the header's panel toggle minimises
//! the panel to a column of icons (in the same groups) and the choice is kept, a window too narrow for the rows shows
//! the same column, whose hover opens the panel's card over it, and a Pilot's chat and a sub-thread beside a chat get
//! the same panel.
#![cfg(test)]
use gpui::{div, px, size, AppContext, Bounds, Entity, InteractiveElement, Modifiers, ParentElement, Pixels, Styled, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::data::{self, DocChip, Item};
use super::view::ThreadView;


fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// Draws until every motion has landed.
fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

/// The lift's fade, walked on the clock until it has landed (it is a menu's: 160 ms in, 100 out).
fn walk(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        nova_kit::motion::skip_ahead(std::time::Duration::from_millis(100));
        settle(vcx);
    }
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    init(cx);
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    vcx
}

/// The lift of the list last drawn (0 at rest, 1 lifted) and its lit rows.
fn lift() -> (f32, Vec<String>) {
    let (k, lit) = super::side_list::drawn();
    (k, lit.into_iter().map(|s| s.to_string()).collect())
}

fn lifted() -> bool {
    lift().0 > 0.999
}

fn lit(key: &str) -> bool {
    lift().1.iter().any(|k| k == key)
}

/// A surface drawn with nothing of the card: no border, no fill, no shadow.
const BARE: (f32, f32, bool) = (0.0, 0.0, false);

fn ground(of: &str) -> Option<(f32, f32, bool)> {
    super::side_list::ground(of)
}

/// The pane this window shows beside the thread.
fn shows(vcx: &mut VisualTestContext) -> Option<crate::pages::surfaces::panels::Panel> {
    vcx.update(|w, cx| crate::pages::surfaces::frame::shown_pane(w).and_then(|st| crate::pages::surfaces::panels::showing(st.read(cx))))
}

const ROWS: [&str; 3] = ["side-list-context", "side-list-changes", "side-list-outputs"];

/// Where the rows and the thread stand: every row, the chat box and the chat's column.
fn places(vcx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
    let box_sel = format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD);
    ROWS.iter().map(|s| s.to_string()).chain([box_sel, "composer-column".to_string()]).map(|s| {
        let at = b(vcx, &s);
        (s, at)
    }).collect()
}

/// At rest a coding thread's side panel is plain rows at its right, under the top bar, among them Changes, Outputs and
/// Context, each its name and a glyph or a meter at its end. No card stands (no run card, no rail), the rows are not
/// lifted, and there is no More row; the chat box stands clear of them. Contract change (Context stood first, over
/// Changes and Outputs): the rows follow the run card's order, so Context, the card's last section, is the last row.
#[gpui::test]
fn a_coding_threads_side_panel_rests_as_plain_rows(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let list = at(vcx, "side-list").expect("the side panel's rows at rest");
    for sel in ROWS {
        let row = b(vcx, sel);
        assert!(list.contains(&row.center()), "{sel} is one of the list's rows: {row:?} in {list:?}");
    }
    let (context, changes, outputs) = (b(vcx, ROWS[0]), b(vcx, ROWS[1]), b(vcx, ROWS[2]));
    assert!(changes.bottom() <= outputs.top() + px(0.5) && outputs.bottom() <= context.top() + px(0.5), "Changes, Outputs, then Context: {changes:?} {outputs:?} {context:?}");
    for sel in ["obs-card", "obs-rail", "side-list-more"] {
        assert!(at(vcx, sel).is_none(), "at rest no {sel}");
    }
    assert_eq!(lift(), (0.0, Vec::new()), "at rest the rows are not lifted, none lit");
    let window = vcx.update(|w, _| w.viewport_size());
    assert!(window.width - list.right() <= px(super::obs::CARD_INSET + 0.5), "at the window's right: {list:?} in {window:?}");
    let boxed = b(vcx, &format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD));
    assert!(boxed.right() <= list.left(), "the chat box stands clear of the rows: {boxed:?} beside {list:?}");
}

/// A pointer over the rows lifts them into the card: it is drawn lifted, the hovered row is lit and More stands last,
/// under the rows. Nothing moves: every row, the chat box and the chat's column stand exactly where they stood. Moving
/// away settles it back to plain rows in the same places.
#[gpui::test]
fn hover_lifts_the_rows_into_a_card_and_nothing_moves(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let rest = places(vcx);
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    walk(vcx);
    assert!(lifted(), "the hover lifts the rows into the card");
    assert!(lit("changes"), "the row under the pointer is lit");
    assert!(!lit("context"), "control: the row away from the pointer is not");
    let (more, outputs) = (b(vcx, "side-list-more"), b(vcx, "side-list-outputs"));
    assert!(more.top() >= outputs.bottom() - px(0.5) && b(vcx, "side-list").contains(&more.center()), "More stands last, in the card: {more:?} under {outputs:?}");
    assert_eq!(places(vcx), rest, "lifted, nothing moved");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "side-list-more").is_none(), "away, it settles: no More");
    assert_eq!(lift(), (0.0, Vec::new()), "away, it settles: not lifted, none lit");
    assert_eq!(places(vcx), rest, "settled, nothing moved");
}

/// Under reduced motion the lift lands at once: the very next frame after the pointer arrives, with no clock walked.
#[gpui::test]
fn under_reduced_motion_the_lift_lands_at_once(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    settle(vcx);
    assert!(lifted(), "lifted at once");
}

/// The keyboard reaches the rows: Tab moves focus through the window's controls, and once a row holds it the list is
/// lifted with that row lit, as under the pointer.
#[gpui::test]
fn keyboard_focus_in_the_rows_lifts_them(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let mut reached = None;
    for _ in 0..80 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        if let Some(sel) = ROWS.iter().find(|s| at(vcx, &format!("{s}-focus-ring")).is_some()) {
            reached = Some(*sel);
            break;
        }
    }
    let sel = reached.expect("Tab reaches a row of the side panel");
    assert!(lifted(), "focus in the rows lifts them");
    assert!(lit(sel.trim_start_matches("side-list-")), "the focused row is lit");
}

/// Context opens the run card from its row: the card over the chat, with its Context section; its minimise puts it
/// away again and the rows are back.
#[gpui::test]
fn context_opens_the_run_card_from_its_row(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let row = b(vcx, "side-list-context");
    vcx.simulate_click(row.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_some() && at(vcx, "obs-context").is_some(), "the run card, with the thread's context");
    let away = b(vcx, "obs-minimize");
    vcx.simulate_click(away.center(), Modifiers::none());
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_none(), "put away");
    assert!(at(vcx, "side-list-context").is_some(), "the rows are back");
}

/// The header's panel toggle minimises the side panel to its column of icons, and the choice is kept for coding
/// threads; a second press brings the rows back. Contract change (the toggle hid the panel entirely, with no rail or
/// room kept): no state hides the panel, so minimised it is the column.
#[gpui::test]
fn the_panel_toggle_minimises_the_side_panel_to_its_column_and_the_choice_is_kept(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let toggle = b(vcx, "hdr-side");
    vcx.simulate_click(toggle.center(), Modifiers::none());
    walk(vcx);
    for sel in ["side-list", "side-list-open", "obs-rail", "obs-card"] {
        assert!(at(vcx, sel).is_none(), "minimised: no {sel}");
    }
    assert!(at(vcx, "side-rail").is_some(), "minimised: the column of icons stands");
    assert!(super::obs::minimized(), "the choice is kept");
    let toggle = b(vcx, "hdr-side");
    vcx.simulate_click(toggle.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "side-list-context").is_some() && !super::obs::minimized(), "shown again, and that is kept too");
}

/// A Pilot's chat gets the same panel once a run said how full its context is, and never gives it room: at the
/// reference window the column's gutter cannot hold the rows, so the column of icons stands over the gutter and the
/// chat box stays where it stood. Hovering the column opens the panel's card over it, and its Context opens Details,
/// where the context reads whole. Contract change (the gutter held one panel glyph that lifted the rows): the panel minimises to
/// its column, never to one glyph standing for it.
#[gpui::test]
fn a_pilots_chat_keeps_its_context_in_the_column_and_it_opens_details(cx: &mut TestAppContext) {
    init(cx);
    super::stage(super::Moment::Thread102);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Scout".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(864.)));
    settle(vcx);
    let view = vcx.update(|_, cx| super::thread("dm:Scout", cx));
    view.update(vcx, |v, cx| {
        v.context = None;
        cx.notify();
    });
    settle(vcx);
    assert!(at(vcx, "side-rail").is_none() && at(vcx, "side-list").is_none(), "control: nothing said about context yet, no panel");
    let boxed = b(vcx, "composer-dm:Scout-box");
    view.update(vcx, |v, cx| v.demo_event(serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": 124_000, "context_window": 200_000 }), cx));
    settle(vcx);
    assert!(at(vcx, "details-pane").is_none(), "control: Details is shut");
    assert_eq!(b(vcx, "composer-dm:Scout-box"), boxed, "the chat box stays where it stood");
    let icon = at(vcx, "side-rail-context").expect("the Pilot's chat keeps its Context in the column");
    assert!(at(vcx, "side-list-context").is_none() && at(vcx, "side-list-open").is_none(), "no rows and no lone glyph where the gutter cannot hold the rows");
    assert!(at(vcx, "side-rail-changes").is_none(), "a Pilot's chat is a conversation: no Changes");
    vcx.simulate_mouse_move(icon.center(), None, Modifiers::none());
    walk(vcx);
    assert!(lifted() && at(vcx, "side-list-context").is_some(), "the pointer opens the panel's card, Context in it");
    vcx.simulate_click(icon.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "details-pane").is_some() && at(vcx, "details-context").is_some(), "Context opens Details on the context");
}

/// The sample coding thread's side panel minimised: one icon per section, top to bottom, as its rows stand: the
/// computer it runs on, its project, its scripts, Changes, its pull request, Outputs, its dev server, the sub-threads
/// running, Context, and its plan's usage.
const ICONS: [&str; 10] = ["side-rail-environment", "side-rail-project", "side-rail-scripts", "side-rail-changes", "side-rail-pr", "side-rail-outputs", "side-rail-servers", "side-rail-subthreads", "side-rail-context", "side-rail-usage"];

/// The panel's groups, top to bottom, each a tier and a part of it: where it runs (the computer and its project, then
/// its setup scripts), what the run did (Changes and the pull request, then Outputs, the files and the dev server, then
/// each sub-thread at work), then its meters (Context, and the plan's usage last).
const GROUPS: [(&str, (u8, u8)); 11] = [
    ("environment", (0, 0)),
    ("project", (0, 0)),
    ("script", (0, 1)),
    ("changes", (1, 0)),
    ("pr", (1, 0)),
    ("outputs", (1, 1)),
    ("file", (1, 1)),
    ("servers", (1, 1)),
    ("subthread", (1, 2)),
    ("context", (2, 0)),
    ("usage", (2, 0)),
];

/// The group of a row's or an icon's key: "script-1" and the column's "scripts" are the scripts', "subthread-0" and
/// the column's "subthreads" the sub-threads'.
fn group(key: &str) -> (u8, u8) {
    let base = key.split('-').next().unwrap_or(key);
    let base = base.strip_suffix('s').filter(|b| *b == "script" || *b == "subthread").unwrap_or(base);
    GROUPS.iter().find(|(k, _)| *k == base).map(|(_, g)| *g).unwrap_or_else(|| panic!("{key} has a group"))
}

/// How many rows stand together between the gaps the panel draws for these keys.
fn blocks(keys: &[&str]) -> Vec<usize> {
    let groups: Vec<(u8, u8)> = keys.iter().map(|k| group(k)).collect();
    let mut out: Vec<usize> = Vec::new();
    for air in super::side_list::apart(&groups) {
        match out.last_mut() {
            Some(n) if !air => *n += 1,
            _ => out.push(1),
        }
    }
    out
}

/// At rest a coding thread's floating panel keeps what its card holds, one line each in the rows' rhythm, top to
/// bottom: the computer it runs on (its name and the device's glyph), its project (the folder's name), each script
/// (dev, test), Changes with the lines added and removed, its pull request (its title and number), Outputs, its dev
/// server where it listens and the sub-threads running as the card says it ("2 running") while something runs, one
/// meter per plan window (a thin bar, its share and its pace mark), and Context (the same bar, its share and the mark
/// where it compacts). Each is one row high, in the list, the rows of a group flush and air between the groups.
/// Contract change (the plan's windows stood before Context, every row flush): the person asked for the rows bunched
/// in groups with air between, Context next to the sub-threads and Usage at the end.
#[gpui::test]
fn at_rest_the_panel_keeps_the_cards_items_one_line_each(cx: &mut TestAppContext) {
    use super::side_list::Meter;
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let (entries, run) = view.read_with(vcx, |v, cx| (super::side_list::entries(v, cx), super::obs::run(v, cx)));
    let keys: Vec<String> = entries.iter().map(|e| e.key.to_string()).collect();
    let scripts: Vec<String> = (0..run.scripts.len()).map(|i| format!("script-{i}")).collect();
    let windows: Vec<String> = (0..run.windows.len()).map(|i| format!("usage-{i}")).collect();
    let at_work: Vec<&super::obs::Child> = run.children.iter().filter(|c| matches!(c.status, Some(nova_shell::SessionStatus::Working | nova_shell::SessionStatus::NeedsYou))).collect();
    let live: Vec<String> = (0..at_work.len()).map(|i| format!("subthread-{i}")).collect();
    assert!(scripts.len() == 2 && !windows.is_empty() && !run.prs.is_empty(), "control: the sample has two scripts, a pull request and plan windows");
    let want: Vec<String> = ["environment", "project"]
        .iter()
        .map(|s| s.to_string())
        .chain(scripts.clone())
        .chain(["changes", "pr", "outputs", "servers"].iter().map(|s| s.to_string()))
        .chain(live.clone())
        .chain(["context".to_string()])
        .chain(windows.clone())
        .collect();
    assert_eq!(keys, want, "the card's items, in its order");
    let e = |k: &str| entries.iter().find(|e| e.key.as_ref() == k).cloned().unwrap_or_else(|| panic!("{k}"));
    assert_eq!((e("environment").words, e("environment").glyph), (run.computer.clone(), run.machine), "the computer it runs on: its name and the device's glyph");
    let repo = run.repo.clone().expect("control: the sample's repository");
    assert_eq!(e("project").words, repo.name, "its project: the folder's name");
    for (i, s) in run.scripts.iter().enumerate() {
        assert_eq!(e(&format!("script-{i}")).words, s.name, "each script by its name");
    }
    let (added, removed) = repo.diff.expect("control: the sample's diff");
    assert_eq!(e("changes").figure.as_deref(), Some(format!("+{added} \u{2212}{removed}").as_str()), "Changes says the lines added and removed");
    let pr = &run.prs[0];
    assert_eq!((e("pr").words, e("pr").figure.clone()), (pr.title.clone(), pr.number.map(|n| format!("#{n}").into())), "its pull request: its title and number");
    assert_eq!(e("servers").words, run.servers[0].at, "its dev server where it listens");
    assert!(live.len() == 2 && run.children.len() == 3, "control: the sample has two sub-threads at work and one done");
    for (i, c) in at_work.iter().enumerate() {
        let row = e(&format!("subthread-{i}"));
        assert_eq!((row.words, row.glyph), (c.title.clone(), "corner-down-right"), "each sub-thread at work by its title, on the arrow a sub-thread hangs off");
    }
    assert!(matches!(e("context").meter, Some(Meter::Context(_))), "Context is a meter");
    let list = b(vcx, "side-list");
    let rows: Vec<Bounds<Pixels>> = want.iter().map(|k| b(vcx, &format!("side-list-{k}"))).collect();
    for (k, r) in want.iter().zip(&rows) {
        assert!(list.contains(&r.center()) && (f32::from(r.size.height) - super::side_list::ROW_H).abs() < 0.5, "{k}: one line, in the list: {r:?} in {list:?}");
    }
    for e in &entries {
        assert_eq!(e.group, group(&e.key), "{}: its group", e.key);
    }
    let keys: Vec<&str> = want.iter().map(|s| s.as_str()).collect();
    assert_eq!(blocks(&keys), [2, 2, 2, 2, 2, 3], "everything running: two by two, the meters three");
    let groups: Vec<(u8, u8)> = keys.iter().map(|k| group(k)).collect();
    let airs = super::side_list::apart(&groups);
    for ((pair, keys), air) in rows.windows(2).zip(want.windows(2)).zip(airs.into_iter().skip(1)) {
        let gap = f32::from(pair[1].top() - pair[0].bottom());
        let apart = if air { super::side_list::GROUP_GAP } else { 0.0 };
        assert!((gap - apart).abs() < 0.5, "{} then {}: {gap} apart, {apart} wanted", keys[0], keys[1]);
        assert!(apart == 0.0 || gap >= 8.0, "{} then {}: two groups stand clearly apart: {gap}", keys[0], keys[1]);
    }
    let now = nova_data::now_ms();
    for (i, w) in run.windows.iter().enumerate() {
        let k = format!("side-list-usage-{i}");
        let (bar, figure) = (b(vcx, &format!("{k}-bar")), b(vcx, &format!("{k}-figure")));
        assert!(bar.right() <= figure.left(), "{k}: the bar, then its share: {bar:?} {figure:?}");
        let pace = super::obs::pace(w, now).expect("control: the sample window has a clock");
        let tick = b(vcx, &format!("{k}-tick"));
        let at_ = f32::from(bar.left()) + pace.elapsed * f32::from(bar.size.width);
        assert!((f32::from(tick.center().x) - at_).abs() < 1.5, "{k}: the pace mark: {tick:?} on {bar:?}, {at_}");
    }
    assert!(at(vcx, "side-list-context-tick").is_some(), "Context's mark where it compacts");
}

/// Air stands between two tiers always, and between two parts of one tier only when the rows before it and the part
/// after it both hold two or more, so no row stands alone between two gaps. The usual panel (the computer, the folder,
/// Changes, Outputs, Context and the plan's two windows) stands two, two and three; with everything running each part
/// stands apart, two by two. Contract change (three groups packed localhost and the sub-threads in with Changes, and
/// six left Changes, Outputs and Context each alone): the parts stand apart whenever neither side would be alone.
#[test]
fn air_stands_between_the_groups_and_never_leaves_a_row_alone() {
    assert_eq!(blocks(&["environment", "project", "changes", "outputs", "context", "usage-0", "usage-1"]), [2, 2, 3], "the usual panel");
    let all = ["environment", "project", "script-0", "script-1", "changes", "pr", "outputs", "servers", "subthread-0", "subthread-1", "context", "usage-0", "usage-1"];
    assert_eq!(blocks(&all), [2, 2, 2, 2, 2, 3], "everything running: each part apart");
    let idle = ["environment", "project", "script-0", "script-1", "changes", "pr", "outputs", "context", "usage-0", "usage-1"];
    assert_eq!(blocks(&idle), [2, 2, 3, 3], "nothing running: Outputs alone stands with Changes and the pull request");
    assert_eq!(blocks(&["environment", "script-0", "script-1", "changes", "outputs", "servers", "subthread-0", "context", "usage-0"]), [3, 4, 2], "a part of one row joins the rows before it, and a part after one row joins it");
}

/// Nothing running (no server, no sub-thread at work): the panel has no Servers or Sub-threads row, and its column no
/// icon for them. Control: the rest stand.
#[gpui::test]
fn with_nothing_running_the_panel_has_no_servers_or_sub_threads(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side-idle");
    for sel in ["side-list-servers", "side-list-subthread-0"] {
        assert!(at(vcx, sel).is_none(), "nothing running: no {sel}");
    }
    for sel in ["side-list-environment", "side-list-project", "side-list-changes", "side-list-context"] {
        assert!(at(vcx, sel).is_some(), "control: {sel} stands");
    }
    press(vcx, "hdr-side");
    assert!(at(vcx, "side-rail-servers").is_none() && at(vcx, "side-rail-subthreads").is_none() && at(vcx, "side-rail-context").is_some(), "the column likewise");
}

fn press(vcx: &mut VisualTestContext, sel: &str) {
    let at = b(vcx, sel);
    vcx.simulate_click(at.center(), Modifiers::none());
    walk(vcx);
}

/// The column of icons stands, every icon in it, one above the next on one vertical line, in the rows' groups (the air
/// between two groups the rows' more than between two icons of one), at the window's right edge, no wider than its
/// strip; no row stands beside it.
fn column_stands(vcx: &mut VisualTestContext, icons: &[&str], what: &str) {
    let col = at(vcx, "side-rail").unwrap_or_else(|| panic!("{what}: the side panel is a column of icons"));
    let at_icons: Vec<Bounds<Pixels>> = icons.iter().map(|s| at(vcx, s).unwrap_or_else(|| panic!("{what}: the column has {s}"))).collect();
    for (s, i) in icons.iter().zip(&at_icons) {
        assert!(col.contains(&i.center()), "{what}: {s} is in the column: {i:?} in {col:?}");
    }
    for pair in at_icons.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top() + px(0.5) && (pair[0].center().x - pair[1].center().x).abs() < px(0.5), "{what}: one column, top to bottom: {:?} over {:?}", pair[0], pair[1]);
    }
    let groups: Vec<(u8, u8)> = icons.iter().map(|s| group(s.trim_start_matches("side-rail-"))).collect();
    let airs: Vec<bool> = super::side_list::apart(&groups).into_iter().skip(1).collect();
    let gaps: Vec<f32> = at_icons.windows(2).map(|i| f32::from(i[1].top() - i[0].bottom())).collect();
    let within = gaps.iter().zip(&airs).find(|(_, air)| !**air).map(|(g, _)| *g);
    for ((gap, air), s) in gaps.iter().zip(&airs).zip(icons.windows(2)) {
        let want = within.unwrap_or(0.0) + if *air { super::side_list::GROUP_GAP } else { 0.0 };
        assert!((gap - want).abs() < 0.5, "{what}: {} then {}: {gap} apart, {want} wanted", s[0], s[1]);
    }
    let window = vcx.update(|w, _| w.viewport_size());
    assert!(window.width - col.right() <= px(super::obs::RAIL_W) && col.size.width <= px(super::obs::RAIL_W), "{what}: slim, at the right edge: {col:?} in {window:?}");
    for sel in ROWS {
        assert!(at(vcx, sel).is_none(), "{what}: no {sel} row beside the column");
    }
    assert!(at(vcx, "side-list-open").is_none(), "{what}: never one lone panel glyph");
}

/// Contract change (the header's toggle hid the panel entirely): minimised, the side panel is a slim column of icons at
/// the right edge, one per section it has: Context, Changes, Outputs and the run's live sections. The choice is kept,
/// and the toggle brings the rows back.
#[gpui::test]
fn minimised_the_side_panel_is_a_column_of_icons_one_per_section(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    press(vcx, "hdr-side");
    assert!(super::obs::minimized(), "the choice is kept");
    column_stands(vcx, &ICONS, "minimised");
    press(vcx, "hdr-side");
    assert!(at(vcx, "side-rail").is_none() && !super::obs::minimized(), "expanded again: no column");
    for sel in ROWS {
        assert!(at(vcx, sel).is_some(), "expanded again: {sel} stands");
    }
}

/// In the column a meter is a small ring filled as far as its row's bar: Context's to the thread's share, Usage's to
/// its most used window, so the panel folded to icons still says how full it runs.
#[gpui::test]
fn in_the_column_the_meters_are_rings_filled_as_far_as_their_bars(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let run = view.read_with(vcx, super::obs::run);
    let context = run.context.expect("control: the sample's context").bar();
    let most = run.windows.iter().map(|w| (w.used_pct / 100.) as f32).fold(0., f32::max);
    assert!(most > 0. && context > 0., "control: both meters are part full");
    press(vcx, "hdr-side");
    for (key, share) in [("context", context), ("usage", most)] {
        assert!(at(vcx, &format!("side-rail-{key}-ring")).is_some(), "{key}: a ring in the column");
        let drawn = super::side_list::rings().into_iter().find(|(k, _)| k.as_ref() == key).map(|(_, s)| s);
        assert!(drawn.is_some_and(|s| (s - share).abs() < 0.001), "{key}: filled to {share}, drew {drawn:?}");
    }
}

/// A sub-thread's row opens it. The sample's sub-threads have no thread of their own, so the press opens the run card,
/// where they read whole.
#[gpui::test]
fn a_sub_threads_row_opens_it_or_the_card(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    press(vcx, "side-list-subthread-0");
    assert!(at(vcx, "obs-card").is_some(), "the run card, with the sub-threads");
}

/// A window too narrow for the rows shows the same column of icons, never one lone panel glyph.
#[gpui::test]
fn a_narrow_window_shows_the_column_of_icons(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    column_stands(vcx, &ICONS, "narrow");
    assert!(!super::obs::minimized(), "a narrow window is not the person minimising the panel");
}

/// No state hides the side panel: the toggle either way, a narrow window either way, and a Pilot's chat too narrow for
/// even the column over its gutter, which takes the column's room then: floating over the chat it covered the chat's
/// words.
#[gpui::test]
fn no_state_hides_the_side_panel_entirely(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let shown = |vcx: &mut VisualTestContext| at(vcx, "side-list-context").is_some() || at(vcx, "side-rail-context").is_some();
    for step in ["minimised", "expanded"] {
        press(vcx, "hdr-side");
        assert!(shown(vcx), "{step}: the panel stands");
    }
    vcx.simulate_resize(size(px(900.), px(864.)));
    walk(vcx);
    assert!(at(vcx, "side-rail-context").is_some(), "narrow: the column stands");
    for step in ["narrow, minimised", "narrow, expanded"] {
        press(vcx, "hdr-side");
        assert!(at(vcx, "side-rail-context").is_some(), "{step}: the column stands");
    }
    init(cx);
    super::stage(super::Moment::Thread102);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Scout".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1000.), px(864.)));
    settle(vcx);
    let view = vcx.update(|_, cx| super::thread("dm:Scout", cx));
    view.update(vcx, |v, cx| v.demo_event(serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": 124_000, "context_window": 200_000 }), cx));
    settle(vcx);
    let icon = at(vcx, "side-rail-context").expect("a Pilot's chat with no gutter keeps its column");
    let (boxed, column) = (b(vcx, "composer-dm:Scout-box"), b(vcx, "composer-column"));
    assert!(boxed.right() <= icon.left() && column.right() <= icon.left(), "the chat stands clear of the column: {boxed:?} {column:?} beside {icon:?}");
}

/// A pane open beside a Pilot's chat (a page) takes its side panel's place where the chat has no gutter for it, as
/// Details does, so the chat keeps the room for its 640 box beside the pane. Control: shut the pane, and the panel
/// stands.
#[gpui::test]
fn a_pane_beside_a_pilots_chat_takes_its_panels_place(cx: &mut TestAppContext) {
    init(cx);
    super::stage(super::Moment::PagePanel221);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1440.), px(900.)));
    settle(vcx);
    assert!(at(vcx, "side-page").is_some(), "control: the page stands beside the chat");
    assert!(at(vcx, "side-rail").is_none() && at(vcx, "side-list").is_none(), "the page takes the panel's place");
    assert!(f32::from(b(vcx, "composer-dm:Lead-box").size.width) >= 640.0, "the chat box keeps 640");
    let view = vcx.update(|_, cx| super::thread("dm:Lead", cx));
    view.update(vcx, |v, cx| {
        v.page_panel = None;
        cx.notify();
    });
    walk(vcx);
    assert!(at(vcx, "side-page").is_none() && (at(vcx, "side-rail-context").is_some() || at(vcx, "side-list-context").is_some()), "control: the page shut, the panel stands");
}

/// Context is a thin bar and its share, the usage meter's look: the bar, then the figure, at the row's end, and a mark
/// on the bar where the thread's CLI compacts by itself, at that share of the window.
#[gpui::test]
fn the_context_row_is_a_bar_and_its_share_with_a_mark_where_it_compacts(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let fill = view.read_with(vcx, |v, cx| v.fill(cx)).expect("the sample thread's context");
    let at_ = fill.tick().expect("control: the sample's CLI compacts");
    let (row, bar, figure, tick) = (b(vcx, "side-list-context"), b(vcx, "side-list-context-bar"), b(vcx, "side-list-context-figure"), b(vcx, "side-list-context-tick"));
    assert!(row.contains(&bar.center()) && row.contains(&figure.center()), "the bar and the figure are on the row: {bar:?} {figure:?} in {row:?}");
    assert!(bar.right() <= figure.left() && figure.right() <= row.right(), "the bar, then the figure, at the row's end: {bar:?} {figure:?} in {row:?}");
    assert!(bar.size.height <= px(super::side_list::GLYPH) && bar.size.width <= px(super::side_list::LIST_W / 4.), "a thin, short bar: {bar:?}");
    let want = f32::from(bar.left()) + at_ * f32::from(bar.size.width);
    assert!((f32::from(tick.center().x) - want).abs() < 1.5, "the mark where it compacts: {tick:?} on {bar:?}, {want}");
    assert!(at(vcx, "side-list-changes-glyph").is_some(), "control: a plain row ends in its glyph");
    assert!(at(vcx, "side-list-context-glyph").is_none() && at(vcx, "side-list-usage-0-glyph").is_none(), "Context, as a plan window, is the word, the bar and the share: no glyph");
}

/// Where the thread's CLI compacts is unknown (a CLI that never compacts by itself), the bar draws no mark rather than
/// one made up. Control: Claude Code, asked by the folder's settings to compact at half its window, has its mark half
/// way along.
#[gpui::test]
fn with_no_known_compaction_point_the_context_bar_has_no_mark(cx: &mut TestAppContext) {
    use nova_kit::controls::composer::ContextUse;
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("side-compact-at"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("side-compact-at");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    std::fs::write(folder.join(".claude").join("settings.json"), r#"{"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"50"}}"#).unwrap();
    for (agent, compacts) in [("claude", true), ("pi", false)] {
        let id = {
            let s = api.store.lock().unwrap();
            let id = s.create_thread_as("Fix the header", agent, None, "chat", Some(&folder.to_string_lossy())).unwrap();
            s.add_message(id, "user", "text", "Make the header stay put.").unwrap();
            id
        };
        let (view, vcx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        vcx.simulate_resize(size(px(1400.), px(900.)));
        view.update(vcx, |v, cx| {
            v.context = Some(ContextUse { used: 24_000, window: 200_000 });
            cx.notify();
        });
        settle(vcx);
        let bar = b(vcx, "side-list-context-bar");
        match (compacts, at(vcx, "side-list-context-tick")) {
            (true, Some(tick)) => assert!((tick.center().x - bar.center().x).abs() < px(1.5), "{agent}: the mark half way along: {tick:?} on {bar:?}"),
            (true, None) => panic!("{agent}: control: a CLI that compacts has its mark"),
            (false, tick) => assert!(tick.is_none(), "{agent}: no mark where it compacts is unknown"),
        }
    }
}

/// Hovers `sel` and waits out the tooltip's delay.
fn hover_long(vcx: &mut VisualTestContext, sel: &str) {
    let at_ = b(vcx, sel);
    vcx.simulate_mouse_move(at_.center(), None, Modifiers::none());
    walk(vcx);
    vcx.executor().advance_clock(nova_kit::motion::overlay::TOOLTIP_DELAY + std::time::Duration::from_millis(50));
    settle(vcx);
}

/// At rest Context reads its bar and share, no token count. The pointer on its word lifts the card but shows no count;
/// on its bar it shows the tokens used of the whole window ("124k of 200k tokens"), the bar where it stood; away, they
/// go again.
#[gpui::test]
fn the_tokens_show_only_on_hover_of_contexts_bar(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let fill = view.read_with(vcx, |v, cx| super::obs::run(v, cx).context).expect("the sample thread's context");
    assert_eq!(super::side_list::tokens(fill), format!("{} tokens", fill.totals()), "the tokens used of the whole window");
    let tip = format!("tooltip-{}", super::side_list::tokens(fill));
    assert!(at(vcx, &tip).is_none(), "at rest no token numbers");
    let (row, bar) = (b(vcx, "side-list-context"), b(vcx, "side-list-context-bar"));
    vcx.simulate_mouse_move(gpui::point(row.left() + px(super::side_list::GLYPH), row.center().y), None, Modifiers::none());
    walk(vcx);
    vcx.executor().advance_clock(nova_kit::motion::overlay::TOOLTIP_DELAY + std::time::Duration::from_millis(50));
    settle(vcx);
    assert!(lifted() && at(vcx, &tip).is_none(), "the pointer on Context's word lifts the card, no count");
    hover_long(vcx, "side-list-context-bar");
    assert!(at(vcx, &tip).is_some(), "the pointer on the bar shows its tokens");
    assert_eq!(b(vcx, "side-list-context-bar"), bar, "the bar stays where it stood");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, &tip).is_none(), "away, the tokens go");
}

/// The words every label drew in one frame.
fn drawn_words(vcx: &mut VisualTestContext) -> Vec<String> {
    vcx.run_until_parked();
    vcx.update(|w, cx| {
        w.refresh();
        let ((), words) = nova_kit::typeface::words_in(|| w.draw(cx).clear(cx));
        words.into_iter().map(|s| s.to_string()).collect()
    })
}

/// Whether any word drawn holds `f`'s token count, short ("122k") or whole ("122,000").
fn counts(words: &[String], f: super::obs::Fill) -> Vec<String> {
    let marks = [nova_kit::controls::composer::tokens(f.used), nova_kit::controls::composer::grouped(f.used as usize)];
    words.iter().filter(|w| marks.iter().any(|m| w.contains(m.as_str()))).cloned().collect()
}

/// No token count is drawn anywhere until a Context bar is hovered: not at rest, not in the column (minimised or
/// narrow), not in the open card, not in a Pilot's Details. The pointer on the side panel's Context bar or on the
/// card's draws it. Control: every frame read drew words, Context among them where it is a row.
#[gpui::test]
fn no_token_count_is_drawn_anywhere_until_the_bar_is_hovered(cx: &mut TestAppContext) {
    for id in ["ob-card", "ob-side", "ob-rail", "ob-narrow"] {
        let vcx = scene(cx, id);
        let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
        let fill = view.read_with(vcx, |v, cx| super::obs::run(v, cx).context).expect("the sample thread's context");
        let words = drawn_words(vcx);
        assert!(words.len() > 10, "{id}: control: the frame drew its words");
        assert_eq!(counts(&words, fill), Vec::<String>::new(), "{id}: no token count before a bar is hovered");
        let bar = match id {
            "ob-side" => "side-list-context-bar",
            "ob-card" => "obs-context-bar",
            _ => continue,
        };
        assert!(words.iter().any(|w| w == "Context"), "{id}: control: Context is drawn");
        hover_long(vcx, bar);
        assert!(!counts(&drawn_words(vcx), fill).is_empty(), "{id}: the pointer on the bar draws the count");
    }
    init(cx);
    let (view, vcx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    view.update(vcx, |v, cx| {
        v.toggle_details(cx);
        v.demo_event(serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": 124_000, "context_window": 200_000 }), cx);
    });
    settle(vcx);
    let fill = view.read_with(vcx, |v, cx| v.fill(cx)).expect("the Pilot's context");
    assert!(at(vcx, "details-context").is_some(), "control: Details reads the context");
    assert_eq!(counts(&drawn_words(vcx), fill), Vec::<String>::new(), "Details: no token count before the bar is hovered");
}

/// At rest the panel floats: no border, no card fill, no shadow, in either theme. A pointer over it brings the border
/// and the card's fill, still no shadow, as the run card has none. The same for the column of icons, where the keyboard
/// brings them too, the column itself staying bare. Each surface is read on its own (the column's strip and its card
/// were one record, the card's overwriting the strip's).
///
/// Contract change: the hover once brought the popover's shadow too. It drew at 0.6% (its alpha applied twice), so
/// the look the person accepted had none; at its real 8% the chat's own ground, painted after it, cut its tail into a
/// box at the chat's edge and under the top bar.
#[gpui::test]
fn at_rest_the_panel_floats_and_hover_brings_the_card(cx: &mut TestAppContext) {
    use nova_kit::theme::Mode;
    let vcx = scene(cx, "ob-side");
    let away = gpui::point(px(300.), px(400.));
    for mode in [Mode::Light, Mode::Dark] {
        vcx.update(|_, cx| nova_kit::theme::set_mode(mode, cx));
        walk(vcx);
        assert_eq!(ground("card"), Some(BARE), "{mode:?}: at rest no border, no card, no shadow");
        let row = b(vcx, "side-list-changes");
        vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
        walk(vcx);
        let (line, fill, shadow) = ground("card").expect("the card");
        assert!(line > 0.05 && fill > 0.99 && !shadow, "{mode:?}: the hover brings the card, no shadow: {line} {fill} {shadow}");
        press(vcx, "hdr-side");
        vcx.simulate_mouse_move(away, None, Modifiers::none());
        walk(vcx);
        assert_eq!((ground("rail"), ground("card")), (Some(BARE), None), "{mode:?}: the column at rest: bare, and no card");
        let icon = b(vcx, "side-rail-changes");
        vcx.simulate_mouse_move(icon.center(), None, Modifiers::none());
        walk(vcx);
        let (line, fill, shadow) = ground("card").expect("the column's card");
        assert!(line > 0.05 && fill > 0.99 && !shadow && lifted(), "{mode:?}: the hover brings the column's card, no shadow: {line} {fill} {shadow}");
        assert_eq!(ground("rail"), Some(BARE), "{mode:?}: the column under it stays bare");
        press(vcx, "hdr-side");
        vcx.simulate_mouse_move(away, None, Modifiers::none());
        walk(vcx);
    }
}

/// The keyboard reaches the column of icons: once an icon holds the focus the panel's card stands over the column, its
/// section's row lit.
#[gpui::test]
fn keyboard_focus_in_the_column_brings_its_card(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    let mut reached = None;
    for _ in 0..80 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        if let Some(sel) = ICONS.iter().find(|s| at(vcx, &format!("{s}-focus-ring")).is_some()) {
            reached = Some(*sel);
            break;
        }
    }
    let sel = reached.expect("Tab reaches an icon of the column");
    assert!(lifted() && ground("card").is_some_and(|g| g.0 > 0.05) && at(vcx, "side-list").is_some(), "focus in the column brings the panel's card");
    let row = match sel.trim_start_matches("side-rail-") {
        "scripts" => "script-0",
        "usage" => "usage-0",
        k => k,
    };
    assert!(lit(row), "the focused section's row is lit: {sel}");
}

/// Hovering the column opens the panel's own card beside it, to its left and touching it, so the pointer never falls
/// through a gap on its way over: the rows in their groups, More last, the row of the icon under the pointer lit. The
/// card covers none of the icons, which stay bare (the column never lifts into a card of its own), and nothing of the
/// thread moves; away, the card goes and the column stands. Contract change (the card's right edge was the column's, so
/// it stood over the icons and put its own rows under the pointer): the icons stay in sight and stay what a press
/// reaches.
#[gpui::test]
fn hovering_the_column_opens_the_panels_card_beside_it_covering_no_icon(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    let boxed_sel = format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD);
    let (column, boxed) = (b(vcx, "side-rail"), b(vcx, &boxed_sel));
    let icons: Vec<Bounds<Pixels>> = ICONS.iter().map(|s| b(vcx, s)).collect();
    assert!(at(vcx, "side-list").is_none(), "control: at rest no card");
    let icon = b(vcx, "side-rail-changes");
    vcx.simulate_mouse_move(icon.center(), None, Modifiers::none());
    walk(vcx);
    let card = at(vcx, "side-list").expect("the hover opens the panel's card");
    assert!(lifted(), "the card is lifted");
    for k in ["environment", "changes", "context", "usage-0", "more"] {
        let r = b(vcx, &format!("side-list-{k}"));
        assert!(card.contains(&r.center()), "{k} is in the card: {r:?} in {card:?}");
    }
    assert!(lit("changes"), "the row of the icon under the pointer is lit");
    assert!(!lit("context"), "control: another row is not");
    assert!((card.right() - column.left()).abs() < px(0.5), "the card stands beside the column, touching it: {card:?} {column:?}");
    assert!((card.top() - column.top()).abs() < px(0.5), "level with it: {card:?} {column:?}");
    for (s, i) in ICONS.iter().zip(&icons) {
        assert!(!card.intersects(i), "{s} stays in sight, the card beside it: {i:?} {card:?}");
    }
    assert!(at(vcx, "side-rail-more").is_none(), "the column never lifts into a card of its own");
    assert_eq!((b(vcx, "side-rail"), b(vcx, &boxed_sel)), (column, boxed), "nothing moved: the icons and the chat box");
    assert_eq!(ground("rail"), Some(BARE), "the icons stay bare");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "side-list").is_none() && at(vcx, "side-rail").is_some(), "away, the card goes and the column stands");
}

/// At the smallest window the column's card still stands beside the column, over the chat and never over an icon.
#[gpui::test]
fn at_the_smallest_window_the_columns_card_covers_the_chat_never_an_icon(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-min-hover");
    let (card, column) = (b(vcx, "side-list"), b(vcx, "side-rail"));
    assert!(lifted() && lit("changes"), "control: the card is held open on Changes");
    assert!((card.right() - column.left()).abs() < px(0.5), "beside the column, touching it: {card:?} {column:?}");
    let drawn: Vec<(&str, Bounds<Pixels>)> = ICONS.iter().filter_map(|s| at(vcx, s).map(|i| (*s, i))).collect();
    assert!(drawn.len() >= 3, "control: the column's icons stand: {drawn:?}");
    for (s, i) in drawn {
        assert!(!card.intersects(&i), "{s} stays in sight: {i:?} {card:?}");
    }
}

/// The column's card open beside it, each icon takes its own press, as its row does in the full panel: Context opens
/// the run card, a sub-thread its thread (the sample's have none of their own, so the run card), Changes the Changes
/// panel. The card stood over the icons, and a press on an icon reached the row under it.
#[gpui::test]
fn with_the_columns_card_open_each_icon_takes_its_own_press(cx: &mut TestAppContext) {
    use crate::pages::surfaces::panels::Panel;
    let vcx = scene(cx, "ob-narrow");
    let away = gpui::point(px(300.), px(400.));
    for icon in ["side-rail-context", "side-rail-subthreads", "side-rail-changes"] {
        let spot = b(vcx, icon).center();
        vcx.simulate_mouse_move(spot, None, Modifiers::none());
        walk(vcx);
        assert!(lifted() && at(vcx, "side-list").is_some(), "{icon}: control: the column's card is open");
        assert!(at(vcx, "obs-card").is_none() && shows(vcx) != Some(Panel::Changes), "{icon}: control: nothing open yet");
        vcx.simulate_click(spot, Modifiers::none());
        walk(vcx);
        if icon == "side-rail-changes" {
            assert_eq!(shows(vcx), Some(Panel::Changes), "{icon}: the Changes panel opens");
        } else {
            assert!(at(vcx, "obs-card").is_some() && shows(vcx) != Some(Panel::Changes), "{icon}: the run card opens");
            let shut = b(vcx, "obs-minimize");
            vcx.simulate_click(shut.center(), Modifiers::none());
            vcx.simulate_mouse_move(away, None, Modifiers::none());
            walk(vcx);
            assert!(at(vcx, "obs-card").is_none(), "{icon}: control: the run card is put away");
        }
    }
}

/// The column is one set of tab stops: Tab walks its icons, one stop each in their order, and the card they open holds
/// none (its rows were stops too, under the card: 24 for one panel, 10 of them hidden). Enter on an icon opens its
/// section, as its press does.
#[gpui::test]
fn the_column_is_one_set_of_tab_stops(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let entries = view.read_with(vcx, super::side_list::entries);
    let icons: Vec<String> = entries.iter().filter_map(|e| e.column.as_ref()).map(|k| format!("side-rail-{k}")).collect();
    let rows: Vec<String> = entries.iter().map(|e| format!("side-list-{}", e.key)).chain(["side-list-more".to_string()]).collect();
    let mut stops: Vec<String> = Vec::new();
    let mut first = None;
    for _ in 0..200 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        let now = vcx.update(|w, cx| w.focused(cx));
        if first.is_none() {
            first = now.clone();
        } else if now.is_some() && now == first {
            break;
        }
        stops.extend(icons.iter().chain(&rows).filter(|s| at(vcx, &format!("{s}-focus-ring")).is_some()).cloned());
    }
    assert!(first.is_some(), "control: Tab reaches the window's controls");
    assert_eq!(stops, icons, "once round the window, the panel's stops are its icons, each once, in order");
    let mut reached = false;
    for _ in 0..200 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        if at(vcx, "side-rail-context-focus-ring").is_some() {
            reached = true;
            break;
        }
    }
    assert!(reached, "control: Tab reaches Context's icon");
    vcx.simulate_keystrokes("enter");
    walk(vcx);
    assert!(at(vcx, "obs-card").is_some(), "Enter on Context's icon opens the run card");
}

/// The column's card goes down once the panel expands with the pointer on it: by the header's toggle (from the
/// keyboard, the pointer never moving) or a window wide enough for the rows, the pointer then away leaves the rows at
/// rest. The column's card kept its hover when it went, and the rows' card read it and stood lifted.
#[gpui::test]
fn the_columns_card_goes_down_once_the_panel_expands(cx: &mut TestAppContext) {
    let away = gpui::point(px(300.), px(400.));
    for how in ["toggle", "wider"] {
        let vcx = scene(cx, if how == "toggle" { "ob-side" } else { "ob-narrow" });
        if how == "toggle" {
            press(vcx, "hdr-side");
        }
        let icon = b(vcx, "side-rail-changes");
        vcx.simulate_mouse_move(icon.center(), None, Modifiers::none());
        walk(vcx);
        let row = b(vcx, "side-list-environment");
        vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
        walk(vcx);
        assert!(lifted() && at(vcx, "side-rail").is_some(), "{how}: control: the pointer on the column's card holds it");
        if how == "toggle" {
            let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
            view.update(vcx, |v, cx| {
                super::obs::toggle_collapsed(v);
                cx.notify();
            });
        } else {
            vcx.simulate_resize(size(px(1404.), px(864.)));
        }
        walk(vcx);
        assert!(at(vcx, "side-rail").is_none() && at(vcx, "side-list-context").is_some(), "{how}: control: the rows stand");
        vcx.simulate_mouse_move(away, None, Modifiers::none());
        walk(vcx);
        assert_eq!(lift(), (0.0, Vec::new()), "{how}: the pointer away, the rows are at rest");
        vcx.update(|w, _| w.remove_window());
        cx.run_until_parked();
    }
}

/// The column's card goes down after Context's run card opens from it and is put away: the pointer on the card's
/// Context, its press opens the run card (the card goes under it), the run card's minimise puts it away, and with the
/// pointer then away the column stands bare. It held before too: GPUI checks a hover again where it paints, and the run
/// card stands where the card stood, so the card's hover ended under it; it guards the clearing the expand case needs.
#[gpui::test]
fn the_columns_card_goes_down_after_the_run_card_opens_and_is_put_away(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-narrow");
    let icon = b(vcx, "side-rail-changes");
    vcx.simulate_mouse_move(icon.center(), None, Modifiers::none());
    walk(vcx);
    let row = b(vcx, "side-list-context");
    vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
    walk(vcx);
    assert!(lifted() && lit("context"), "control: the pointer on the card's Context");
    vcx.simulate_click(row.center(), Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_some() && at(vcx, "side-list").is_none(), "control: the run card opens and the card goes");
    let shut = b(vcx, "obs-minimize");
    vcx.simulate_click(shut.center(), Modifiers::none());
    walk(vcx);
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(at(vcx, "obs-card").is_none(), "control: the run card is put away");
    assert!(at(vcx, "side-list").is_none() && lift() == (0.0, Vec::new()), "the column stands bare, its card down");
}

/// The ink the column last drew its icon `key` in.
fn ink_in(key: &str) -> gpui::Hsla {
    super::side_list::inks().into_iter().find(|(k, _)| k.as_ref() == key).map(|(_, ink)| ink).unwrap_or_else(|| panic!("{key}: the column drew its icon"))
}

fn same_ink(a: gpui::Hsla, b: gpui::Hsla) -> bool {
    (a.h - b.h).abs() < 0.01 && (a.s - b.s).abs() < 0.01 && (a.l - b.l).abs() < 0.01 && (a.a - b.a).abs() < 0.01
}

/// The column keeps the colour its rows carry: the pull request's icon in its state's ink, and the plan's usage icon in
/// the meter's warning ink once a window runs low (its bar is not in the column; its warning is). Control: a quiet
/// section's icon keeps the plain ink.
#[gpui::test]
fn the_column_keeps_the_colour_its_rows_carry(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side-full");
    press(vcx, "hdr-side");
    let t = vcx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).clone());
    let (usage, pr, changes) = (ink_in("usage"), ink_in("pr"), ink_in("changes"));
    assert!(same_ink(usage, t.warn), "usage run out: the warning ink: {usage:?}");
    assert!(same_ink(pr, t.ok), "the open pull request's ink: {pr:?}");
    assert!(!same_ink(changes, t.warn) && !same_ink(changes, t.ok), "control: a quiet section keeps the plain ink: {changes:?}");
}

/// Interacting with the panel keeps its card: More's menu of panels, opened from it, holds the card while it is open,
/// though the pointer has left the rows; shut, the card settles.
#[gpui::test]
fn the_card_stays_while_a_menu_it_opened_is_open(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    walk(vcx);
    press(vcx, "side-list-more");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx)), "control: More opens the menu of panels");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    assert!(lifted(), "the menu it opened holds the card");
    vcx.update(nova_kit::overlays::close);
    walk(vcx);
    assert!(!vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx)), "control: the menu is shut");
    assert_eq!(lift(), (0.0, Vec::new()), "shut, the card settles");
}

fn chip(name: &str, kind: &str, open: &str) -> DocChip {
    DocChip { glyph: "file-text", name: name.to_string().into(), kind: kind.to_string().into(), card: None, open: open.to_string().into(), sections: Vec::new() }
}

fn reply(products: Vec<DocChip>) -> Item {
    let mut m = data::items_products().into_iter().find(|i| matches!(i, Item::Message { .. })).expect("a sample message");
    if let Item::Message { products: p, .. } = &mut m {
        *p = products;
    }
    m
}

/// The files the run made are listed newest first, each once, at most four.
#[test]
fn the_files_the_run_made_list_newest_first_once_each() {
    let items = vec![
        reply(vec![chip("brief.md", "Doc", "file/brief.md"), chip("plan.pdf", "PDF", "file/plan.pdf")]),
        reply(vec![chip("brief.md", "Doc", "file/brief.md")]),
        reply(vec![chip("a.csv", "CSV", "file/a.csv"), chip("b.csv", "CSV", "file/b.csv"), chip("c.csv", "CSV", "file/c.csv")]),
    ];
    let names: Vec<String> = super::side_list::made(&items).into_iter().map(|c| c.name.to_string()).collect();
    assert_eq!(names, ["c.csv", "b.csv", "a.csv", "brief.md"], "newest first, each once, four at most");
}

/// Each half of [`Page`]: a thread's view, its own panel at its right.
const HALF: f32 = 1400.;

/// Two threads side by side in one window (a thread and a sub-thread beside it), each in its own view with its own
/// panel, under a bar of their header toggles as a page's header draws them; Tab moves the focus, as on Nova's root.
struct Page(Entity<ThreadView>, Option<Entity<ThreadView>>, gpui::FocusHandle);

impl gpui::Render for Page {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let views: Vec<Entity<ThreadView>> = std::iter::once(self.0.clone()).chain(self.1.clone()).collect();
        let toggles: Vec<gpui::Stateful<gpui::Div>> = views.iter().enumerate().filter_map(|(i, v)| super::side_toggle(v, cx).map(|t| div().id(("page-toggle", i)).child(t))).collect();
        let halves = views.into_iter().map(|v| div().w(px(HALF)).h_full().relative().child(v));
        div()
            .id("page")
            .track_focus(&self.2)
            .on_key_down(|ev, w, cx| {
                if nova_kit::controls::focus::tab_keys(ev, w, cx) {
                    cx.stop_propagation();
                }
            })
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex().children(toggles))
            .child(div().flex_1().flex().children(halves))
    }
}

/// `views` side by side in a window of their own, its root holding the keyboard.
fn page_of(cx: &mut TestAppContext, views: impl FnOnce(&mut gpui::App) -> (Entity<ThreadView>, Option<Entity<ThreadView>>) + 'static) -> (Entity<Page>, &mut VisualTestContext) {
    let (page, vcx) = cx.add_window_view(move |_, cx| {
        let (a, b) = views(cx);
        Page(a, b, cx.focus_handle())
    });
    vcx.update(|w, cx| page.read(cx).2.clone().focus(w, cx));
    (page, vcx)
}

/// A coding thread's view of the sample, under `key`.
fn sample_view(key: &str, cx: &mut gpui::App) -> Entity<ThreadView> {
    let mut model = data::source(cx).thread(crate::pages::surfaces::SAMPLE_THREAD);
    model.key = key.to_string().into();
    let view = cx.new(|cx| ThreadView::new(model, cx));
    view.update(cx, |v, _| v.coding = true);
    view
}

/// The side panel's scene staged, then two coding threads of its sample side by side, the second `beside` the first
/// (or held back, to swap in later).
fn pair(cx: &mut TestAppContext, beside: bool) -> (&mut VisualTestContext, Entity<Page>, Entity<ThreadView>, Entity<ThreadView>) {
    init(cx);
    let s = crate::registry::find("ob-side").expect("the side panel's scene");
    let _ = (s.route)();
    let (page, vcx) = page_of(cx, move |cx| {
        let (a, b) = (sample_view("side-a", cx), sample_view("side-b", cx));
        (a, beside.then_some(b))
    });
    vcx.simulate_resize(size(px(2. * HALF), px(864.)));
    settle(vcx);
    let (a, b) = page.read_with(vcx, |p, _| (p.0.clone(), p.1.clone()));
    let b = b.unwrap_or_else(|| vcx.update(|_, cx| sample_view("side-b", cx)));
    (vcx, page, a, b)
}

fn drawn_in(view: &Entity<ThreadView>) -> super::side_list::Drawn {
    super::side_list::drawn_in(view.entity_id()).unwrap_or_else(|| panic!("the panel of {:?} is drawn", view.entity_id()))
}

/// Settled: not lifted, nothing lit.
fn settled(d: &super::side_list::Drawn) -> bool {
    d.lift < 0.001 && d.lit.is_empty()
}

/// Two panels side by side (a thread and a sub-thread beside it) keep their own hover and focus: the pointer or the
/// keyboard on one's Changes lifts that panel and lights that row, and the other stays at rest. Each thread draws in
/// its own view, and GPUI keeps every element id and kept state under its view's id, so `side-list-changes` in one is
/// not the other's.
#[gpui::test]
fn two_panels_side_by_side_light_and_lift_on_their_own(cx: &mut TestAppContext) {
    let (vcx, _page, a, z) = pair(cx, true);
    let right = b(vcx, "side-list-changes");
    let left = Bounds::new(gpui::point(right.origin.x - px(HALF), right.origin.y), right.size);
    for (on, off, spot, what) in [(&a, &z, left, "the left"), (&z, &a, right, "the right")] {
        vcx.simulate_mouse_move(spot.center(), None, Modifiers::none());
        walk(vcx);
        let (d_on, d_off) = (drawn_in(on), drawn_in(off));
        assert!(d_on.lift > 0.999 && d_on.lit == ["changes"], "{what}: its card, Changes lit: {d_on:?}");
        assert!(settled(&d_off), "{what}: the other panel stays at rest: {d_off:?}");
    }
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    let mut seen = Vec::new();
    for _ in 0..200 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        let (da, db) = (drawn_in(&a), drawn_in(&z));
        assert!(settled(&da) || settled(&db), "the keyboard is in one panel at a time: {da:?} {db:?}");
        let held = if !settled(&da) { "left" } else if !settled(&db) { "right" } else { continue };
        if seen.last() != Some(&held) {
            seen.push(held);
        }
        if seen.len() == 2 {
            break;
        }
    }
    assert_eq!(seen, ["left", "right"], "Tab lifts the left panel, then the right, one at a time");
}

/// A row focused in one thread leaves the next thread's panel at rest: the keyboard on the left thread's row, the page
/// switches to the other thread, whose card is down with nothing of it focused.
#[gpui::test]
fn a_row_focused_in_one_thread_leaves_the_next_threads_panel_at_rest(cx: &mut TestAppContext) {
    let (vcx, page, a, b) = pair(cx, false);
    let mut reached = false;
    for _ in 0..200 {
        vcx.simulate_keystrokes("tab");
        walk(vcx);
        if drawn_in(&a).lift > 0.999 {
            reached = true;
            break;
        }
    }
    assert!(reached, "control: Tab reaches the first thread's rows");
    let keys: Vec<String> = b.read_with(vcx, super::side_list::entries).iter().map(|e| e.key.to_string()).collect();
    page.update(vcx, |p, cx| {
        p.0 = b.clone();
        cx.notify();
    });
    walk(vcx);
    let d = drawn_in(&b);
    assert!(settled(&d), "the next thread's card is down: {d:?}");
    for k in &keys {
        assert!(at(vcx, &format!("side-list-{k}-focus-ring")).is_none(), "nothing of its panel is focused: {k}");
    }
}

/// More's menu holds the card it was opened from alone: with the menu open from the thread's panel, a sub-thread
/// opening beside it keeps its own panel at rest. Which panel opened the menu was one flag for the whole app, so every
/// panel drawn while it stood open lifted.
#[gpui::test]
fn mores_menu_holds_only_the_card_it_was_opened_from(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let main = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let changes = b(vcx, "side-list-changes");
    vcx.simulate_mouse_move(changes.center(), None, Modifiers::none());
    walk(vcx);
    press(vcx, "side-list-more");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx)), "control: More opens the menu of panels");
    vcx.simulate_mouse_move(gpui::point(px(300.), px(400.)), None, Modifiers::none());
    walk(vcx);
    let child = vcx.update(|_, cx| sample_view("side-sub", cx));
    main.update(vcx, |v, cx| {
        let host = cx.entity();
        let p = v.model.items.iter().position(|i| matches!(i, Item::Message { .. } | Item::PilotLine { .. })).unwrap_or(0);
        v.reply_panel = Some(super::thread_panel::Panel::new(p, child.clone(), &host, cx));
        cx.notify();
    });
    walk(vcx);
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx)), "control: the menu is still open");
    assert!(drawn_in(&main).lift > 0.999, "the menu holds the card it was opened from");
    let d = drawn_in(&child);
    assert!(settled(&d), "the sub-thread's panel beside it stays at rest: {d:?}");
}

/// An unchanged side panel reads the store when it first draws, not every frame: two stored coding threads side by side
/// (a thread and a sub-thread beside it, each with its context, under their header toggles) draw frame after frame
/// with no read after the first. Each frame read each thread's computer twice (the header's toggle built every row to
/// ask whether there was one), and the two threads took turns over one remembered plan and one compaction point.
#[gpui::test]
fn an_unchanged_side_panel_reads_the_store_only_when_it_first_draws(cx: &mut TestAppContext) {
    use nova_kit::controls::composer::ContextUse;
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("side-reads"), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new("side-reads");
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let ids: Vec<i64> = ["Fix the header", "Check the footer"]
        .iter()
        .map(|title| {
            let s = api.store.lock().unwrap();
            let id = s.create_thread_as(title, "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
            s.add_message(id, "user", "text", "Make the header stay put.").unwrap();
            id
        })
        .collect();
    let (page, vcx) = page_of(cx, move |cx| {
        let mut views = ids.iter().map(|id| cx.new(|cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(*id)), cx)));
        let a = views.next().unwrap();
        (a, views.next())
    });
    vcx.simulate_resize(size(px(2. * HALF), px(900.)));
    let views = page.read_with(vcx, |p, _| std::iter::once(p.0.clone()).chain(p.1.clone()).collect::<Vec<_>>());
    for v in &views {
        v.update(vcx, |v, cx| {
            v.context = Some(ContextUse { used: 24_000, window: 200_000 });
            cx.notify();
        });
    }
    settle(vcx);
    for v in &views {
        let d = drawn_in(v);
        assert!(d.grounds.iter().any(|(n, _)| *n == "card"), "control: each thread's panel is drawn: {d:?}");
    }
    let first = super::obs::reads();
    assert!(first > 0, "control: the first draw read the store");
    for _ in 0..6 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    assert_eq!(super::obs::reads(), first, "six frames of the unchanged panels: no read after the first");
}

/// A script's row promises what its press does. Nova knows no project's scripts yet (a real thread's run has none;
/// they stand in the samples alone), so the press opens the run card where they read whole, and the tip says that,
/// never "Run".
#[gpui::test]
fn a_scripts_row_says_its_press_opens_the_run_card(cx: &mut TestAppContext) {
    use super::side_list::Act;
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let (entries, run, real) = view.read_with(vcx, |v, cx| (super::side_list::entries(v, cx), super::obs::run(v, cx), super::obs::real(v, cx)));
    assert!(real.scripts.is_empty(), "a real thread's run knows no scripts yet");
    assert_eq!(run.scripts.len(), 2, "control: the sample's two scripts");
    for (i, s) in run.scripts.iter().enumerate() {
        let e = entries.iter().find(|e| e.key.as_ref() == format!("script-{i}")).expect("the script's row");
        let tip = e.tip.clone().unwrap_or_default();
        assert_eq!(e.act, Act::Card, "{tip}: the press opens the run card");
        assert!(!tip.starts_with("Run") && tip.contains(s.command.as_ref()) && tip.contains("run card"), "the tip names the command and where the press goes: {tip}");
    }
    press(vcx, "side-list-script-0");
    assert!(at(vcx, "obs-card").is_some(), "the press opens the run card");
}

/// A stored sub-thread's row is keyed by its session's index, which a sub-thread ending never moves: when the first one
/// ends just before a press, the second keeps its key (and so its own hover and its own press), and the press opens
/// that thread beside the chat. Keyed by place, the second took the first's key and its hover.
#[gpui::test]
fn a_stored_sub_threads_row_keeps_its_key_and_opens_its_thread(cx: &mut TestAppContext) {
    use super::side_list::Act;
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let mut run = view.read_with(vcx, super::obs::run);
    let live: Vec<usize> = run.children.iter().enumerate().filter(|(_, c)| super::obs::current(c)).map(|(i, _)| i).collect();
    assert_eq!(live.len(), 2, "control: two sub-threads at work");
    run.children[live[0]].ix = Some(4);
    run.children[live[1]].ix = Some(7);
    let subs = |run: &super::obs::Run, vcx: &mut VisualTestContext| -> Vec<(String, Act)> {
        view.read_with(vcx, |v, cx| super::side_list::coding_rows(v, run, cx)).into_iter().filter(|e| e.key.starts_with("subthread-") && e.key.as_ref() != "subthreads-more").map(|e| (e.key.to_string(), e.act)).collect()
    };
    assert_eq!(subs(&run, vcx), [("subthread-4".to_string(), Act::Open(4)), ("subthread-7".to_string(), Act::Open(7))], "each opens its own thread, keyed by its session");
    run.children[live[0]].status = Some(nova_shell::SessionStatus::Merged);
    assert_eq!(subs(&run, vcx), [("subthread-7".to_string(), Act::Open(7))], "the first ended: the second keeps its key and its press");
}

/// A meter says how full only when it can: at 0 and at 100 it reads its share and fills its bar to it, but a Context
/// with no window, or a plan window whose share is not a number or below zero, reads no figure and fills nothing, and
/// never wins the column's Usage ring over a real share. Before, they read "NaN%" and "-0%", Context's bar divided by a
/// window of 0, and a NaN won the ring. A plan window past its limit keeps saying so: "150%" over a full bar.
#[gpui::test]
fn a_meter_that_cannot_say_how_full_reads_nothing_and_fills_nothing(cx: &mut TestAppContext) {
    use super::obs::Fill;
    use super::side_list::{Act, Entry, Meter};
    let vcx = scene(cx, "ob-side");
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let base = view.read_with(vcx, super::obs::run).windows.first().cloned().expect("control: a plan window");
    let context = |used: u64, window: u64| Meter::Context(Fill { used, window, compact_at: None });
    let usage = |pct: f64| {
        let mut w = base.clone();
        w.used_pct = pct;
        Meter::Usage(w)
    };
    for (m, want, what) in [
        (context(0, 200_000), Some("0%"), "Context empty"),
        (context(200_000, 200_000), Some("100%"), "Context full"),
        (context(5_000, 0), None, "Context with no window"),
        (usage(0.), Some("0%"), "a window unused"),
        (usage(100.), Some("100%"), "a window used up"),
        (usage(150.), Some("150%"), "a window past its limit keeps its figure"),
        (usage(f64::NAN), None, "a window whose share is not a number"),
        (usage(-0.2), None, "a window below zero"),
    ] {
        assert_eq!(m.share().as_deref(), want, "{what}");
    }
    for (used, window, want) in [(0, 200_000, 0.), (200_000, 200_000, 1.), (5_000, 0, 0.)] {
        assert_eq!(Fill { used, window, compact_at: None }.bar(), want, "Context's bar at {used} of {window}");
    }
    let row = |key: &str, column: Option<&str>, meter: Meter| Entry { key: key.to_string().into(), words: key.to_string().into(), glyph: "bar-chart", tint: None, figure: None, meter: Some(meter), tip: None, column: column.map(|c| c.to_string().into()), group: (2, 0), act: Act::Card };
    let rows = [row("usage-0", Some("usage"), usage(f64::NAN)), row("usage-1", None, usage(80.)), row("context", Some("context"), context(5_000, 0))];
    let past = [row("usage-0", Some("usage"), usage(150.))];
    let t = vcx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).clone());
    let ring = |e: &Entry| super::side_list::meter_ring(e, &rows, &t).map(|(share, _)| share);
    assert_eq!(ring(&rows[0]), Some(0.8), "the Usage ring is the real 80%, not the NaN");
    assert_eq!(ring(&rows[2]), Some(0.), "Context with no window: an empty ring");
    assert_eq!(super::side_list::meter_ring(&past[0], &past, &t).map(|(share, _)| share), Some(1.), "a window past its limit: a full ring");
}

/// More's menu hangs from the More it was opened from. Two panels lifted at once (a thread and a coding sub-thread
/// beside it) each draw their More, and each press opens the menu under its own, right edges together. One anchor for
/// every panel kept the More drawn last, so the other panel's More opened its menu at the wrong place.
#[gpui::test]
fn each_panels_more_hangs_the_menu_from_itself(cx: &mut TestAppContext) {
    let vcx = scene(cx, "ob-side");
    let main = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    let child = vcx.update(|_, cx| sample_view("side-sub", cx));
    main.update(vcx, |v, cx| {
        let host = cx.entity();
        let p = v.model.items.iter().position(|i| matches!(i, Item::Message { .. } | Item::PilotLine { .. })).unwrap_or(0);
        v.reply_panel = Some(super::thread_panel::Panel::new(p, child.clone(), &host, cx));
        cx.notify();
    });
    super::side_list::hold(Some("changes"));
    walk(vcx);
    let mores: Vec<Bounds<Pixels>> = vcx.debug_selectors().into_iter().filter(|(n, _)| n == "side-list-more").map(|(_, b)| b).collect();
    assert_eq!(mores.len(), 2, "control: both panels, lifted, draw their More: {mores:?}");
    for (i, more) in mores.into_iter().enumerate() {
        vcx.simulate_click(more.center(), Modifiers::none());
        walk(vcx);
        assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(crate::pages::surfaces::panels::MENU, cx)), "More {i} opens the menu of panels");
        let (menu, _) = vcx.update(|_, cx| nova_kit::overlays::placed(cx)).expect("the menu is placed");
        let at = vcx.update(|_, cx| nova_kit::overlays::to_layer(more, cx));
        assert!((menu.right() - at.right()).abs() < 1., "More {i}'s menu hangs from it, right edges together: menu {menu:?}, More {at:?}");
        vcx.update(nova_kit::overlays::close);
        walk(vcx);
    }
}

/// Stored threads under `titles`, each with a message, in a throwaway world tagged `tag` (kept while the folder lives).
fn stored(cx: &mut TestAppContext, tag: &str, titles: &[&str]) -> (Vec<i64>, nova_data::testing::TestDir) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new(tag);
    let folder = dir.path().join("demo");
    std::fs::create_dir_all(&folder).unwrap();
    let ids = titles
        .iter()
        .map(|title| {
            let s = api.store.lock().unwrap();
            let id = s.create_thread_as(title, "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
            s.add_message(id, "user", "text", "Make the header stay put.").unwrap();
            id
        })
        .collect();
    (ids, dir)
}

/// The view of stored thread `id`, drawn in no window.
fn stored_view(id: i64, cx: &mut gpui::App) -> Entity<ThreadView> {
    cx.new(|cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx))
}

/// A computer's new icon, picked in Settings, reaches its threads' panels at once, as it reaches the sidebar and the
/// header. The panel kept each thread's computer icon for a minute and heard only that a computer or a Pilot moved.
#[gpui::test]
fn a_computers_new_icon_reaches_its_threads_panel_at_once(cx: &mut TestAppContext) {
    let (ids, _dir) = stored(cx, "side-icon", &["Fix the header"]);
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, Chrome::Mac));
    vcx.run_until_parked();
    let view = vcx.update(|_, cx| stored_view(ids[0], cx));
    let before = view.read_with(vcx, |v, cx| super::obs::place_of(v, cx).icon);
    let other = if before == "server" { "tablet" } else { "server" };
    crate::computers::choose(&api, crate::computers::THIS, Some(other));
    vcx.run_until_parked();
    assert_eq!(crate::computers::of_thread(&api, ids[0]), other, "control: the thread's computer now wears {other}");
    assert_eq!(view.read_with(vcx, |v, cx| super::obs::place_of(v, cx).icon), other, "the panel wears it at once, not a minute later");
}

/// Moving a thread to another computer reads its computer again at once. The panel's row took the new name at once but
/// kept the old computer's icon for up to a minute.
#[gpui::test]
fn moving_a_thread_to_another_computer_reads_its_icon_again(cx: &mut TestAppContext) {
    let (ids, _dir) = stored(cx, "side-move", &["Fix the header"]);
    let view = cx.update(|cx| stored_view(ids[0], cx));
    view.update(cx, |v, _| v.run_on = Some(("k-pc".into(), "Desk PC".into())));
    let _ = view.read_with(cx, super::obs::place_of);
    let first = super::obs::reads();
    let _ = view.read_with(cx, super::obs::place_of);
    assert_eq!(super::obs::reads(), first, "control: an unchanged thread's computer is kept");
    view.update(cx, |v, cx| v.set_run_on(None, cx));
    assert_eq!(view.read_with(cx, |v, _| v.run_on.clone()), None, "control: the thread now runs here");
    let _ = view.read_with(cx, super::obs::place_of);
    assert_eq!(super::obs::reads(), first + 1, "the move reads the thread's computer again");
}

/// Meters drawn one under the next, each its own bar.
struct Meters(Vec<super::side_list::Meter>);

impl gpui::Render for Meters {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let ink = nova_kit::ActiveTheme::theme(&**cx).text2;
        let meters: Vec<_> = self.0.iter().enumerate().map(|(i, m)| super::side_list::meter(&format!("meter-{i}"), m, ink, cx)).collect();
        div().size_full().flex().flex_col().gap(nova_kit::u(nova_kit::units::sp_12)).p(nova_kit::u(nova_kit::units::sp_12)).children(meters)
    }
}

/// A meter's bar says nothing on hover while it cannot say how full it is: a plan window whose share is not a number or
/// below zero, and Context with no window, have no tooltip. They read "NaN% used", "-0% used" and "5k of 0 tokens". A
/// real share keeps its tip.
#[gpui::test]
fn a_meter_that_cannot_say_has_no_tip(cx: &mut TestAppContext) {
    use super::obs::Fill;
    use super::side_list::Meter;
    init(cx);
    let base = cx.update(|cx| {
        let v = sample_view("side-meters", cx);
        super::obs::run(v.read(cx), cx).windows.first().cloned().expect("control: a plan window")
    });
    let usage = |pct: f64| {
        let mut w = base.clone();
        w.used_pct = pct;
        Meter::Usage(w)
    };
    let meters = vec![usage(40.), usage(f64::NAN), usage(-0.2), Meter::Context(Fill { used: 5_000, window: 0, compact_at: None }), Meter::Context(Fill { used: 24_000, window: 200_000, compact_at: None })];
    let (_m, vcx) = cx.add_window_view(move |_, _| Meters(meters));
    vcx.simulate_resize(size(px(600.), px(600.)));
    settle(vcx);
    let tips = |vcx: &mut VisualTestContext| vcx.debug_selectors().into_iter().map(|(n, _)| n).filter(|n| n.starts_with("tooltip-")).collect::<Vec<_>>();
    for (i, says) in [(0, true), (1, false), (2, false), (3, false), (4, true)] {
        hover_long(vcx, &format!("meter-{i}-bar"));
        let shown = tips(vcx);
        assert_eq!(!shown.is_empty(), says, "meter {i}: a tip only where it can say: {shown:?}");
        vcx.simulate_mouse_move(gpui::point(px(2.), px(2.)), None, Modifiers::none());
        walk(vcx);
    }
}

/// The panel keeps records for a few threads however many the person opens: each thread's place, plan windows and
/// compaction point are kept for the threads drawn last, the one read longest ago let go. They grew by one for every
/// thread ever drawn.
#[gpui::test]
fn the_panel_keeps_records_for_a_few_threads_only(cx: &mut TestAppContext) {
    use nova_kit::controls::composer::ContextUse;
    let titles: Vec<String> = (0..super::obs::KEPT + 8).map(|i| format!("Thread {i}")).collect();
    let (ids, _dir) = stored(cx, "side-kept", &titles.iter().map(String::as_str).collect::<Vec<_>>());
    cx.update(|cx| {
        for (n, id) in ids.iter().enumerate() {
            let view = stored_view(*id, cx);
            view.update(cx, |v, _| v.context = Some(ContextUse { used: 24_000, window: 200_000 }));
            let _ = super::obs::real(view.read(cx), cx);
            if n == 3 {
                assert_eq!(super::obs::kept(), [4, 4, 4], "control: one place, one set of windows, one compaction point per thread drawn");
            }
        }
        let kept = super::obs::kept();
        assert!(kept.iter().all(|k| *k <= super::obs::KEPT), "{} threads drawn, at most {} kept: {kept:?}", ids.len(), super::obs::KEPT);
    });
}

/// An unchanged side panel reads its settings once: where it stands and whether it is minimised (a coding thread's and
/// a Pilot's chat's) were asked of the settings file, a lock and a string each, several times a frame, until the person
/// first changed one.
#[gpui::test]
fn an_unchanged_side_panel_reads_its_settings_once(cx: &mut TestAppContext) {
    init(cx);
    let (_page, vcx) = page_of(cx, |cx| {
        let pilot = sample_view("side-pilot", cx);
        pilot.update(cx, |v, _| v.coding = false);
        (sample_view("side-a", cx), Some(pilot))
    });
    vcx.simulate_resize(size(px(2. * HALF), px(900.)));
    settle(vcx);
    let first = super::obs::reads();
    assert!(first > 0, "control: the first frame read them");
    for _ in 0..6 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    assert_eq!(super::obs::reads(), first, "six frames of the unchanged panels: no read after the first");
}

/// The header's toggle asks a Pilot's chat whether its panel has rows without building them. It built the list of the
/// files its runs made, every frame, to see whether it was empty.
#[gpui::test]
fn the_toggle_asks_whether_there_are_rows_without_building_them(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| {
        let view = sample_view("side-pilot", cx);
        view.update(cx, |v, _| {
            v.coding = false;
            v.context = None;
            if let Some(Item::Message { products, .. }) = v.model.items.iter_mut().rev().find(|i| matches!(i, Item::Message { .. })) {
                products.push(chip("Launch plan", "Doc", "file/docs/launch-plan.md"));
            }
        });
        let v = view.read(cx);
        assert!(v.fill(cx).is_none() && !super::side_list::made(&v.model.items).is_empty(), "control: no context, and files its runs made");
        let built = super::side_list::built();
        assert!(super::side_list::has_rows(v, cx), "the panel has rows");
        assert_eq!(super::side_list::built(), built, "asked without building the list");
    });
}

/// The panel's recorders (each panel as drawn, the list of made files built, the reads) are the tests' alone: no build
/// of the app, debug or release, keeps them.
#[test]
fn the_panels_recorders_are_the_tests_alone() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat");
    for (file, statics) in [("side_list.rs", &["static NOW", "static DRAWN", "static BUILT"][..]), ("obs.rs", &["static READS"][..])] {
        let src = std::fs::read_to_string(dir.join(file)).unwrap();
        assert!(!src.contains("cfg(debug_assertions)"), "{file}: nothing is kept for a debug build");
        for s in statics {
            let at = src.find(s).unwrap_or_else(|| panic!("control: {file} holds {s}"));
            let block = src[..at].rfind("thread_local!").expect("in a thread_local block");
            assert!(src[..block].trim_end().ends_with("#[cfg(test)]"), "{file}: {s} is kept under cfg(test)");
        }
    }
}
