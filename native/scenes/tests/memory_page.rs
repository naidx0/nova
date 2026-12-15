//! Memory, the fourth view of Home's switch (beside Home, Docs and Usage),
//! driven through GPUI's test app against a throwaway back end (`boot_temp`) with a team workspace and its people:
//! Home's switch opens it and goes back; its two sides split the notes and the workspace's says who reads it and who
//! adds to it, from its people; a note says who added it; Forget has Undo; Move to the workspace asks first, naming
//! who will see it, and has Undo; back to Personal it goes straight. Round 2 (the settings are really
//! saved and used, not just drawn): a Pilot's Read and Write switches are kept
//! in the store and hold its turns and writes; a hovered or focused note offers pin, move and forget on its row; the
//! notes read as a graph; and the app opened again on the same folders shows every change it kept. Never the person's
//! own folders, never a real agent CLI. Then one page (Overview, Notes, Graph, Requests, and access set once):
//! the notes are the Notes part, the graph its own part, and the switches stand in the access sheet the Overview's
//! Access line opens.

use gpui::{px, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::members::Role;
use nova_data::sequence_core::memapi;
use nova_data::sequence_core::memlayers::Access;
use nova_data::sequence_core::teammates::{dm_thread_key, Draft};
use nova_data::sequence_core::workspaces::LinkKind;
use nova_data::Api;
use nova_scenes::pages::memory::{reach, show_part, when_word, will_see};
use nova_scenes::pages::settings::real::{self, NoteRow};
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use serde_json::json;
use std::sync::Arc;

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Frames so the last change is painted, past the kit's sheet motion, before its bounds are read.
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        nova_kit::motion::run_out();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

/// One frame, the motion clock where it is: a toast that has just come up is still up.
fn frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn drawn(cx: &mut VisualTestContext, sel: String) -> bool {
    cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some()
}

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    // The back end sends some events from its own runtime's threads: let the test scheduler hear them.
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// The team workspace Northwind: the person owns it, Priya is a member, Sam a guest (a viewer).
fn northwind(api: &Api) -> String {
    let ws = api.workspaces_create("Northwind".into(), real::ME.into()).unwrap().id;
    let s = api.store.lock().unwrap();
    let net = nova_data::sequence_core::members::Loopback::default();
    for (who, name, role) in [("priya", "Priya Shah", Role::Member), ("sam", "Sam Ito", Role::Viewer)] {
        let inv = s.workspace_invite(&net, &ws, real::ME, who, role).unwrap();
        s.accept_invite(&net, &inv.code, who, name, &[]).unwrap();
    }
    ws
}

/// A note `by` types in, on their own layer or, with `ws`, in that workspace; its uid.
fn seed(api: &Api, by: &str, ws: Option<&str>, text: &str) -> String {
    seed_from(api, by, ws, text, json!({ "kind": "manual" }))
}

/// A note `by` writes from `origin` (a chat, or typed in).
fn seed_from(api: &Api, by: &str, ws: Option<&str>, text: &str, origin: serde_json::Value) -> String {
    let args = match ws {
        Some(ws) => json!({ "by": by, "layer": "workspace", "place": { "workspace": ws }, "text": text, "origin": origin }),
        None => json!({ "by": by, "layer": "person", "text": text, "origin": origin }),
    };
    memapi::call(&api.store.lock().unwrap(), "memory_remember", &args).unwrap()["uid"].as_str().unwrap().to_string()
}

/// The page on its Notes part.
fn open(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, VisualTestContext) {
    cx.update(|cx| show_part(1, cx));
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    (nova, vcx)
}

/// The note `uid` as the page last read it.
fn note(cx: &mut VisualTestContext, uid: &str) -> Option<NoteRow> {
    cx.update(|_, cx| cx.global_mut::<Ui>().memory().and_then(|m| m.notes.into_iter().find(|n| n.uid == uid)))
}

/// Picks option `n` of the menu `selector` opens.
fn pick(cx: &mut VisualTestContext, selector: &'static str, n: usize) {
    click(cx, selector);
    draw(cx);
    let id = cx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
    click(cx, format!("{id}-opt{n}").leak());
}

/// Opens note `uid` over the page: its row, pressed.
fn open_note(cx: &mut VisualTestContext, uid: &str) {
    draw(cx);
    click(cx, format!("memory-row-{uid}").leak());
    draw(cx);
    assert!(cx.debug_bounds("memory-item-card").is_some(), "the note opens");
}

/// The Overview's Access line, Change: the access sheet over the page.
fn access_sheet(cx: &mut VisualTestContext) {
    click(cx, "memory-part-seg0");
    draw(cx);
    click(cx, "memory-access-change");
    draw(cx);
    assert!(drawn(cx, "memory-access-card".into()), "the access sheet");
}

/// Closes the access sheet and goes back to the notes.
fn back_to_notes(cx: &mut VisualTestContext) {
    click(cx, "memory-access-close");
    draw(cx);
    click(cx, "memory-part-seg1");
    draw(cx);
}

/// Presses the action of the last toast up, before it leaves.
fn undo(cx: &mut VisualTestContext) {
    frame(cx);
    let id = (0..500).rev().find(|i| drawn(cx, format!("toast-{i}-action"))).expect("a toast with Undo");
    click(cx, format!("toast-{id}-action").leak());
    draw(cx);
}

#[gpui::test]
fn homes_switch_has_memory_as_its_fourth_view(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    let mut vcx = vcx.clone();
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "home-view-seg3".into()), "Home | Docs | Usage | Memory");
    assert!(!drawn(&mut vcx, "home-view-seg4".into()), "four views, no fifth");
    click(&mut vcx, "home-view-seg3");
    draw(&mut vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::sidebar::memory(), "Memory opens");
    // Contract change (one page in four parts): Memory opens on its Overview, under its own switch.
    assert!(drawn(&mut vcx, "memory-part".into()) && drawn(&mut vcx, "memory-stats".into()), "its parts, on the Overview");
    assert!(drawn(&mut vcx, "home-view-seg3".into()), "under the same switch");
    click(&mut vcx, "home-view-seg1");
    draw(&mut vcx);
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "Docs is Home's again");
    assert!(!drawn(&mut vcx, "memory-part".into()));
}

#[gpui::test]
fn the_sides_split_the_notes_and_the_workspace_says_who_reads_and_adds(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-sides");
    let ws = northwind(&api);
    let mine = seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    let theirs = seed(&api, "priya", Some(&ws), "Releases go out on Tuesdays and Thursdays.");
    let chat = seed_from(&api, "priya", Some(&ws), "Staging resets on Sundays.", json!({ "kind": "chat", "ref": "7", "label": "# launch" }));
    let (_nova, mut vcx) = open(cx);
    // Personal first: the person's own note, not the workspace's; only they see it.
    assert!(drawn(&mut vcx, format!("memory-row-{mine}")), "the person's note on Personal");
    assert!(!drawn(&mut vcx, format!("memory-row-{theirs}")), "the workspace's is not on Personal");
    assert!(drawn(&mut vcx, "memory-side-personal-reach".into()) && drawn(&mut vcx, "memory-side-workspace-reach".into()));
    // Who reads the workspace's memory and who adds to it comes from its people: Sam is a guest.
    let team = vcx.update(|_, cx| cx.global_mut::<Ui>().memory_team()).expect("Northwind");
    assert_eq!(team.name.as_ref(), "Northwind");
    assert_eq!(reach(&team), "3 can read, 2 can add");
    assert_eq!(will_see(&team), "Priya Shah and Sam Ito will see it.");
    // Who added each note, and where.
    let n = note(&mut vcx, &theirs).expect("Priya's note");
    assert_eq!((n.added_by.0.as_str(), n.added_by.1.as_str(), n.workspace.as_deref()), ("person", "priya", Some(ws.as_str())));
    assert_eq!(note(&mut vcx, &mine).map(|n| (n.added_by, n.workspace)), Some((("person".into(), real::ME.into()), None)));
    // Where from: a chat's name; a typed note names no source (the core's "Added by you" would say the person added
    // Priya's), its author says who added it.
    assert_eq!((n.place.as_ref(), note(&mut vcx, &chat).map(|c| (c.place.to_string(), c.thread))), ("Memory", Some(("# launch".to_string(), Some(7)))));
    // The Workspace side: its notes and its people.
    click(&mut vcx, "memory-side-workspace");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-row-{theirs}")) && !drawn(&mut vcx, format!("memory-row-{mine}")), "the workspace's notes");
    // Contract change (access set once): who reads it is in the access sheet, the workspace's side named.
    access_sheet(&mut vcx);
    for who in ["me", "priya", "sam"] {
        assert!(drawn(&mut vcx, format!("memory-ws-person-{who}")), "{who} is listed among who reads Northwind");
    }
    assert!(drawn(&mut vcx, "memory-person-me".into()), "and Personal: only you");
    back_to_notes(&mut vcx);
    click(&mut vcx, "memory-side-workspace");
    draw(&mut vcx);
    // Another person's note: the person sees it and who added it, and cannot move it.
    open_note(&mut vcx, &theirs);
    assert!(drawn(&mut vcx, "memory-item-added".into()) && drawn(&mut vcx, "memory-item-sees".into()));
    assert!(!drawn(&mut vcx, "memory-item-move".into()), "nobody moves another person's note");
}

