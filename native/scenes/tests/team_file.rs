//! Settings > Pilots, Export team and Import team (docs/TEAM-FILE.md). Every file is a stranger's input written by the
//! test into a folder it owns; the store is a throwaway profile. Every key below is an obviously fake test value.

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teamfile::{self, say};
use nova_data::sequence_core::teammates::Draft;
use nova_data::serde_json::{json, Value};
use nova_data::Api;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::pages::settings::team_file;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FAKE_KEY: &str = "sk-test-0000000000000000";

/// A folder the test owns, gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("nova-team-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }

    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn pilot(api: &Api, name: &str) -> String {
    api.pilot_create(&Draft { name: name.into(), agent: "claude".into(), ..Default::default() }).unwrap().id
}

/// The Pilots page in the Settings sheet, as the app opens it, in a window `w` wide.
fn page(cx: &mut TestAppContext, w: f32) -> (Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let (nova, vcx) = cx.add_window_view(|_, _| {
        let mut n = Nova::new(Route::SettingsPage("pilots".into()), Chrome::Mac);
        n.settings_sheet = true;
        n
    });
    vcx.simulate_resize(size(px(w), px(nova_kit::units::WINDOW_H)));
    vcx.update(|w, _| w.activate_window());
    draw(vcx);
    (nova, vcx)
}

fn draw(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        vcx.run_until_parked();
    }
    nova_kit::motion::run_out();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

/// Every word a frame draws.
fn words(vcx: &mut VisualTestContext) -> Vec<String> {
    let ((), w) = nova_kit::typeface::words_in(|| {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        })
    });
    w.into_iter().map(|s| s.to_string()).collect()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = vcx.debug_bounds(leak(sel.into())).unwrap_or_else(|| panic!("{sel} drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
    draw(vcx);
}

/// Import team with `path` picked in the open dialog.
fn import(vcx: &mut VisualTestContext, path: &Path) {
    click(vcx, "import-team");
    assert!(vcx.did_prompt_for_paths(), "Import team asks for a file");
    let p = path.to_path_buf();
    vcx.simulate_path_prompt_response(move |o| {
        assert!(o.files && !o.directories && !o.multiple, "one file");
        Some(vec![p])
    });
    vcx.run_until_parked();
    draw(vcx);
}

/// Export team with `path` picked in the save dialog.
fn export(vcx: &mut VisualTestContext, path: &Path) {
    click(vcx, "export-team");
    let p = path.to_path_buf();
    vcx.simulate_new_path_selection(move |_| Some(p));
    vcx.run_until_parked();
    draw(vcx);
}

/// The Pilots' ids and the channels' titles the store holds.
fn world(api: &Api) -> (Vec<String>, Vec<String>) {
    let s = api.store.lock().unwrap();
    let mut p: Vec<String> = s.teammates().unwrap().into_iter().map(|t| t.id).collect();
    let mut c: Vec<String> = s.threads().unwrap().into_iter().filter(|t| t.kind == "project" && t.parent_id.is_none() && !t.archived).map(|t| t.title).collect();
    p.sort();
    c.sort();
    (p, c)
}

fn team(pilots: Vec<Value>, channels: Vec<Value>) -> String {
    json!({ "nova_team": 1, "name": "Studio", "pilots": pilots, "channels": channels }).to_string()
}

fn long_instructions() -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 600 {
        s.push_str(&format!("Step {i} cites its source. "));
        i += 1;
    }
    s.truncate(597);
    s + "END"
}

/// A team of three: Scout (taken here, so it comes in as Scout-2) with long instructions and a routine, Bo on a model
/// this computer cannot run, and Ana with a connector's tool this profile does not have.
fn three() -> String {
    team(
        vec![
            json!({ "name": "Ana", "role": "Writer", "job": "Drafts the launch notes.", "agent": "claude", "tools": ["Read", "mcp__linear__create_issue"] }),
            json!({ "name": "Bo", "agent": "claude", "model": "no-such-model" }),
            json!({ "name": "Scout", "agent": "claude", "instructions": long_instructions(), "routine": { "prompt": "Check the news.", "every_minutes": 60, "paused": true } }),
        ],
        vec![json!({ "name": "Launch", "pilots": ["Ana", "Scout"] })],
    )
}

fn sheet_open(vcx: &mut VisualTestContext) -> bool {
    vcx.debug_bounds("team-sheet").is_some()
}