#[gpui::test]
fn forget_says_so_and_undo_brings_the_note_back(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-forget");
    northwind(&api);
    let mine = seed(&api, real::ME, None, "Writes Rust with no unwrap in library code.");
    let (_nova, mut vcx) = open(cx);
    open_note(&mut vcx, &mine);
    click(&mut vcx, "memory-item-forget");
    frame(&mut vcx);
    assert!(note(&mut vcx, &mine).is_none(), "forgotten");
    assert!(!drawn(&mut vcx, format!("memory-row-{mine}")), "its row is gone");
    undo(&mut vcx);
    assert!(note(&mut vcx, &mine).is_some(), "Undo brings it back");
    assert!(drawn(&mut vcx, format!("memory-row-{mine}")));
    assert!(!drawn(&mut vcx, "memory-item-card".into()), "its sheet closed with Forget");
}

#[gpui::test]
fn moving_a_note_to_the_workspace_asks_first_and_back_to_personal_does_not(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-move");
    let ws = northwind(&api);
    let mine = seed(&api, real::ME, None, "Design reviews need a light and a dark screenshot.");
    let (_nova, mut vcx) = open(cx);
    let at = |vcx: &mut VisualTestContext| note(vcx, &mine).expect("the note").workspace;
    // Into the workspace: the confirm first (it names who will see it); closing it keeps the note where it was.
    open_note(&mut vcx, &mine);
    click(&mut vcx, "memory-item-move");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-move-dialog".into()), "Move asks first");
    assert_eq!(at(&mut vcx), None, "nothing moved yet");
    click(&mut vcx, "memory-move-close");
    draw(&mut vcx);
    assert_eq!(at(&mut vcx), None, "closing the confirm moves nothing");
    // Move: it is the workspace's, and Undo takes it back.
    open_note(&mut vcx, &mine);
    click(&mut vcx, "memory-item-move");
    draw(&mut vcx);
    click(&mut vcx, "memory-move-ok");
    frame(&mut vcx);
    assert_eq!(at(&mut vcx), Some(ws.clone()), "moved to Northwind");
    assert!(!drawn(&mut vcx, format!("memory-row-{mine}")), "off Personal");
    undo(&mut vcx);
    assert_eq!(at(&mut vcx), None, "Undo takes it back to Personal");
    // Moved again, then back to Personal from the Workspace side: no confirm, straight back.
    open_note(&mut vcx, &mine);
    click(&mut vcx, "memory-item-move");
    draw(&mut vcx);
    click(&mut vcx, "memory-move-ok");
    draw(&mut vcx);
    click(&mut vcx, "memory-side-workspace");
    open_note(&mut vcx, &mine);
    click(&mut vcx, "memory-item-move");
    frame(&mut vcx);
    assert!(!drawn(&mut vcx, "memory-move-dialog".into()), "back to Personal asks nothing");
    assert_eq!(at(&mut vcx), None, "back on Personal");
    assert_eq!(note(&mut vcx, &mine).map(|n| n.added_by), Some(("person".into(), real::ME.into())), "still the person's own");
}