/// Cancel and closing the sheet write nothing; Import (the control) writes the Pilots and the channel.
#[gpui::test]
fn cancel_and_close_write_nothing_and_import_writes_the_team(cx: &mut TestAppContext) {
    let api = boot(cx, "team-cancel");
    pilot(&api, "Scout");
    let dir = Folder::new("cancel");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    let before = world(&api);
    import(vcx, &file);
    assert!(sheet_open(vcx), "the sheet opens on a good file");
    click(vcx, "team-import-no");
    assert!(!sheet_open(vcx), "Cancel closes the sheet");
    assert_eq!(world(&api), before, "Cancel writes nothing");
    import(vcx, &file);
    assert!(sheet_open(vcx));
    vcx.simulate_keystrokes("escape");
    draw(vcx);
    assert!(!sheet_open(vcx), "Escape closes the sheet");
    assert_eq!(world(&api), before, "closing writes nothing");
    import(vcx, &file);
    click(vcx, "team-import-yes");
    assert!(!sheet_open(vcx), "Import closes the sheet");
    let (pilots, channels) = world(&api);
    assert_eq!(pilots.len(), before.0.len() + 3, "the three Pilots came in: {pilots:?}");
    assert_eq!(channels.len(), before.1.len() + 1, "and the channel: {channels:?}");
    assert_eq!(dir.names(), ["Studio.nova-team.json"], "import writes nothing into the folder");
}

/// A taken name comes in renamed and the sheet says the new one; 600 characters of instructions are drawn whole at the
/// narrowest window, after scrolling them into view.
#[gpui::test]
fn a_renamed_pilot_shows_its_new_name_and_long_instructions_read_whole_at_720(cx: &mut TestAppContext) {
    let api = boot(cx, "team-rename");
    pilot(&api, "Scout");
    let dir = Folder::new("rename");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, 720.);
    import(vcx, &file);
    assert!(sheet_open(vcx));
    let said = words(vcx);
    assert!(said.iter().any(|w| w == "Scout-2"), "the name it gets: {said:?}");
    assert!(said.iter().any(|w| w == &team_file::renamed("Scout")), "and the name in the file: {said:?}");
    let text = long_instructions();
    assert!(text.chars().count() >= 600);
    let sel = "team-pilot-2-instructions";
    // What the sheet shows of its body: under the sheet's top, over its foot.
    let seen = |vcx: &mut VisualTestContext| (vcx.debug_bounds("team-sheet").expect("the sheet").top(), vcx.debug_bounds("team-import-yes").expect("its foot").top());
    for _ in 0..40 {
        let b = vcx.debug_bounds(sel).expect("the instructions are drawn");
        if b.bottom() <= seen(vcx).1 {
            break;
        }
        // Scrolled from the middle of what the sheet shows of its body: the instructions may start below it.
        let (top, foot) = seen(vcx);
        let at = gpui::point(b.center().x, (top + foot) / 2.);
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-120.))), ..Default::default() });
        draw(vcx);
    }
    let b = vcx.debug_bounds(sel).unwrap();
    let (top, foot) = seen(vcx);
    assert!(b.top() >= top && b.bottom() <= foot, "scrolled whole into view: {b:?} between {top:?} and {foot:?}");
    assert!(f32::from(b.size.width) < 720., "drawn in the narrowest window");
    let role = nova_kit::typeface::Role::BODY;
    let lines = vcx.update(|w, _| nova_kit::typeface::wrapped_lines(&text, role, f32::from(b.size.width), w));
    assert!(lines >= 4, "600 characters wrap over several lines ({lines})");
    let tall = lines as f32 * nova_kit::typeface::line_of(role);
    assert!(f32::from(b.size.height) >= tall - 0.5, "every line is drawn: {} of {tall}", f32::from(b.size.height));
    assert!(words(vcx).iter().any(|w| w == &text), "the instructions whole, never cut");
}

/// Import, then the sidebar: the new channel and the new Pilots are there without a restart.
#[gpui::test]
fn an_import_shows_in_the_sidebar_without_a_restart(cx: &mut TestAppContext) {
    let api = boot(cx, "team-sidebar");
    let dir = Folder::new("sidebar");
    let file = dir.file("Studio.nova-team.json", three());
    let (nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    let rows = |vcx: &mut VisualTestContext| vcx.update(|_, cx| nova.read(cx).row_order(cx));
    let channel = |api: &Api| api.store.lock().unwrap().threads().unwrap().into_iter().find(|t| t.title == "Launch" && t.kind == "project").map(|t| t.id);
    assert_eq!(channel(&api), None);
    let before = rows(vcx);
    import(vcx, &file);
    click(vcx, "team-import-yes");
    let id = channel(&api).expect("the channel came in");
    let key = nova_scenes::real::thread_key(id);
    let after = rows(vcx);
    assert!(!before.iter().any(|r| matches!(r, Route::Channel(k) if k.as_ref() == key)), "control: not listed before");
    assert!(after.iter().any(|r| matches!(r, Route::Channel(k) if k.as_ref() == key)), "the channel is in the sidebar: {after:?}");
    let dms = after.iter().filter(|r| matches!(r, Route::Dm(_))).count() - before.iter().filter(|r| matches!(r, Route::Dm(_))).count();
    assert_eq!(dms, 3, "the three Pilots are in the sidebar: {after:?}");
}

/// A file with a key, a `command` field, one too large and one that is not UTF-8: the core's sentence, no sheet, and
/// the store and the folder as they were. A good file (the control) opens the sheet.
#[gpui::test]
fn a_refused_file_says_its_sentence_and_writes_nothing(cx: &mut TestAppContext) {
    let api = boot(cx, "team-refused");
    pilot(&api, "Scout");
    let dir = Folder::new("refused");
    let one = |extra: Value| {
        let mut p = json!({ "name": "Ana", "agent": "claude" });
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        team(vec![p], vec![])
    };
    let mut big = one(json!({})).into_bytes();
    big.extend(std::iter::repeat_n(b' ', teamfile::MAX_BYTES));
    let cases = [
        ("key.nova-team.json", one(json!({ "instructions": format!("Use {FAKE_KEY}.") })).into_bytes(), say::key("Ana's instructions")),
        ("command.nova-team.json", one(json!({ "command": "rm" })).into_bytes(), say::runnable("command")),
        ("big.nova-team.json", big, say::TOO_BIG.to_string()),
        ("latin.nova-team.json", b"{\"nova_team\":1,\"name\":\"Caf\xe9\",\"pilots\":[]}".to_vec(), say::NOT_A_TEAM.to_string()),
    ];
    let paths: Vec<(PathBuf, String)> = cases.into_iter().map(|(n, b, s)| (dir.file(n, b), s)).collect();
    let good = dir.file("good.nova-team.json", one(json!({})));
    let listing = dir.names();
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    let before = world(&api);
    for (path, sentence) in &paths {
        import(vcx, path);
        assert!(!sheet_open(vcx), "{path:?}: no sheet");
        assert!(vcx.debug_bounds("team-said").is_some(), "{path:?}: the sentence is drawn");
        let said = words(vcx);
        assert!(said.iter().any(|w| w == sentence), "{path:?}: says {sentence:?}: {said:?}");
        assert_eq!(world(&api), before, "{path:?}: the store is as it was");
        assert_eq!(dir.names(), listing, "{path:?}: the folder is as it was");
    }
    import(vcx, &good);
    assert!(sheet_open(vcx), "control: a good file opens the sheet");
    assert!(vcx.debug_bounds("team-said").is_none(), "and the old sentence is gone");
}

/// Export writes the file through a .part it renames; a team the core refuses leaves no file and no .part.
#[gpui::test]
fn export_writes_one_file_and_a_refused_one_leaves_nothing(cx: &mut TestAppContext) {
    let api = boot(cx, "team-export");
    let id = pilot(&api, "Scout");
    let dir = Folder::new("export");
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    let path = dir.0.join("Studio.nova-team.json");
    export(vcx, &path);
    assert_eq!(dir.names(), ["Studio.nova-team.json"], "one file, no .part");
    let file = teamfile::read(&std::fs::read_to_string(&path).unwrap()).expect("it reads back");
    assert_eq!(file.name, "Studio", "named for the file");
    assert!(vcx.debug_bounds("team-said").is_none());
    std::fs::remove_file(&path).unwrap();
    api.pilot_set(&id, &json!({ "instructions": format!("Use {FAKE_KEY}.") })).unwrap();
    export(vcx, &path);
    assert!(dir.names().is_empty(), "no file and no .part: {:?}", dir.names());
    let said = words(vcx);
    assert!(said.iter().any(|w| w == &say::key("Scout's instructions")), "the core's sentence: {said:?}");
}

/// The file changed on disk after the sheet opened: Import writes what the sheet showed.
#[gpui::test]
fn a_file_changed_on_disk_imports_what_the_sheet_showed(cx: &mut TestAppContext) {
    let api = boot(cx, "team-changed-file");
    let dir = Folder::new("changed-file");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    import(vcx, &file);
    std::fs::write(&file, team(vec![json!({ "name": "Zed", "agent": "claude" })], vec![])).unwrap();
    click(vcx, "team-import-yes");
    let names: Vec<String> = api.store.lock().unwrap().teammates().unwrap().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"Ana".to_string()) && names.contains(&"Scout".to_string()), "the sheet's team: {names:?}");
    assert!(!names.contains(&"Zed".to_string()), "never the file as it is now");
}