/// A Pilot the person hires, by the id the page and the core both know it by.
fn hire(cx: &mut TestAppContext, api: &Api, name: &str) -> String {
    let id = api.pilot_create(&Draft { name: name.into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    id
}

/// A chat of Pilot `pilot`'s direct messages, in `folder` (linked into `ws`) when given.
fn dm(api: &Api, pilot: &str, ws: &str, folder: Option<&str>) -> i64 {
    let s = api.store.lock().unwrap();
    if let Some(f) = folder {
        s.workspace_link(ws, real::ME, LinkKind::Project, f).unwrap();
    }
    let t = s.create_thread_as(pilot, "claude", None, "chat", folder).unwrap();
    s.set_kv(&dm_thread_key(t), pilot).unwrap();
    t
}

/// The notes a turn of `thread` is given, by their words.
fn given(api: &Api, thread: i64, folder: Option<&str>) -> String {
    let r = api.store.lock().unwrap().mem_recall_turn("what do we know", 24_000, thread, folder).unwrap();
    let mut v: Vec<String> = r.items().into_iter().map(|m| m.body).collect();
    v.sort();
    v.join(" | ")
}

fn access(api: &Api, ws: Option<&str>, pilot: &str) -> Access {
    api.store.lock().unwrap().mem_access(ws, pilot).unwrap()
}

/// Each Pilot's access on each side is what the store keeps, and the core holds the Pilot's turns and writes to it;
/// Auto, both on, is said in plain words. Contract change (two switches per Pilot were hard to
/// handle): one choice per Pilot (Reads and adds, Reads only, Off) where there were Read and Write switches.
#[gpui::test]
fn a_pilots_read_and_write_switches_are_kept_and_hold_its_turns(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-access");
    let ws = northwind(&api);
    let mira = hire(cx, &api, "Mira");
    seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    seed(&api, real::ME, Some(&ws), "Releases go out on Tuesdays.");
    let folder = "/w/northwind/web";
    let thread = dm(&api, &mira, &ws, Some(folder));
    let both = given(&api, thread, Some(folder));
    assert!(both.contains("pnpm") && both.contains("Tuesdays"), "Auto: Mira's turn reads both sides: {both}");
    let (_nova, mut vcx) = open(cx);
    // Contract change (access set once): the switches stand in the access sheet, both sides in one.
    assert!(!drawn(&mut vcx, format!("memory-reader-{mira}")), "no switches on the page itself");
    access_sheet(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-reader-{mira}")), "Mira's row under Personal");
    assert!(drawn(&mut vcx, "memory-auto".into()), "the Auto line");
    assert_eq!(nova_scenes::pages::memory::AUTO_LINE, "Every Pilot reads and adds until you turn it off.");
    // Personal: Off.
    assert!(drawn(&mut vcx, format!("memory-access-{mira}:reads-and-adds")), "Auto reads Reads and adds");
    pick(&mut vcx, format!("memory-access-{mira}").leak(), 2);
    draw(&mut vcx);
    assert_eq!(access(&api, None, &mira), Access { read: false, write: false }, "kept in the store");
    assert!(drawn(&mut vcx, format!("memory-access-{mira}:off")), "the choice reads back Off");
    let now = given(&api, thread, Some(folder));
    assert!(now.contains("Tuesdays") && !now.contains("pnpm"), "her turn: none of Personal: {now}");
    // The workspace's: Write off. Her run's write there is refused; the person's still goes in.
    assert!(drawn(&mut vcx, format!("memory-ws-access-{mira}:reads-and-adds")), "the workspace side has its own choice, Auto");
    pick(&mut vcx, format!("memory-ws-access-{mira}").leak(), 1);
    draw(&mut vcx);
    assert_eq!(access(&api, Some(&ws), &mira), Access { read: true, write: false });
    let refused = api.store.lock().unwrap().mem_remember_scoped(thread, "workspace", "standup", "Standup is at ten.", None, "r1");
    assert!(refused.is_err(), "Mira may not add to Northwind: {refused:?}");
    assert_eq!(access(&api, None, &mira), Access { read: false, write: false }, "Personal kept its own setting");
    // On again: Auto, and the row says so.
    pick(&mut vcx, format!("memory-ws-access-{mira}").leak(), 0);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-ws-access-{mira}:reads-and-adds")));
    assert_eq!(access(&api, Some(&ws), &mira), nova_data::sequence_core::memlayers::AUTO);
    assert!(api.store.lock().unwrap().mem_remember_scoped(thread, "workspace", "standup", "Standup is at ten.", None, "r1").is_ok());
}

/// A note's row shows its actions while hovered, and while it has the keyboard's focus; each one writes to the store,
/// and Forget has Undo.
#[gpui::test]
fn a_hovered_or_focused_note_offers_pin_move_and_forget_on_its_row(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-hover");
    let ws = northwind(&api);
    let uid = seed(&api, real::ME, None, "Writes Rust with no unwrap in library code.");
    let (_nova, mut vcx) = open(cx);
    let actions = format!("memory-note-{uid}-actions");
    assert!(!drawn(&mut vcx, actions.clone()), "at rest the row shows its time, not its actions");
    let row = vcx.debug_bounds(format!("memory-note-{uid}").leak()).expect("the row");
    vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, actions.clone()), "hovered, its actions");
    let stored = |api: &Api| api.store.lock().unwrap().mem_by_uid(&uid).unwrap().unwrap();
    click(&mut vcx, format!("memory-note-{uid}-pin").leak());
    draw(&mut vcx);
    assert!(stored(&api).pinned, "pinned in the store");
    assert!(!drawn(&mut vcx, "memory-item-card".into()), "the action did not open the note");
    click(&mut vcx, format!("memory-note-{uid}-move").leak());
    draw(&mut vcx);
    click(&mut vcx, "memory-move-ok");
    frame(&mut vcx);
    assert_eq!(note(&mut vcx, &uid).and_then(|n| n.workspace), Some(ws.clone()), "moved, after asking");
    undo(&mut vcx);
    assert_eq!(note(&mut vcx, &uid).and_then(|n| n.workspace), None, "Undo takes it back");
    let row = vcx.debug_bounds(format!("memory-note-{uid}").leak()).expect("the row");
    vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
    draw(&mut vcx);
    click(&mut vcx, format!("memory-note-{uid}-forget").leak());
    frame(&mut vcx);
    assert!(stored(&api).deleted_at.is_some(), "forgotten in the store");
    undo(&mut vcx);
    assert!(stored(&api).deleted_at.is_none(), "Undo brings it back");
    // The keyboard: away from the row, Tab reaches it, and its actions show with nothing hovered.
    vcx.simulate_mouse_move(gpui::point(gpui::px(2.), gpui::px(2.)), None, Modifiers::none());
    draw(&mut vcx);
    assert!(!drawn(&mut vcx, actions.clone()));
    let reached = (0..400).any(|_| {
        vcx.simulate_keystrokes("tab");
        draw(&mut vcx);
        drawn(&mut vcx, actions.clone())
    });
    assert!(reached, "Tab reaches the note and shows its actions");
    // Return on the focused row opens it.
    vcx.simulate_keystrokes("enter");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-item-card".into()), "Return opens the note");
}

/// The Graph part: the notes gathered into clusters, one dot each; hovered, a dot shows its note; pressed, it opens
/// it, and opening counts as a use (the dot's size).
#[gpui::test]
fn the_graph_shows_a_note_on_hover_and_a_dot_opens_it(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-graph");
    northwind(&api);
    let launch = json!({ "kind": "chat", "ref": "7", "label": "# launch" });
    let a = seed_from(&api, real::ME, None, "Use pnpm, never npm.", launch.clone());
    let b = seed_from(&api, real::ME, None, "Run the linter before a push.", launch);
    let (_nova, mut vcx) = open(cx);
    assert!(!drawn(&mut vcx, "memory-graph".into()), "the notes first");
    click(&mut vcx, "memory-part-seg2");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-graph".into()) && drawn(&mut vcx, "memory-part-count".into()), "the graph, its count on the switch's row");
    assert!(!drawn(&mut vcx, "memory-graph-key".into()), "no line explaining it (minimal text)");
    assert!(drawn(&mut vcx, "memory-cluster-0".into()), "the two notes from # launch gather, named");
    assert!(!drawn(&mut vcx, format!("memory-row-{a}")), "no list rows under the graph");
    // Where the graph lays the first dot out: its cluster's spiral, inside the canvas.
    let canvas = vcx.debug_bounds("memory-graph").expect("the canvas");
    let notes: Vec<NoteRow> = vcx.update(|_, cx| cx.global_mut::<Ui>().memory().map(|m| m.notes).unwrap_or_default());
    let (dots, _) = nova_scenes::pages::memory::layout(&notes, None, f32::from(canvas.size.width), f32::from(canvas.size.height));
    let i = notes.iter().position(|n| n.uid == a).expect("a is drawn");
    let at = gpui::point(canvas.origin.x + canvas.size.width * dots[i].x, canvas.origin.y + canvas.size.height * dots[i].y);
    vcx.simulate_mouse_move(at, None, Modifiers::none());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-graph-tip".into()) && drawn(&mut vcx, format!("memory-node-{a}")), "hovered, the dot shows its note");
    assert!(!drawn(&mut vcx, format!("memory-node-{b}")), "only the one under the pointer");
    let uses = |api: &Api| api.store.lock().unwrap().mem_by_uid(&a).unwrap().unwrap().uses;
    let before = uses(&api);
    vcx.simulate_click(at, Modifiers::none());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-item-card".into()), "a dot opens its note");
    assert!(drawn(&mut vcx, "memory-item-used".into()), "and says how often it was used");
    assert_eq!(uses(&api), before + 1, "opening it counts as a use");
}

/// The Notes search runs the core's recall: the notes it finds, best first, each saying what found it.
#[gpui::test]
fn the_notes_search_finds_as_recall_and_says_how(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-search");
    northwind(&api);
    let deploy = seed(&api, real::ME, None, "Deploys go out from the release branch after the checks pass.");
    let style = seed(&api, real::ME, None, "Prefers short answers with no preamble.");
    let (_nova, mut vcx) = open(cx);
    click(&mut vcx, "search-memory");
    vcx.simulate_input("deploys release");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-row-{deploy}")), "the note the words are in");
    assert!(!drawn(&mut vcx, format!("memory-row-{style}")), "not the one they are not");
    assert!(drawn(&mut vcx, format!("memory-found-{deploy}:keyword")), "found by its words: keyword (no embedder here)");
    // The same words through the core's own search, as a Pilot runs it: the same notes in the same order.
    let page: Vec<String> = real::search(&api, "deploys release").into_iter().map(|(u, _)| u).collect();
    assert_eq!(page, vec![deploy.clone()]);
}

/// The Requests part: a Pilot's search and a turn's recall, one row each, newest first, with who asked, what came
/// back and what found it; the Overview counts them.
#[gpui::test]
fn requests_list_who_asked_what_and_the_overview_counts_them(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-requests");
    let ws = northwind(&api);
    let mira = hire(cx, &api, "Mira");
    seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    let thread = dm(&api, &mira, &ws, None);
    api.store.lock().unwrap().mem_recall_turn("which package manager, pnpm or npm", 24_000, thread, None).unwrap();
    {
        use nova_data::sequence_core::memlayers::{Asker, Who};
        let s = api.store.lock().unwrap();
        // Mira's search, run on the person's notes (as a Pilot's memory tool does for its owner).
        let who = Who::Person(real::ME.into());
        s.mem_search_as(&Asker::of(&who, Some(&mira)), None, &who, &Default::default(), "pnpm", |_| true, 5).unwrap();
    }
    let reqs = api.store.lock().unwrap().mem_requests(10).unwrap();
    assert_eq!(reqs.len(), 2, "a turn and a search: {reqs:?}");
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    // Contract change: the table's columns are When, Pilot, Action, Notes and Where, so what found a read's notes is
    // in the row's details.
    for r in &reqs {
        assert!(drawn(&mut vcx, format!("memory-request-{}", r.id)), "a row for {r:?}");
        click(&mut vcx, format!("memory-request-{}", r.id).leak());
        draw(&mut vcx);
        assert!(drawn(&mut vcx, format!("memory-request-{}-kind:{}", r.id, r.kind.as_str())), "what found its notes");
        click(&mut vcx, "memory-request-close");
        draw(&mut vcx);
    }
    let rows: Vec<f32> = reqs.iter().map(|r| f32::from(vcx.debug_bounds(format!("memory-request-{}", r.id).leak()).unwrap().top())).collect();
    assert!(rows[0] < rows[1], "newest first: {rows:?}");
    click(&mut vcx, "memory-part-seg0");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-stat-3:1".into()), "one search this week (the turn's recall is the chart's)");
    // Contract change: the Overview has no Latest searches list. A search's words with "1 note" told the person nothing
    // about what was used; the Requests part lists every read with the notes it picked.
    assert!(!drawn(&mut vcx, "memory-latest".into()), "no latest searches on the Overview");
    assert!(drawn(&mut vcx, "memory-sources".into()), "the sources line");
    assert!(drawn(&mut vcx, "memory-search-on".into()), "keyword search here, with the way to meaning search");
}

/// Points at note `uid`'s row, so its actions show.
fn hover(cx: &mut VisualTestContext, uid: &str) {
    draw(cx);
    let row = cx.debug_bounds(format!("memory-note-{uid}").leak()).unwrap_or_else(|| panic!("{uid}'s row"));
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    draw(cx);
}

/// The app closed and opened again on the same folders: a Pilot's switch, an edit, a pin, a move and a forget made on
/// the page are all there, on the page and in what the core gives the Pilot's turns.
#[gpui::test]
fn the_app_opened_again_shows_every_change_the_page_kept(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut first = nova_data::testing::boot_temp("memory-page-restart");
    // The folders outlive the first run: the test holds them, not the app.
    let _folders = first.test_dir.take();
    let paths = first.paths.clone();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(first, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let ws = northwind(&api);
    let mira = hire(cx, &api, "Mira");
    let edited = seed(&api, real::ME, None, "Prefers short answers.");
    let pinned = seed(&api, real::ME, None, "Uses pnpm in the web repos.");
    let moved = seed(&api, real::ME, None, "Design reviews need a dark screenshot.");
    let gone = seed(&api, real::ME, None, "The old staging host is retired.");
    let thread = dm(&api, &mira, &ws, None);
    let (_nova, mut vcx) = open(cx);
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1800.)));
    draw(&mut vcx);
    access_sheet(&mut vcx);
    pick(&mut vcx, format!("memory-access-{mira}").leak(), 2);
    draw(&mut vcx);
    back_to_notes(&mut vcx);
    open_note(&mut vcx, &edited);
    click(&mut vcx, "memory-item-edit");
    let all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };
    vcx.simulate_keystrokes(all);
    vcx.simulate_input("Prefers short replies.");
    draw(&mut vcx);
    click(&mut vcx, "memory-note-save");
    draw(&mut vcx);
    if drawn(&mut vcx, "memory-item-close".into()) {
        click(&mut vcx, "memory-item-close");
        draw(&mut vcx);
    }
    hover(&mut vcx, &pinned);
    click(&mut vcx, format!("memory-note-{pinned}-pin").leak());
    hover(&mut vcx, &moved);
    click(&mut vcx, format!("memory-note-{moved}-move").leak());
    draw(&mut vcx);
    click(&mut vcx, "memory-move-ok");
    frame(&mut vcx);
    hover(&mut vcx, &gone);
    click(&mut vcx, format!("memory-note-{gone}-forget").leak());
    frame(&mut vcx);

    // Closed: its window, the page's state and the back end, which lets go of the folders.
    vcx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    cx.update(|cx| {
        cx.remove_global::<Ui>();
        drop(cx.remove_global::<nova_data::Data>());
    });
    drop(api);
    // Opened again on the same folders.
    let again = nova_data::testing::boot_again(paths);
    cx.update(|cx| {
        nova_data::install(again, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (_nova, mut vcx) = open(cx);
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1800.)));
    draw(&mut vcx);
    access_sheet(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-access-{mira}:off")), "Mira's access is still Off");
    back_to_notes(&mut vcx);
    assert_eq!(note(&mut vcx, &edited).map(|n| n.text.to_string()).as_deref(), Some("Prefers short replies."), "the edit");
    assert!(drawn(&mut vcx, format!("memory-pinned-{pinned}")), "the pin");
    assert!(!drawn(&mut vcx, format!("memory-row-{gone}")) && note(&mut vcx, &gone).is_none(), "the forget");
    assert!(!drawn(&mut vcx, format!("memory-row-{moved}")), "the moved note is off Personal");
    click(&mut vcx, "memory-side-workspace");
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-row-{moved}")), "and on Northwind");
    // Read back by the core: Mira's turn is given none of Personal.
    assert!(!access(&api, None, &mira).read);
    assert_eq!(given(&api, thread, None), "", "Mira's turn reads nothing of Personal");
}

/// A search for "deploys staging" listed "From # billing: decision 1 ..." as Keyword, its words in the
/// topic the row did not show. A hit comes back only for a reason on its row: its words, its topic (shown on its
/// byline when that is where the words were) or, for an agent's aliases, which are never shown, a row that says Alias.
#[gpui::test]
fn a_search_hit_shows_why_it_came_back(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-why");
    northwind(&api);
    let remember = |text: &str, topic: &str, aliases: &str| {
        let args = json!({ "by": real::ME, "layer": "person", "text": text, "topic": topic, "aliases": aliases, "origin": { "kind": "manual" } });
        memapi::call(&api.store.lock().unwrap(), "memory_remember", &args).unwrap()["uid"].as_str().unwrap().to_string()
    };
    let deploy = remember("When a deploy fails on staging, check the migration log first.", "", "");
    let billing = remember("The billing service owns invoices; the web app only reads them.", "", "");
    let tagged = remember("From # billing: decision 1 the team made there, kept so a Pilot does not ask again.", "Deploys", "");
    let aliased = remember("Release notes go out with the tag.", "", "staging rollout");
    let (_nova, mut vcx) = open(cx);
    click(&mut vcx, "search-memory");
    vcx.simulate_input("deploys staging");
    draw(&mut vcx);
    for uid in [&deploy, &tagged, &aliased] {
        assert!(drawn(&mut vcx, format!("memory-row-{uid}")), "{uid} is found");
    }
    assert!(!drawn(&mut vcx, format!("memory-row-{billing}")), "the billing note holds neither word");
    let hits = real::search_in(&api, "deploys staging");
    let hit = |uid: &str| hits.iter().find(|h| h.uid == uid).cloned().unwrap();
    assert_eq!(nova_scenes::pages::memory::hit_byline("You".into(), "Deploys", Some(&hit(&tagged))), "You, Deploys", "the topic it was found by is on its row");
    assert_eq!(nova_scenes::pages::memory::hit_byline("You".into(), "", Some(&hit(&deploy))), "You", "words in its text: the byline alone");
    assert_eq!(nova_scenes::pages::memory::found_word(&hit(&aliased)), Some("Alias"), "found by an alias, and it says so");
    assert_eq!(nova_scenes::pages::memory::found_word(&hit(&deploy)), Some("Keyword"));
    assert!(drawn(&mut vcx, format!("memory-found-{aliased}-word")), "the alias hit's word is drawn");
    // The page and the core's own search still rank the same.
    let page: Vec<String> = real::search(&api, "deploys staging").into_iter().map(|(u, _)| u).collect();
    assert_eq!(page, hits.iter().map(|h| h.uid.clone()).collect::<Vec<_>>());
}