/// The profile changed while the sheet was open: the core's sentence on the sheet and nothing written.
#[gpui::test]
fn a_profile_changed_while_the_sheet_was_open_writes_nothing(cx: &mut TestAppContext) {
    let api = boot(cx, "team-changed-profile");
    let dir = Folder::new("changed-profile");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    import(vcx, &file);
    pilot(&api, "Scout");
    let before = world(&api);
    click(vcx, "team-import-yes");
    assert_eq!(world(&api), before, "nothing written");
    assert!(sheet_open(vcx), "the sheet stays to say why");
    let said = words(vcx);
    assert!(said.iter().any(|w| w == say::CHANGED), "the core's sentence: {said:?}");
}

/// Every sentence a person can read on the sheet, for the team of three.
#[gpui::test]
fn the_sheet_says_each_pilot_the_notes_and_each_left_out_tool(cx: &mut TestAppContext) {
    let api = boot(cx, "team-sentences");
    pilot(&api, "Scout");
    let dir = Folder::new("sentences");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    import(vcx, &file);
    let said = words(vcx);
    let has = |s: &str| said.iter().any(|w| w == s);
    let plan = api.team_plan(&file, &dir.0).unwrap();
    let notes = plan.notes();
    assert_eq!(notes, [say::LEFT_OUT.to_string(), say::dropped(1), say::PAUSED.into(), say::defaulted(&["Bo".into()])], "the core's notes for this team");
    let at: Vec<usize> = notes.iter().map(|n| said.iter().position(|w| w == n).unwrap_or_else(|| panic!("{n:?} drawn: {said:?}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "in the core's order: {at:?}");
    assert!(has(&team_file::left_out("Ana", "mcp__linear__create_issue")), "each left-out tool with its Pilot: {said:?}");
    assert!(has(team_file::TITLE), "the sheet's title");
    assert!(has(&team_file::team_name("Studio")), "the team's name: {said:?}");
    // What differs from the file is read before any Pilot: the notes and the left-out tools sit above the first one.
    let notes = vcx.debug_bounds("team-notes").expect("the notes");
    let first = vcx.debug_bounds("team-pilot-0").expect("the first Pilot");
    assert!(notes.bottom() <= first.top(), "the notes above the Pilots: {notes:?} and {first:?}");
    for (head, i) in [(team_file::JOB, 0), (team_file::INSTRUCTIONS, 2), (team_file::ROUTINE, 2), (team_file::TOOLS, 0)] {
        assert!(has(head), "pilot {i}: {head}");
    }
    assert!(has("Drafts the launch notes.") && has("Check the news."), "the job and the routine prompt whole");
    assert!(has(team_file::PAUSED_TAG), "the routine reads as paused");
    assert!(has("Read") && !has("Read, mcp__linear__create_issue"), "Ana's list as it comes in");
    assert!(has(team_file::NO_LIST), "a Pilot with no list says none");
    assert!(has(&team_file::channel_line(&["Ana", "Scout-2"])), "the channel with its Pilots by the names they get");
    assert!(has(team_file::CHANNELS) && has("Launch"));
    // The changed-profile sentence is the core's (a_profile_changed_while_the_sheet_was_open_writes_nothing); a refused
    // file's are (a_refused_file_says_its_sentence_and_writes_nothing).
}

/// Every field a team file carries into a Pilot that changes what it does, says or runs on is drawn on the sheet
/// before Import. The keys come from the core's table (`teamfile::FIELDS`); a carried-in key this test does not set
/// fails it, so a field added later is drawn or the test says which one is missing.
#[gpui::test]
fn every_field_a_pilot_brings_is_on_the_sheet(cx: &mut TestAppContext) {
    use nova_data::sequence_core::teamfile::{Carry, FIELDS};
    // Looks only: what the Pilot's mark looks like in the sidebar, not what it does, says or runs on.
    const LOOKS: [&str; 2] = ["color", "head"];
    let skill = nova_data::sequence_core::skills::BUILTIN[0].0;
    let agent = nova_scenes::pages::settings::real::agent_name("claude");
    let mut ana = json!({ "agent": "claude", "routine": { "paused": true }, "voice": {} });
    let mut bo = json!({ "name": "Bo", "agent": "claude", "routine": { "prompt": "Ring the bell.", "paused": true, "at": {} } });
    let mut want: Vec<(&str, String)> = vec![];
    for (key, carry, _) in FIELDS {
        // A parent is set through its carried-in children; one whose children are all carried out is checked itself.
        let parent = FIELDS.iter().any(|(k, c, _)| *c == Carry::In && k.starts_with(&format!("{key}.")));
        if carry != Carry::In || parent || LOOKS.contains(&key) {
            continue;
        }
        let (into, at, value, shown): (&mut Value, &[&str], Value, String) = match key {
            "name" => (&mut ana, &[], json!("Ana"), "Ana".into()),
            "role" => (&mut ana, &[], json!("Cartographer"), "Cartographer".into()),
            "job" => (&mut ana, &[], json!("Maps the coast."), "Maps the coast.".into()),
            "agent" => (&mut ana, &[], json!("claude"), agent.clone()),
            "model" => (&mut ana, &[], json!("sonnet"), "sonnet".into()),
            "effort" => (&mut ana, &[], json!("high"), team_file::effort("high")),
            "routing" => (&mut ana, &[], json!("Questions about tides."), "Questions about tides.".into()),
            "routine.prompt" => (&mut ana, &["routine"], json!("Count the gulls."), "Count the gulls.".into()),
            "routine.every_minutes" => (&mut ana, &["routine"], json!(45), team_file::every(45)),
            "routine.on" => (&mut ana, &["routine"], json!("thread_done"), team_file::wake("thread_done")),
            "routine.at.time" => (&mut bo, &["routine", "at"], json!("07:35"), "07:35".into()),
            "routine.at.weekdays" => (&mut bo, &["routine", "at"], json!([1, 3]), team_file::days(&[1, 3])),
            "tools" => (&mut ana, &[], json!(["Grep"]), "Grep".into()),
            "skills" => (&mut ana, &[], json!([skill]), skill.into()),
            "voice.reply_words" => (&mut ana, &["voice"], json!(120), team_file::reply_words(120)),
            "voice.cite" => (&mut ana, &["voice"], json!(true), team_file::cite(true).into()),
            "voice.asks" => (&mut ana, &["voice"], json!("ask_when_unclear"), team_file::asks("ask_when_unclear")),
            "voice.tone" => (&mut ana, &["voice"], json!(["wry"]), "wry".into()),
            "instructions" => (&mut ana, &[], json!("Log every buoy."), "Log every buoy.".into()),
            "done_when" => (&mut ana, &[], json!("When the chart is inked."), "When the chart is inked.".into()),
            "rules" => (&mut ana, &[], json!(["Never round depths."]), "Never round depths.".into()),
            other => panic!("{other} comes into a Pilot from a team file, and this test does not set it: set it here and draw it on the sheet"),
        };
        let mut o = into;
        for k in at {
            o = o.get_mut(*k).unwrap();
        }
        let last = key.rsplit('.').next().unwrap();
        o.as_object_mut().unwrap().insert(last.into(), value);
        want.push((key, shown));
    }
    assert!(want.len() >= 20, "the table's carried-in keys: {want:?}");
    let api = boot(cx, "team-fields");
    let dir = Folder::new("fields");
    let file = dir.file("Studio.nova-team.json", team(vec![ana, bo], vec![]));
    let plan = api.team_plan(&file, &dir.0).expect("the team plans");
    assert!(plan.defaulted.is_empty() && plan.dropped.is_empty(), "everything comes in as the file says: {:?} {:?}", plan.defaulted, plan.dropped);
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    // The sheet's words: each must be drawn more often with the sheet open than on the page under it.
    let under = words(vcx);
    import(vcx, &file);
    assert!(sheet_open(vcx));
    let said = words(vcx);
    let n = |all: &[String], w: &str| all.iter().filter(|s| s.contains(w)).count();
    let missing: Vec<String> = want.iter().filter(|(_, w)| n(&said, w) <= n(&under, w)).map(|(k, w)| format!("{k} ({w:?})")).collect();
    assert!(missing.is_empty(), "carried in but not on the sheet: {missing:?} in {said:?}");
}

/// Import team asks for one file at a time, and a second pick never stacks a second sheet: two clicks give one dialog
/// and one sheet, and one Cancel leaves nothing over the page.
#[gpui::test]
fn one_file_dialog_and_one_sheet_at_a_time(cx: &mut TestAppContext) {
    let api = boot(cx, "team-one-sheet");
    pilot(&api, "Scout");
    let dir = Folder::new("one-sheet");
    let file = dir.file("Studio.nova-team.json", three());
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    click(vcx, "import-team");
    click(vcx, "import-team");
    let p = file.clone();
    vcx.simulate_path_prompt_response(move |_| Some(vec![p]));
    vcx.run_until_parked();
    draw(vcx);
    assert!(!vcx.did_prompt_for_paths(), "two clicks, one file dialog");
    assert!(sheet_open(vcx), "the sheet opens");
    click(vcx, "team-import-no");
    assert!(!sheet_open(vcx), "one Cancel closes it");
    // Nothing is left over the page: Import team takes the click and asks again.
    click(vcx, "import-team");
    assert!(vcx.did_prompt_for_paths(), "the page takes clicks again");
    vcx.simulate_path_prompt_response(|_| None);
    vcx.run_until_parked();
    // And a second click while the dialog is open asks nothing more.
    click(vcx, "import-team");
    click(vcx, "import-team");
    vcx.simulate_path_prompt_response(|_| None);
    vcx.run_until_parked();
    assert!(!vcx.did_prompt_for_paths(), "one file dialog at a time");
}

/// What differs from the file is said in words, and the file's own words are set apart from the app's: the left-out
/// line says what it is, a Pilot on a default model names that model, a Pilot whose every tool was left out reads
/// differently from one with no list, the team's name sits apart in the subtitle, and a long channel name from the file
/// wraps inside the sheet at the narrowest window.
#[gpui::test]
fn the_sheet_names_what_differs_and_sets_the_files_words_apart(cx: &mut TestAppContext) {
    let _api = boot(cx, "team-words");
    let dir = Folder::new("words");
    let channel = "Where the northern survey team posts every finding it makes this week and the".to_string();
    assert!(channel.chars().count() <= 80);
    let file = dir.file(
        "Studio.nova-team.json",
        team(
            vec![
                json!({ "name": "Ana", "agent": "claude", "tools": ["mcp__linear__create_issue"] }),
                json!({ "name": "Bo", "agent": "claude", "model": "no-such-model" }),
                json!({ "name": "Cy", "agent": "claude" }),
            ],
            vec![json!({ "name": channel, "pilots": ["Ana", "Bo"] })],
        ),
    );
    let (_nova, vcx) = page(cx, 720.);
    import(vcx, &file);
    assert!(sheet_open(vcx));
    let said = words(vcx);
    let has = |s: &str| said.iter().any(|w| w == s);
    assert!(has(&team_file::team_name("Studio")), "the team's name set apart: {said:?}");
    let gone = team_file::left_out("Ana", "mcp__linear__create_issue");
    assert!(has(&gone) && gone.contains("Ana") && gone.contains("does not have"), "the left-out line says what it is: {gone:?}");
    let model = nova_scenes::pages::settings::real::default_model("claude");
    let named = said.iter().filter(|w| *w == model.as_ref()).count();
    assert_eq!(named, 3, "each Pilot's Runs on names the model it gets, Bo's default among them: {model:?} in {said:?}");
    assert_ne!(team_file::NO_TOOLS, team_file::NO_LIST);
    assert!(has(team_file::NO_TOOLS) && has(team_file::NO_LIST), "no tools and no list read apart: {said:?}");
    assert!(!has("(no tool)"), "never the store's placeholder");
    let sheet = vcx.debug_bounds("team-sheet").expect("the sheet");
    let name = vcx.debug_bounds("team-channel-0").expect("the channel's name");
    assert!(name.right() <= sheet.right() && name.left() >= sheet.left(), "the channel's name inside the sheet: {name:?} in {sheet:?}");
    let line = nova_kit::typeface::line_of(nova_kit::typeface::Role::NAME);
    assert!(f32::from(name.size.height) > line * 1.5, "it wraps: {name:?}");
}

/// A file staged for Export team (a scripted run) is taken by Export team alone: Import team still asks for its file,
/// and the staged one is written by the next Export.
#[gpui::test]
fn a_pick_staged_for_export_is_not_taken_by_import(cx: &mut TestAppContext) {
    let api = boot(cx, "team-staged");
    pilot(&api, "Scout");
    let dir = Folder::new("staged");
    let out = dir.0.join("Staged.nova-team.json");
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    team_file::stage_pick(team_file::Picked::Export, out.clone());
    click(vcx, "import-team");
    assert!(vcx.did_prompt_for_paths(), "Import team asks: the staged file is Export's");
    vcx.simulate_path_prompt_response(|_| None);
    vcx.run_until_parked();
    assert!(!sheet_open(vcx) && !out.exists(), "nothing imported, nothing written");
    click(vcx, "export-team");
    assert!(!vcx.did_prompt_for_new_path(), "Export team takes the staged file without asking");
    assert_eq!(dir.names(), ["Staged.nova-team.json"], "written where it was staged");
}

/// Two windows on Settings > Pilots, two files: the sheet opened in the first is over both windows (one overlay layer
/// for the app), so the second cannot open another file's sheet while it is open, and Import, from either window,
/// writes the plan that sheet drew.
#[gpui::test]
fn two_windows_import_the_plan_the_open_sheet_drew(cx: &mut TestAppContext) {
    let api = boot(cx, "team-two-windows");
    let dir = Folder::new("two-windows");
    let x = dir.file("X.nova-team.json", team(vec![json!({ "name": "Xena", "agent": "claude" })], vec![]));
    let y = dir.file("Y.nova-team.json", team(vec![json!({ "name": "Yuri", "agent": "claude" })], vec![]));
    let first = page(cx, nova_kit::units::WINDOW_W).1.update(|w, _| w.window_handle());
    let second = page(cx, nova_kit::units::WINDOW_W).1.update(|w, _| w.window_handle());
    let on = |w: gpui::AnyWindowHandle| {
        let mut v = VisualTestContext::from_window(w, cx);
        v.update(|w, _| w.activate_window());
        draw(&mut v);
        v
    };
    import(&mut on(first), &x);
    let mut two = on(second);
    assert!(sheet_open(&mut two), "the sheet is over the second window too");
    let said = words(&mut two);
    assert!(said.iter().any(|w| w == "Xena"), "and it is X's: {said:?}");
    click(&mut two, "team-import-yes");
    let names = |api: &Api| -> Vec<String> { api.store.lock().unwrap().teammates().unwrap().into_iter().map(|t| t.name).collect() };
    let now = names(&api);
    assert!(now.contains(&"Xena".to_string()) && !now.contains(&"Yuri".to_string()), "the plan the sheet drew: {now:?}");
    assert!(!sheet_open(&mut on(first)) && !sheet_open(&mut on(second)), "and the sheet is gone from both");
    // A sheet open again from the first window: Import team in the second is under it, so a click there asks for no
    // file (it lands on the sheet's backdrop, which closes the sheet and writes nothing).
    import(&mut on(first), &x);
    let mut two = on(second);
    click(&mut two, "import-team");
    assert!(!two.did_prompt_for_paths(), "the second window cannot open {y:?} while a sheet is open");
    assert_eq!(names(&api), now, "nothing written");
}

/// A refused file's sentence stays while the person is on Settings > Pilots, and is gone once they leave the page and
/// come back.
#[gpui::test]
fn a_refused_files_sentence_goes_when_the_person_leaves_the_page(cx: &mut TestAppContext) {
    let _api = boot(cx, "team-said-leave");
    let dir = Folder::new("said-leave");
    let bad = dir.file("command.nova-team.json", team(vec![json!({ "name": "Ana", "agent": "claude", "command": "rm" })], vec![]));
    let (nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    import(vcx, &bad);
    assert!(vcx.debug_bounds("team-said").is_some(), "the sentence is drawn");
    draw(vcx);
    assert!(vcx.debug_bounds("team-said").is_some(), "control: it stays while the person is on the page");
    let go = |vcx: &mut VisualTestContext, to: &str| {
        let to = Route::SettingsPage(to.to_string().into());
        vcx.update(|w, cx| nova.update(cx, |n, cx| n.go_to(to, w, cx)));
        draw(vcx);
    };
    go(vcx, "general");
    go(vcx, "pilots");
    assert!(vcx.debug_bounds("import-team").is_some(), "back on Pilots");
    assert!(vcx.debug_bounds("team-said").is_none(), "the sentence went when the person left");
}

/// The other way round: a file staged for Import team is never written by Export team, which still asks.
#[gpui::test]
fn a_pick_staged_for_import_is_never_written_by_export(cx: &mut TestAppContext) {
    let api = boot(cx, "team-staged-import");
    pilot(&api, "Scout");
    let dir = Folder::new("staged-import");
    let staged = dir.file("Studio.nova-team.json", three());
    let before = std::fs::read(&staged).unwrap();
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    team_file::stage_pick(team_file::Picked::Import, staged.clone());
    click(vcx, "export-team");
    assert!(vcx.did_prompt_for_new_path(), "Export team asks: the staged file is Import's");
    vcx.simulate_new_path_selection(|_| None);
    vcx.run_until_parked();
    assert_eq!(std::fs::read(&staged).unwrap(), before, "the staged file is never written");
    click(vcx, "import-team");
    assert!(!vcx.did_prompt_for_paths(), "Import team takes it without asking");
    assert!(sheet_open(vcx), "and opens its sheet");
}

/// A long Pilot name and its name in the file, each from the file, stay inside the sheet at the narrowest window and
/// Large text, wrapping when they must.
#[gpui::test]
fn a_long_pilot_name_and_its_file_name_stay_inside_the_sheet(cx: &mut TestAppContext) {
    let api = boot(cx, "team-long-name");
    // The widest name the core takes: 32 of its widest letter, with no space to break at.
    let long = "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";
    assert_eq!(long.chars().count(), 32);
    pilot(&api, long);
    cx.update(|cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Large, cx));
    let dir = Folder::new("long-name");
    let file = dir.file("Studio.nova-team.json", team(vec![json!({ "name": long, "agent": "claude" })], vec![]));
    let (_nova, vcx) = page(cx, 720.);
    import(vcx, &file);
    assert!(sheet_open(vcx));
    let said = words(vcx);
    assert!(said.iter().any(|w| w == &team_file::renamed(long)), "the file's name beside the one it gets: {said:?}");
    let sheet = vcx.debug_bounds("team-sheet").expect("the sheet");
    for sel in ["team-pilot-0-name", "team-pilot-0-renamed"] {
        let b = vcx.debug_bounds(leak(sel.into())).unwrap_or_else(|| panic!("{sel} drawn"));
        assert!(b.right() <= sheet.right(), "{sel} inside the sheet: {b:?} in {sheet:?}");
    }
}

/// A renamed Pilot's left-out tool: the line names the Pilot by the file's name, quoted, never the name the app made.
#[gpui::test]
fn the_left_out_line_quotes_only_the_files_words(cx: &mut TestAppContext) {
    let api = boot(cx, "team-left-out-name");
    pilot(&api, "Ana");
    let dir = Folder::new("left-out-name");
    let file = dir.file("Studio.nova-team.json", team(vec![json!({ "name": "Ana", "agent": "claude", "tools": ["Read", "mcp__linear__create_issue"] })], vec![]));
    let (_nova, vcx) = page(cx, nova_kit::units::WINDOW_W);
    import(vcx, &file);
    let said = words(vcx);
    assert!(said.iter().any(|w| w == "Ana-2"), "the name it gets: {said:?}");
    assert!(said.iter().any(|w| w == &team_file::left_out("Ana", "mcp__linear__create_issue")), "the file's name in the line: {said:?}");
    let made = team_file::quoted("Ana-2");
    assert!(!said.iter().any(|w| w.contains(&made)), "never the app's name in quotes: {said:?}");
}