/// The sheet's corners: on a long Pilot list the Access sheet's inner card ran to the
/// sheet's edge with no padding under it, and the square fade over it painted out the bottom corner. The list scrolls
/// inside the sheet's padding: its foot (and the fade over it) end a card's foot above the sheet's edge, clear of the
/// round corners.
#[gpui::test]
fn the_access_sheet_keeps_its_padding_and_corners_on_a_long_list(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-access-long");
    northwind(&api);
    for name in ["Ada", "Bea", "Cal", "Dot", "Eli", "Fay", "Gus", "Hal", "Ivy", "Jo", "Kit", "Lou", "Mo", "Ned"] {
        hire(cx, &api, name);
    }
    let (_nova, mut vcx) = open(cx);
    access_sheet(&mut vcx);
    let f = |p: gpui::Pixels| f32::from(p);
    let sheet = vcx.debug_bounds("overlay-sheet").expect("the sheet");
    let body = vcx.debug_bounds("memory-access-body").expect("its list");
    let fade = vcx.debug_bounds("memory-access-fade").expect("its fade");
    let pad = nova_kit::controls::card::FOOT_BOTTOM;
    assert!(f(body.bottom()) <= f(sheet.bottom()) - pad + 0.5, "the list ends {pad} above the sheet's edge: {body:?} in {sheet:?}");
    assert!(f(fade.bottom()) <= f(body.bottom()) + 0.5, "the fade stays over the list, off the sheet's corners: {fade:?}");
    vcx.simulate_event(gpui::ScrollEvent {
        position: body.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-400.))),
        ..Default::default()
    });
    draw(&mut vcx);
    let body2 = vcx.debug_bounds("memory-access-body").unwrap();
    assert_eq!(body2, body, "the list scrolls inside; the sheet keeps its size");
    assert!(drawn(&mut vcx, "memory-dream-set".into()), "and its foot comes into view");
}

/// Easier to handle: All Pilots at the top sets every Pilot on that side at once, and says Mixed
/// when they differ; the last row's control scrolls clear of the sheet's fade.
#[gpui::test]
fn all_pilots_sets_every_pilot_and_says_mixed_when_they_differ(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-access-all");
    northwind(&api);
    let names = ["Ada", "Bea", "Cal", "Dot", "Eli", "Fay", "Gus", "Hal", "Ivy", "Jo", "Kit", "Lou"];
    let ids: Vec<String> = names.iter().map(|n| hire(cx, &api, n)).collect();
    let (_nova, mut vcx) = open(cx);
    access_sheet(&mut vcx);
    assert!(drawn(&mut vcx, "memory-access-all:reads-and-adds".into()), "all Auto: All Pilots reads Reads and adds");
    pick(&mut vcx, "memory-access-all", 1);
    draw(&mut vcx);
    for id in &ids {
        assert_eq!(access(&api, None, id), Access { read: true, write: false }, "{id}: Reads only");
    }
    assert!(drawn(&mut vcx, "memory-access-all:reads-only".into()));
    pick(&mut vcx, format!("memory-access-{}", ids[0]).leak(), 2);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-access-all:mixed".into()), "one differs: Mixed");
    assert_eq!(access(&api, None, &ids[1]), Access { read: true, write: false }, "the others kept theirs");
    // Scrolled to the end, the last control sits above the fade, never under it.
    let body = vcx.debug_bounds("memory-access-body").expect("the list");
    for _ in 0..6 {
        vcx.simulate_event(gpui::ScrollEvent { position: body.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-2000.))), ..Default::default() });
        draw(&mut vcx);
    }
    let fade = vcx.debug_bounds("memory-access-fade").expect("the fade");
    for (sel, what) in [("memory-dream-switch", "the last control"), ("memory-dream-does", "the list's last line")] {
        let last = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{what}"));
        assert!(f32::from(last.bottom()) <= f32::from(fade.top()) + 0.5, "{what} is clear of the fade: {last:?} above {fade:?}");
    }
}

/// Requests shows what agents ask memory and what they add to it: a Pilot's write is a row of Requests beside its reads: who wrote, the note's words, added or changed;
/// pressing it opens that note. The chart counts reads only.
#[gpui::test]
fn a_pilots_write_is_a_request_row_that_opens_its_note(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-writes");
    let ws = northwind(&api);
    let mira = hire(cx, &api, "Mira");
    let thread = dm(&api, &mira, &ws, None);
    let e = {
        let s = api.store.lock().unwrap();
        s.mem_remember_scoped(thread, "personal", "deploy window", "Deploys go out on Tuesdays.", None, "run-w1").unwrap();
        s.mem_remember_scoped(thread, "personal", "deploy window", "Deploys go out on Tuesdays and Thursdays.", None, "run-w2").unwrap()
    };
    let reqs = api.store.lock().unwrap().mem_requests(10).unwrap();
    assert_eq!(reqs.iter().map(|r| r.via.as_str()).collect::<Vec<_>>(), ["update", "write"], "{reqs:?}");
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    let changed = &reqs[0];
    assert!(drawn(&mut vcx, format!("memory-request-{}-action:update", changed.id)), "Mira changed a note");
    assert!(drawn(&mut vcx, format!("memory-request-{}-action:write", reqs[1].id)), "Mira added a note");
    // Contract change: a row opens its details (the note, and for a change what it replaced); the note opens from there.
    click(&mut vcx, format!("memory-request-{}", changed.id).leak());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-request-card".into()), "the row's details");
    assert!(drawn(&mut vcx, "memory-request-before".into()) && drawn(&mut vcx, "memory-request-after".into()), "a change shows before and after");
    click(&mut vcx, format!("memory-request-note-{}", e.uid).leak());
    draw(&mut vcx);
    assert!(vcx.debug_bounds("memory-item-card").is_some(), "the note opens");
    assert_eq!(vcx.update(|_, cx| cx.global_mut::<Ui>().memory_note.clone()), Some(e.uid.clone()), "that note");
}

/// Requests is an audit table: one row per action, each the same height, with When, Pilot, Action, Notes and Where in
/// columns that line up under their heads. The words a Pilot asked with are in the row's details with the notes it
/// read, never the row's title. The rows filter by Pilot and by action.
#[gpui::test]
fn requests_are_an_audit_table_with_details_and_filters(cx: &mut TestAppContext) {
    use nova_data::sequence_core::memlayers::{Asker, Who};
    let api = boot(cx, "memory-page-audit");
    let ws = northwind(&api);
    let (mira, odin) = (hire(cx, &api, "Mira"), hire(cx, &api, "Odin"));
    let note = seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    let thread = dm(&api, &mira, &ws, None);
    {
        let s = api.store.lock().unwrap();
        s.mem_recall_turn("which package manager, pnpm or npm", 24_000, thread, None).unwrap();
        let chat = s.create_thread_as("Release prep", "claude", None, "chat", None).unwrap();
        let who = Who::Person(real::ME.into());
        s.mem_search_as(&Asker::of(&who, Some(&odin)), Some(chat), &who, &Default::default(), "pnpm", |_| true, 5).unwrap();
        s.mem_remember_scoped(thread, "personal", "deploy window", "Deploys go out on Tuesdays.", None, "run-a1").unwrap();
    }
    let reqs = api.store.lock().unwrap().mem_requests(10).unwrap();
    assert_eq!(reqs.iter().map(|r| r.via.as_str()).collect::<Vec<_>>(), ["write", "search", "turn"], "{reqs:?}");
    let (write, search, turn) = (&reqs[0], &reqs[1], &reqs[2]);
    assert_eq!((search.place.as_deref(), turn.place.as_deref()), (Some("Release prep"), Some("Direct message")));
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    let at = |vcx: &mut VisualTestContext, sel: String| vcx.debug_bounds(sel.clone().leak()).unwrap_or_else(|| panic!("{sel} drawn"));
    // One height, and every cell starts where its column's head does.
    let card = at(&mut vcx, "memory-requests".into());
    let heads = ["pilot", "action", "notes", "where"].map(|h| at(&mut vcx, format!("table-head-{h}")).left());
    assert!(drawn(&mut vcx, "table-head-when".into()), "the When head");
    let heights: Vec<gpui::Pixels> = reqs.iter().map(|r| at(&mut vcx, format!("memory-request-{}", r.id)).size.height).collect();
    assert!(heights.windows(2).all(|w| w[0] == w[1]), "one row height: {heights:?}");
    for r in &reqs {
        for (k, head) in heads.iter().enumerate() {
            let cell = at(&mut vcx, format!("memory-request-{}-col-{k}", r.id));
            assert_eq!(cell.left(), *head, "request {} column {k} under its head", r.id);
            assert!(cell.right() <= card.right(), "request {} column {k} stays in the card: {cell:?} in {card:?}", r.id);
        }
        assert!(drawn(&mut vcx, format!("memory-request-{}-action:{}", r.id, r.via)), "its action");
        // When is the day and the time: the row draws exactly those words, whole, before the Pilot column.
        let said = when_word(r.at, nova_data::now_ms());
        let (_, _, _, h, m) = nova_data::local_time(r.at).unwrap();
        assert_eq!(said, format!("Today, {}", nova_kit::platform::clock(h, m)), "request {}", r.id);
        let when = at(&mut vcx, format!("memory-request-{}-title-label", r.id));
        let whole = vcx.update(|w, _| nova_kit::typeface::text_width(&said, nova_kit::typeface::Role::BODY, w));
        assert!((f32::from(when.size.width) - whole).abs() <= 1.0, "request {}: When draws {said:?} whole: {} of {whole}", r.id, f32::from(when.size.width));
        assert!(when.right() < heads[0], "request {}: When ends before the Pilot column", r.id);
    }
    // A read's details: the words asked, what found the notes, and the note it read, which opens.
    click(&mut vcx, format!("memory-request-{}", search.id).leak());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-request-card".into()), "the search's details");
    assert!(drawn(&mut vcx, "memory-request-asked".into()), "the words asked");
    assert!(drawn(&mut vcx, "memory-request-where".into()), "the chat it came from");
    assert!(drawn(&mut vcx, format!("memory-request-note-{note}")), "the note it read");
    assert!(!drawn(&mut vcx, "memory-request-before".into()), "a read changed nothing");
    click(&mut vcx, format!("memory-request-note-{note}").leak());
    draw(&mut vcx);
    assert_eq!(vcx.update(|_, cx| cx.global_mut::<Ui>().memory_note.clone()), Some(note.clone()), "the note opens from the details");
    click(&mut vcx, "memory-item-close");
    draw(&mut vcx);
    // By Pilot: All Pilots, then each Pilot in the log by name.
    pick(&mut vcx, "memory-requests-pilot", 2);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-request-{}", search.id)), "Odin's search");
    assert!(!drawn(&mut vcx, format!("memory-request-{}", turn.id)) && !drawn(&mut vcx, format!("memory-request-{}", write.id)), "not Mira's rows");
    pick(&mut vcx, "memory-requests-pilot", 0);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-request-{}", turn.id)), "All Pilots again");
    // By action: All actions, Searched, Recalled, Added, Changed, Kept.
    pick(&mut vcx, "memory-requests-action", 3);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-request-{}", write.id)), "what was added");
    assert!(!drawn(&mut vcx, format!("memory-request-{}", search.id)) && !drawn(&mut vcx, format!("memory-request-{}", turn.id)), "not the reads");
    pick(&mut vcx, "memory-requests-action", 4);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-requests-none".into()), "nothing was changed: the table says so");
}

/// A busy day folds. With 120 requests in the log, the default view lists first the write whose note waits for the
/// person, then one row for each Pilot doing one thing from one chat within the hour, saying how many it holds. A
/// folded row opens the list of every request in it, each opening its own details, and a filter shows every matching
/// request on a row of its own.
#[gpui::test]
fn a_busy_log_folds_routine_requests_and_puts_first_what_waits_for_the_person(cx: &mut TestAppContext) {
    use nova_data::sequence_core::memlayers::{Asker, Layer, MemOpts, Place, Who};
    let api = boot(cx, "memory-page-fold");
    let ws = northwind(&api);
    let (mira, odin) = (hire(cx, &api, "Mira"), hire(cx, &api, "Odin"));
    seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    let thread = dm(&api, &mira, &ws, None);
    let waiting = {
        let s = api.store.lock().unwrap();
        let me = Who::Person(real::ME.into());
        // Mira, in her direct messages: 14 notes added, then each changed, and 60 turns' recalls.
        for wording in ["first", "second"] {
            for i in 0..14 {
                s.mem_remember_scoped(thread, "personal", &format!("rule {i}"), &format!("Rule {i}, {wording} wording."), None, "run-f").unwrap();
            }
        }
        for _ in 0..60 {
            s.mem_recall_turn("which package manager, pnpm or npm", 24_000, thread, None).unwrap();
        }
        // Odin: 31 searches from one chat.
        let chat = s.create_thread_as("Release prep", "claude", None, "chat", None).unwrap();
        for _ in 0..31 {
            s.mem_search_as(&Asker::of(&me, Some(&odin)), Some(chat), &me, &Default::default(), "pnpm", |_| true, 5).unwrap();
        }
        // One note a run wrote that nobody has accepted: the row the person must answer.
        let helper = Who::Bot("helper".into());
        s.mem_set_home(&helper, None).unwrap();
        let before = s.mem_last_id();
        let e = s.mem_remember(&helper, &Place::default(), Layer::Bot, "Ship on Fridays.", &MemOpts { kind: "note".into(), source: "run:f1".into(), ..Default::default() }).unwrap();
        s.mem_log_write(thread, &e, before);
        e.uid
    };
    let reqs = api.store.lock().unwrap().mem_requests(1000).unwrap();
    assert_eq!(reqs.len(), 120, "14 added, 14 changed, 60 recalls, 31 searches and the one that waits");
    let wait = reqs.iter().find(|r| r.note.as_deref() == Some(waiting.as_str())).expect("the waiting write's row");
    assert!(wait.unverified, "{wait:?}");
    let of = |via: &str| reqs.iter().filter(|r| r.via == via && r.id != wait.id).collect::<Vec<_>>();
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    let top = |vcx: &mut VisualTestContext, sel: String| vcx.debug_bounds(sel.clone().leak()).unwrap_or_else(|| panic!("{sel} drawn")).top();
    // The default view: five rows for the 120 requests, each fold named for its newest request and saying its count.
    let mut folds = Vec::new();
    for (via, n) in [("update", 14), ("write", 14), ("turn", 60), ("search", 31)] {
        let rows = of(via);
        assert_eq!(rows.len(), n, "{via}");
        assert!(drawn(&mut vcx, format!("memory-fold-{}:{n}", rows[0].id)), "{n} {via} requests fold into one row");
        folds.push(top(&mut vcx, format!("memory-fold-{}", rows[0].id)));
    }
    assert_eq!(reqs.iter().filter(|r| drawn(&mut vcx, format!("memory-fold-{}", r.id))).count(), 4, "four folded rows");
    assert_eq!(reqs.iter().filter(|r| drawn(&mut vcx, format!("memory-request-{}", r.id))).count(), 1, "one request on its own row");
    assert!(drawn(&mut vcx, format!("memory-request-{}-waiting", wait.id)), "the note that waits says so on its row");
    let first = top(&mut vcx, format!("memory-request-{}", wait.id));
    assert!(folds.iter().all(|t| first < *t), "what waits for the person stands first: {first:?} before {folds:?}");
    // Pressing a fold opens the list of every request in it; a line opens that request's details.
    let changed = of("update");
    click(&mut vcx, format!("memory-fold-{}", changed[0].id).leak());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-fold-card".into()), "the fold's list");
    for r in &changed {
        assert!(drawn(&mut vcx, format!("memory-fold-line-{}", r.id)), "the list has request {}", r.id);
    }
    click(&mut vcx, format!("memory-fold-line-{}", changed[0].id).leak());
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "memory-request-card".into()) && drawn(&mut vcx, "memory-request-before".into()), "that change's details");
    click(&mut vcx, "memory-request-close");
    draw(&mut vcx);
    // A filter shows everything it matches, unfolded: Changed lists the 14 changes.
    pick(&mut vcx, "memory-requests-action", 4);
    draw(&mut vcx);
    assert_eq!(changed.iter().filter(|r| drawn(&mut vcx, format!("memory-request-{}", r.id))).count(), 14, "every change on its own row");
    assert_eq!(reqs.iter().filter(|r| drawn(&mut vcx, format!("memory-fold-{}", r.id))).count(), 0, "nothing folded under a filter");
}

/// At the smallest window and at 720 points, at Default and at Large text, the Requests page fits its window: the
/// page's column, the part's switch and filters, the card and every row end inside it, so nothing is cut off and the
/// page never scrolls sideways. A row there stacks its facts on two lines and keeps its action; at full width the
/// table keeps its columns.
#[gpui::test]
fn the_requests_page_fits_a_narrow_window(cx: &mut TestAppContext) {
    use nova_data::sequence_core::memlayers::{Asker, Who};
    use nova_kit::typeface::TextSize;
    let api = boot(cx, "memory-page-narrow");
    let ws = northwind(&api);
    let (mira, odin) = (hire(cx, &api, "Mira"), hire(cx, &api, "Odin"));
    seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    let thread = dm(&api, &mira, &ws, None);
    {
        let s = api.store.lock().unwrap();
        s.mem_recall_turn("which package manager, pnpm or npm", 24_000, thread, None).unwrap();
        let chat = s.create_thread_as("Release prep for the spring launch", "claude", None, "chat", None).unwrap();
        let who = Who::Person(real::ME.into());
        s.mem_search_as(&Asker::of(&who, Some(&odin)), Some(chat), &who, &Default::default(), "pnpm", |_| true, 5).unwrap();
        s.mem_remember_scoped(thread, "personal", "deploy window", "Deploys go out on Tuesdays after the release checklist is green.", None, "run-n1").unwrap();
    }
    let reqs = api.store.lock().unwrap().mem_requests(10).unwrap();
    assert_eq!(reqs.len(), 3);
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    let at = |vcx: &mut VisualTestContext, sel: String| vcx.debug_bounds(sel.clone().leak()).unwrap_or_else(|| panic!("{sel} drawn"));
    for size in [TextSize::Default, TextSize::Large] {
        vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
        for w in [nova_kit::units::WINDOW_MIN_W, 720.] {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(964.)));
            draw(&mut vcx);
            draw(&mut vcx);
            let edge = gpui::px(w);
            let mut inside = vec!["home-page-column".to_string(), "memory-part".into(), "memory-part-count".into(), "memory-requests".into()];
            for r in &reqs {
                inside.push(format!("memory-request-{}", r.id));
                inside.push(format!("memory-request-{}-action:{}", r.id, r.via));
            }
            for sel in inside {
                let b = at(&mut vcx, sel.clone());
                assert!(b.right() <= edge, "{size:?} at {w}: {sel} ends inside the window: {b:?}");
            }
            assert!(!drawn(&mut vcx, "table-head-where".into()), "{size:?} at {w}: no column heads, the rows stack");
        }
    }
    vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(964.)));
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "table-head-where".into()), "at full width the table keeps its columns");
}

/// At the smallest window and at 720 points, at Default and at Large text, with the Windows caption buttons and with
/// the Mac's traffic lights: Home's view switch in the top bar stays whole and clear of the window's controls, and
/// Memory's Overview, Notes and Graph fit their window as Requests does: the page's column and what it holds end inside
/// it, so nothing is cut off and no part scrolls sideways.
#[gpui::test]
fn the_top_bar_and_every_memory_part_fit_a_narrow_window(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    let api = boot(cx, "memory-page-narrow-parts");
    let ws = northwind(&api);
    seed(&api, real::ME, None, "Use pnpm, never npm, in the web repos.");
    seed(&api, real::ME, Some(&ws), "Deploys go out on Tuesdays after the release checklist is green.");
    for chrome in [Chrome::Win, Chrome::Mac] {
        let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(nova_shell::sidebar::memory(), chrome));
        let mut vcx = vcx.clone();
        for size in [TextSize::Default, TextSize::Large] {
            vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
            for w in [nova_kit::units::WINDOW_MIN_W, 720.] {
                vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(964.)));
                for part in 0..4 {
                    vcx.update(|_, cx| show_part(part, cx));
                    draw(&mut vcx);
                    draw(&mut vcx);
                    let switch = vcx.debug_bounds("home-view").unwrap_or_else(|| panic!("{chrome:?} {size:?} at {w}: the view switch"));
                    let room = vcx.debug_bounds("header-title").expect("the title's place");
                    let controls = gpui::px(w - chrome.header_right_inset());
                    assert!(switch.left() >= room.left() && switch.right() <= room.right() && switch.right() <= controls, "{chrome:?} {size:?} at {w}, part {part}: the view switch stands whole, clear of the window's controls: {switch:?} in {room:?}");
                    let edge = gpui::px(w);
                    let parts: &[&str] = &["home-page-column", "memory-part", "memory-chart-card", "memory-stats", "memory-recent", "memory-access-card", "memory-dream-line", "memory-sides", "memory-notes", "memory-graph", "memory-requests"];
                    for &sel in parts {
                        if let Some(b) = vcx.debug_bounds(sel) {
                            assert!(b.right() <= edge, "{chrome:?} {size:?} at {w}, part {part}: {sel} ends inside the window: {b:?}");
                        }
                    }
                }
            }
        }
        vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    }
    // Home draws the same switch, whole at the smallest window. With the sidebar at its widest there, the words would
    // not fit even close together: the switch is a menu naming the open view, still clear of the window's controls.
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Win));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(964.)));
    let clear = |vcx: &mut VisualTestContext, what: &str| {
        let switch = vcx.debug_bounds("home-view").unwrap_or_else(|| panic!("{what}: the view switch"));
        let room = vcx.debug_bounds("header-title").expect("the title's place");
        assert!(switch.left() >= room.left() && switch.right() <= room.right(), "{what}: the switch stands whole in the bar: {switch:?} in {room:?}");
    };
    for size in [TextSize::Default, TextSize::Large] {
        vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
        draw(&mut vcx);
        draw(&mut vcx);
        assert!(drawn(&mut vcx, "home-view-seg3".into()), "{size:?}: Home's four views stand as a switch");
        clear(&mut vcx, &format!("Home, {size:?}"));
    }
    nova_kit::units::set_sidebar_w(nova_kit::units::SIDEBAR_MAX_W);
    draw(&mut vcx);
    draw(&mut vcx);
    assert!(drawn(&mut vcx, "home-view-menu".into()) && !drawn(&mut vcx, "home-view-seg0".into()), "the widest sidebar: the views are a menu");
    clear(&mut vcx, "Home beside the widest sidebar");
}

/// Gmail into memory on the person's own store. With no server that has Gmail's tools, Import's From Gmail card
/// offers Tools. An import's notes are listed by its one row in Requests: Imported, from Gmail, and each note opens.
#[gpui::test]
fn a_gmail_import_is_a_requests_row_from_gmail_and_its_notes_open(cx: &mut TestAppContext) {
    use nova_data::seq_shell::gmail_import::{self, Mail};
    let api = boot(cx, "memory-page-gmail");
    let mail = |id: &str, subject: &str, body: &str| Mail {
        id: id.into(),
        from: "Rosa Vint <rosa@harbor-labs.example>".into(),
        subject: subject.into(),
        date: "2026-11-30T09:00:00Z".into(),
        body: body.into(),
        url: format!("https://mail.example/#all/{id}"),
    };
    let mails = [mail("t-1", "Launch date", "We moved the launch to April 14."), mail("t-2", "Invoices", "Send invoices to finance from May.")];
    let done = gmail_import::write(&api.store.lock().unwrap(), "label:Clients", &mails, 0).unwrap();
    assert_eq!((done.added, done.kept), (2, 0));
    let row = api.store.lock().unwrap().mem_requests(1).unwrap().remove(0);
    assert_eq!((row.via.as_str(), row.place.as_deref(), row.notes.len()), ("import", Some("Gmail"), 2));
    let (_import, icx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("import".into()), Chrome::Mac));
    let mut icx = icx.clone();
    icx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
    draw(&mut icx);
    assert!(drawn(&mut icx, "import-gmail".into()) && drawn(&mut icx, "import-gmail-connect".into()), "no Gmail server: the card offers Tools");
    assert!(!drawn(&mut icx, "import-gmail-pick".into()), "and nothing to pick");
    cx.update(|cx| show_part(3, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
    draw(&mut vcx);
    assert!(drawn(&mut vcx, format!("memory-request-{}-action:import", row.id)), "the import's row");
    click(&mut vcx, format!("memory-request-{}", row.id).leak());
    draw(&mut vcx);
    for uid in &row.notes {
        assert!(drawn(&mut vcx, format!("memory-request-note-{uid}")), "its note {uid}");
    }
    click(&mut vcx, format!("memory-request-note-{}", row.notes[0]).leak());
    draw(&mut vcx);
    assert_eq!(vcx.update(|_, cx| cx.global_mut::<Ui>().memory_note.clone()), Some(row.notes[0].clone()), "the note opens from the row");
}

/// A chat of the person (Mira) and one Pilot (Rook): its thread, and an exchange the cheap model's scripted answer
/// `raw` turns into facts (`memfacts`). The fact's chat line and its uid.
fn learned(api: &Api, t: Option<i64>, said: &str, raw: &str) -> (i64, i64, String) {
    use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
    let s = api.store.lock().unwrap();
    let t = t.unwrap_or_else(|| {
        let t = s.create_thread("Meal kit", "claude", None).unwrap();
        let chat = nova_data::sequence_core::groupchat::chat_id_of(t);
        s.create_chat(&chat, "Meal kit").unwrap();
        s.add_chat_member(&chat, &ChatMember::person("me", "Mira")).unwrap();
        s.add_chat_member(&chat, &ChatMember::agent("rook", "Rook", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        t
    });
    let line = s.add_message_by(t, "user", "text", said, Some("me")).unwrap();
    s.add_message_by(t, "assistant", "text", "Noted.", Some("rook")).unwrap();
    let ask = s.mem_facts_ask(t).unwrap().expect("the exchange is read");
    let got = s.mem_facts_apply(&ask, raw).unwrap();
    let e = got.added.first().or(got.updated.first()).expect("a fact").clone();
    (t, line, e.uid)
}

/// The Overview open on the person's data, at a size that shows every section.
fn overview(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(|cx| show_part(0, cx));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
    let mut vcx = vcx.clone();
    vcx.simulate_resize(gpui::size(px(1404.), px(1200.)));
    draw(&mut vcx);
    vcx
}

/// Memory holds facts worked out from a chat (`memfacts`): a fact is a Recent notes row that says under its words what
/// it is, the chat it came from and the Pilot of that exchange, and its sheet says its type and opens that chat at the
/// line it came from. The chat's own lines are no row at all.
#[gpui::test]
fn a_fact_from_a_chat_is_a_recent_row_with_its_type_and_chat(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-facts");
    let (t, line, uid) = learned(&api, None, "We decided to ship the planner in March.", "project | Planner launch | The planner ships in March. | 1");
    let mut vcx = overview(cx);
    assert!(drawn(&mut vcx, format!("memory-recent-{uid}")) && drawn(&mut vcx, "memory-recent-row-0".into()), "the fact is the first recent row");
    let rows = vcx.update(|_, cx| cx.global_mut::<Ui>().memory().map(|m| m.notes).unwrap_or_default());
    assert_eq!(rows.len(), 1, "one fact, no copied line: {:?}", rows.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    assert!(drawn(&mut vcx, format!("memory-recent-{uid}-detail")), "what it is and where it came from stand beside its words");
    assert_eq!(nova_scenes::pages::memory::note_line(&rows[0], "You"), "Project, # Meal kit, Rook");
    click(&mut vcx, format!("memory-recent-{uid}").leak());
    draw(&mut vcx);
    assert!(vcx.debug_bounds("memory-item-type").is_some(), "the sheet says its type");
    assert!(vcx.debug_bounds("memory-item-source").is_some(), "and the chat it came from");
    // The chat talked on long after: opened at its end, the fact's line would be far above the screen.
    {
        let s = api.store.lock().unwrap();
        for n in 0..80 {
            s.add_message_by(t, "user", "text", &format!("Later line {n}."), Some("me")).unwrap();
        }
    }
    click(&mut vcx, "memory-item-source");
    draw(&mut vcx);
    // Its line is among the chat's first rows (a day's divider may stand above it).
    let at = ["msg-text-0", "msg-text-1", "msg-text-2"].into_iter().find_map(|sel| vcx.debug_bounds(sel)).map(|b| f32::from(b.top()));
    assert!(at.is_some_and(|y| (0. ..1200.).contains(&y)), "the chat opens at the line the fact came from (line {line}): {at:?}");
    assert!(vcx.update(|_, cx| cx.try_global::<nova_scenes::chat::view::Landing>().is_none()), "it lands once");
}

/// A fact the next exchange changed is one row, in its newest words; a page with no facts and no notes says so in one
/// plain sentence.
#[gpui::test]
fn an_updated_fact_is_one_recent_row_in_its_newest_words(cx: &mut TestAppContext) {
    let api = boot(cx, "memory-page-fact-updated");
    {
        let mut vcx = overview(cx);
        assert!(drawn(&mut vcx, "memory-recent-none".into()), "no facts yet: one plain line");
    }
    let (t, _, first) = learned(&api, None, "The planner ships in March.", "project | Planner launch | The planner ships in March. | 1");
    let (_, _, now) = learned(&api, Some(t), "Actually the planner moves to April.", "project | Planner launch | The planner ships in April, a month later than planned. | 1");
    cx.update(|cx| cx.global_mut::<Ui>().memory_stale());
    let mut vcx = overview(cx);
    let rows = vcx.update(|_, cx| cx.global_mut::<Ui>().memory().map(|m| m.notes).unwrap_or_default());
    assert_eq!(rows.iter().map(|n| n.text.to_string()).collect::<Vec<_>>(), vec!["The planner ships in April, a month later than planned.".to_string()]);
    assert!(drawn(&mut vcx, format!("memory-recent-{now}")), "the newest words are the row");
    assert!(first == now || !drawn(&mut vcx, format!("memory-recent-{first}")), "the older words are no row");
}

/// A fact synced from another of the person's computers names that computer's line (`fact:<message id>:<Pilot>`), which
/// is no line of the chat here: its From opens the chat as before, at its end with its lines showing, and sets no
/// landing that would open it empty or at the wrong line.
#[gpui::test]
fn a_facts_line_from_another_computer_opens_its_chat_at_the_end(cx: &mut TestAppContext) {
    use nova_data::sequence_core::memlayers::{Layer, MemOpts, Origin, Place, Who};
    let api = boot(cx, "memory-page-fact-synced");
    let (t, _, _) = learned(&api, None, "We decided the pantry list syncs.", "project | Pantry list | The pantry list syncs. | 1");
    let uid = {
        let s = api.store.lock().unwrap();
        for n in 0..80 {
            s.add_message_by(t, "user", "text", &format!("Later line {n}."), Some("me")).unwrap();
        }
        let opts = MemOpts {
            kind: "project".into(),
            source: "fact:999999:Rook".into(),
            topic: "Planner launch".into(),
            origin: Origin { anchor: None, kind: "chat".into(), reference: t.to_string(), label: "# Meal kit".into() },
            ..Default::default()
        };
        s.mem_remember(&Who::Person("me".into()), &Place::default(), Layer::Person, "The planner ships in March.", &opts).unwrap().uid
    };
    let mut vcx = overview(cx);
    click(&mut vcx, format!("memory-recent-{uid}").leak());
    draw(&mut vcx);
    click(&mut vcx, "memory-item-source");
    draw(&mut vcx);
    let shown = (0..200).filter(|i| drawn(&mut vcx, format!("msg-row-{i}"))).count();
    assert!(shown > 0, "the chat opens with its lines showing");
}
