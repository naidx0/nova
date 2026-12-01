//! The seams between the wiring lanes, on a throwaway store (never the person's folders, never a real agent CLI): a
//! link in a stored thread opens that thread's own surfaces and threads, a child thread row and its breadcrumb read the
//! thread's title, and no top-level page falls back to the scene samples. "Drawn text" is every line the window laid
//! out, recorded by the test's text system.

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, LineLayout, Modifiers, NoopTextSystem,
    PlatformTextSystem, Pixels, RenderGlyphParams, Size, TestAppContext, TestDispatcher, TextRenderingMode, VisualTestContext,
};
use nova_data::Api;
use nova_scenes::chat::data::{DocChip, Item};
use nova_scenes::pages::surfaces::{real_route, Open};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The no-op text system, keeping every line it lays out.
#[derive(Default)]
struct Recorder {
    lines: Mutex<BTreeSet<String>>,
}

impl PlatformTextSystem for Recorder {
    fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
        NoopTextSystem.add_fonts(fonts)
    }
    fn all_font_names(&self) -> Vec<String> {
        NoopTextSystem.all_font_names()
    }
    fn font_id(&self, descriptor: &Font) -> gpui::Result<FontId> {
        NoopTextSystem.font_id(descriptor)
    }
    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        NoopTextSystem.font_metrics(font_id)
    }
    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Bounds<f32>> {
        NoopTextSystem.typographic_bounds(font_id, glyph_id)
    }
    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Size<f32>> {
        NoopTextSystem.advance(font_id, glyph_id)
    }
    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        NoopTextSystem.glyph_for_char(font_id, ch)
    }
    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> gpui::Result<Bounds<DevicePixels>> {
        NoopTextSystem.glyph_raster_bounds(params)
    }
    fn rasterize_glyph(&self, params: &RenderGlyphParams, raster_bounds: Bounds<DevicePixels>) -> gpui::Result<(Size<DevicePixels>, Vec<u8>)> {
        NoopTextSystem.rasterize_glyph(params, raster_bounds)
    }
    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.lines.lock().unwrap().insert(text.to_string());
        NoopTextSystem.layout_line(text, font_size, runs)
    }
    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        NoopTextSystem.recommended_rendering_mode(font_id, font_size)
    }
}

impl Recorder {
    fn drawn(&self) -> BTreeSet<String> {
        self.lines.lock().unwrap().clone()
    }
}

/// A test app on a throwaway store whose text system records what it lays out.
fn app(tag: &str) -> (TestAppContext, Arc<Recorder>, Arc<Api>) {
    let rec = Arc::new(Recorder::default());
    let cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, rec.clone());
    // The back end sends some events from its own runtime's threads: let the test scheduler hear them.
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    (cx, rec, api)
}

/// The longest one wait may take; a whole test takes about a second.
const HANG: Duration = Duration::from_secs(60);

/// Runs `wait`, and fails the test process naming `what` if it has not returned after [`HANG`]: a wait that deadlocked
/// cannot be unwound from its own thread, and a hung test blocks every full run behind it (#760).
fn bounded<T>(what: &str, wait: impl FnOnce() -> T) -> T {
    let (done, rx) = std::sync::mpsc::channel::<()>();
    let what = what.to_string();
    std::thread::spawn(move || {
        if rx.recv_timeout(HANG) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            let _ = writeln!(std::io::stderr(), "real_glue: still waiting for {what} after {HANG:?}; aborting");
            std::process::abort();
        }
    });
    let out = wait();
    drop(done);
    out
}

fn open(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    let what = format!("the first frame of {route:?}");
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Win));
    bounded(&what, || vcx.run_until_parked());
    (nova, vcx)
}

fn go(nova: &gpui::Entity<Nova>, cx: &mut VisualTestContext, route: Route) {
    let what = format!("{route:?} to settle");
    cx.update(|_, cx| {
        nova.update(cx, |n, cx| {
            n.route = route;
            cx.notify();
        })
    });
    bounded(&what, || cx.run_until_parked());
}

fn route(nova: &gpui::Entity<Nova>, cx: &mut VisualTestContext) -> Route {
    cx.update(|_, cx| nova.read(cx).route.clone())
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    bounded(&format!("the click on {selector} to settle"), || {
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    });
}

#[test]
fn links_in_a_stored_thread_open_its_own_surfaces_and_threads() {
    let (mut cx, rec, api) = app("glue-links");
    let (parent, side) = {
        let s = api.store.lock().unwrap();
        let p = s.create_thread("Pricing page", "claude", None).unwrap();
        (p, s.turn_aside(p, "Which plan is cheapest?").unwrap().side_thread_id)
    };
    let home = Route::Channel(format!("t{parent}").into());
    let (nova, vcx) = open(&mut cx, home.clone());
    let view = vcx.update(|_, cx| nova_scenes::chat::thread(&format!("t{parent}"), cx));
    let n = vcx.update(|_, cx| {
        view.update(cx, |v, cx| {
            let mut m = Item::message(nova_scenes::chat::data::Who::me(), "10:00", vec![nova_scenes::chat::data::t("The plan")]);
            if let Item::Message { chip, brain, .. } = &mut m {
                *chip = Some(DocChip { glyph: "file", name: "Plan".into(), kind: "Doc".into(), card: None, open: "file/docs/plan.md".into(), sections: vec![] });
                *brain = Some(nova_scenes::chat::data::Brain { date: "Nov 5".into(), quote: "Keep it short.".into(), open: false });
            }
            v.push(m, cx);
            v.push(Item::Aside { mark: nova_kit::icons::Mark::Lead, question: "Which plan is cheapest?".into(), answer: Some("The free one.".into()), thread: Some(side) }, cx);
            v.model.items.len()
        })
    });
    bounded("the pushed rows to draw", || vcx.run_until_parked());
    let (chip, aside) = (format!("chip-{}", n - 2), format!("aside-open-{}", n - 1));
    click(vcx, chip.leak());
    assert_eq!(route(&nova, vcx), real_route(parent, &Open::File("docs/plan.md".into())), "a file chip opens the file in the thread's own pane");
    go(&nova, vcx, home.clone());
    // #389: the chip's hover preview sits over the rows under it while the pointer rests on the chip;
    // a person moves off before the next click. Simulate that, or the brain head is under the card.
    bounded("the pointer to leave the chip", || {
        vcx.simulate_mouse_move(gpui::point(gpui::px(20.), gpui::px(400.)), None, Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
    });
    // Contract change (chat-trust-1, T51): the card is folded; its head unfolds it, and the note inside opens the memory notes.
    click(vcx, format!("brain-head-{}", n - 2).leak());
    assert_eq!(route(&nova, vcx), home.clone(), "unfolding the brain card stays in the thread");
    click(vcx, format!("brain-note-{}", n - 2).leak());
    // Contract change (owner: "I want people to manage it I think for home, you know we have Home docs usage one of
    // those should be memory"): the note's source is Memory, a view of Home; it opens there (it was Settings, Memory,
    // in the sheet over the thread).
    assert_eq!(route(&nova, vcx), nova_shell::sidebar::memory(), "the brain note opens its source, Memory");
    assert!(vcx.debug_bounds("settings-sheet").is_none(), "a page, not the Settings sheet");
    assert!(vcx.debug_bounds("memory-part").is_some(), "on Memory");
    go(&nova, vcx, home.clone());
    click(vcx, aside.leak());
    // Contract change (S1b): a /btw answer opens its side thread in the reply panel beside the thread, which stays.
    assert_eq!(route(&nova, vcx), home, "the thread stays open under the reply panel");
    assert!(vcx.debug_bounds("thread-panel").is_some(), "a /btw answer opens its side thread beside the thread");

    // The panel reads the question and the thread it hangs under, never the side thread's key.
    let drawn = rec.drawn();
    assert!(drawn.contains("Which plan is cheapest?"), "the panel reads the question");
    // Contract change (#name with no space, walk-r4 d2): the panel reads "#Pricing page".
    assert!(drawn.contains("#Pricing page"), "the panel names the thread it hangs under");
    let raw = format!("t{side}");
    assert!(!drawn.iter().any(|l| l.split_whitespace().any(|w| w == raw)), "a raw key is drawn: {:?}", drawn.iter().filter(|l| l.contains(&raw)).collect::<Vec<_>>());
    bounded("the app to quit", || cx.quit());
}

/// The names only the scene samples carry: the sample frame's workspace, sections, channels and DMs, and the sample
/// chat's people and pilots (derived from the sample data, so a name added there is guarded too).
fn sample_names() -> BTreeSet<String> {
    use nova_scenes::chat::data::ChatSource;
    let s = nova_scenes::fixtures::sidebar();
    let mut names: BTreeSet<String> = BTreeSet::new();
    names.insert(s.workspace.to_string());
    // Contract change (Nov 19, BRAND 10): a section's title is the app's own word (Channels, Threads), not sample
    // content; the sample project names moved onto the rows.
    for sec in &s.sections {
        names.extend(sec.channels.iter().map(|c| c.name.to_string()));
        names.extend(sec.channels.iter().filter_map(|c| c.project.as_ref().map(|p| p.to_string())));
    }
    names.extend(s.direct.iter().map(|d| d.name.to_string()));
    names.extend(nova_scenes::chat::data::Fixtures.mentions().iter().map(|m| m.name.to_string()));
    names.remove(nova_kit::platform::me().name.as_str());
    // Names the product itself ships are not samples: the built-in skills ("release-notes") and the voices ("Shipper").
    for (skill, _) in nova_data::sequence_core::skills::BUILTIN {
        names.remove(skill);
    }
    for (voice, _) in nova_scenes::pages::settings::data::VOICES {
        names.remove(*voice);
    }
    names
}

/// `name` stands as a word (or words) in `line`.
fn has_name(line: &str, name: &str) -> bool {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_');
    line.match_indices(name).any(|(i, _)| !joins(line[..i].chars().next_back()) && !joins(line[i + name.len()..].chars().next()))
}

/// The sample names in what `route` drew first (`before`: everything drawn up to then).
fn leaks(rec: &Recorder, before: &BTreeSet<String>, names: &BTreeSet<String>) -> Vec<String> {
    rec.drawn().difference(before).flat_map(|l| names.iter().filter(|n| has_name(l, n)).map(move |n| format!("{n:?} in {l:?}"))).collect()
}

#[test]
fn no_top_level_page_falls_back_to_the_samples_on_an_empty_store() {
    use nova_scenes::pages::home::{HomeState, Tab};
    use nova_scenes::pages::surfaces::{thread_route, PreviewOf};
    let names = sample_names();
    assert!(names.contains("site-launch") && names.contains("Lead") && names.contains("Priya Shah"), "{names:?}");
    let (mut cx, rec, api) = app("glue-guard");
    let (nova, vcx) = open(&mut cx, Route::NewThread);
    let mut found: Vec<String> = Vec::new();
    let mut visit = |vcx: &mut VisualTestContext, r: Route, tab: Option<Tab>| {
        let before = rec.drawn();
        go(&nova, vcx, r.clone());
        if let Some(tab) = tab {
            vcx.update(|_, cx| cx.global_mut::<HomeState>().select(tab));
            go(&nova, vcx, r.clone());
        }
        found.extend(leaks(&rec, &before, &names).into_iter().map(|l| format!("{r:?} {tab:?}: {l}")));
    };
    visit(vcx, Route::NewThread, None);
    for tab in Tab::ALL {
        visit(vcx, Route::Home, Some(tab));
    }
    visit(vcx, Route::Automations, None);
    visit(vcx, Route::Factory, None);
    for (_, pages) in nova_scenes::pages::settings::GROUPS {
        for (slug, ..) in *pages {
            visit(vcx, Route::SettingsPage((*slug).into()), None);
        }
    }
    // One stored thread, for its page and each surface of its pane.
    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    visit(vcx, Route::Channel(format!("t{id}").into()), None);
    let opens = [
        Open::Changes,
        Open::Preview(PreviewOf::Desktop),
        Open::Preview(PreviewOf::Mobile),
        Open::Preview(PreviewOf::Tool),
        Open::File("README.md".into()),
        Open::Terminal,
        Open::Browser,
        Open::Desktop,
        Open::Canvas,
    ];
    for o in &opens {
        visit(vcx, real_route(id, o), None);
    }
    // Everything drawn, the first frame included (a line laid out once is cached, so `found` names where it was new).
    let all = leaks(&rec, &BTreeSet::new(), &names);
    assert!(all.is_empty(), "pages drew sample names on the person's data: {all:?}\n{}", found.join("\n"));

    // The scan finds a planted sample: the reference thread's route draws its channel's name.
    let before = rec.drawn();
    go(&nova, vcx, thread_route(&Open::Changes));
    assert!(!leaks(&rec, &before, &names).is_empty(), "the scan sees a sample route's names");
    bounded("the app to quit", || cx.quit());
}

#[test]
fn a_sandbox_opens_on_this_device_never_the_sample_thread() {
    let (mut cx, _rec, api) = app("glue-sandbox");
    let id = api.store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap();
    let page = Route::SettingsPage("sandboxes".into());
    let (nova, vcx) = open(&mut cx, page.clone());
    let terminal = real_route(id, &Open::Terminal);
    // Contract change (Devices review, walk r6: a row keeps one main action, its secondary ones in its "..." menu):
    // this computer's place is its row, and the place's Open is in that row's menu, which leaves the row closed; the
    // row's own press opens its settings and their Open terminal.
    click(vcx, "device-more-0");
    click(vcx, "device-open-0");
    assert_eq!(route(&nova, vcx), terminal, "Open goes to the terminal of the person's thread");
    go(&nova, vcx, page);
    click(vcx, "dev-0-sb-0");
    click(vcx, "open-terminal");
    assert_eq!(route(&nova, vcx), terminal, "Open terminal goes there too");
    bounded("the app to quit", || cx.quit());
}

#[test]
fn a_new_automation_asks_where_to_post_when_the_person_has_no_channel() {
    let (mut cx, rec, _api) = app("glue-post");
    let (_nova, _vcx) = open(&mut cx, Route::Automation("new/schedule".into()));
    let drawn = rec.drawn();
    assert!(drawn.contains("Choose a channel"), "Post results to asks: {drawn:?}");
    let all = leaks(&rec, &BTreeSet::new(), &sample_names());
    assert!(all.is_empty(), "the form drew sample names: {all:?}");
    bounded("the app to quit", || cx.quit());
}

#[test]
fn the_search_page_searches_the_persons_store() {
    let (mut cx, rec, api) = app("glue-search");
    let (nova, vcx) = open(&mut cx, Route::Search("signup".into()));
    let all = leaks(&rec, &BTreeSet::new(), &sample_names());
    assert!(all.is_empty(), "the search page drew sample results: {all:?}");
    assert!(rec.drawn().contains("0 results"), "nothing on an empty store: {:?}", rec.drawn());
    assert!(vcx.debug_bounds("search-row-0").is_none(), "no sample rows");

    // A ticket the person filed is found, and its row opens the Factory.
    api.home_call("ticket_create", nova_data::serde_json::json!({ "title": "Signup copy", "spec": "Shorter words." })).unwrap();
    go(&nova, vcx, Route::Home);
    let before = rec.drawn();
    go(&nova, vcx, Route::Search("signup copy".into()));
    let drawn: Vec<String> = rec.drawn().difference(&before).cloned().collect();
    assert!(drawn.iter().any(|l| l == "Signup copy"), "the store's hit is drawn: {drawn:?}");
    click(vcx, "search-row-0");
    assert_eq!(route(&nova, vcx), Route::Factory, "a ticket hit opens Mission Control");
    bounded("the app to quit", || cx.quit());
}

#[test]
fn a_described_ticket_fills_the_three_fields_and_files_with_the_done_when() {
    use nova_scenes::pages::factory;
    let (mut cx, _rec, _api) = app("glue-factory-describe");
    let (_nova, vcx) = open(&mut cx, Route::Factory);
    click(vcx, "factory-new");
    assert!(vcx.debug_bounds("factory-new-describe").is_some(), "the sheet opens on a describe box");
    for f in ["factory-new-title", "factory-new-details", "factory-new-done"] {
        assert!(vcx.debug_bounds(f).is_some(), "{f} is a field of the draft");
    }
    bounded("the description to settle", || vcx.simulate_input("Fix the cookie banner. It covers the footer. Done when it sits above the footer."));
    click(vcx, "factory-new-fill");
    click(vcx, "factory-new-create");
    let tickets = vcx.update(|_, cx| factory::state(cx).tickets);
    let filed: Vec<_> = tickets.iter().filter(|t| t.title.as_ref() == "Fix the cookie banner").collect();
    assert_eq!(filed.len(), 1, "the parsed title is the ticket's: {:?}", tickets.iter().map(|t| t.title.clone()).collect::<Vec<_>>());
    bounded("the app to quit", || cx.quit());
}

#[test]
fn factory_new_ticket_files_through_the_store_and_its_follow_up_stays_on_the_ticket() {
    use nova_scenes::pages::factory;
    let (mut cx, _rec, _api) = app("glue-factory");
    let (nova, vcx) = open(&mut cx, Route::Factory);
    click(vcx, "factory-new");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(factory::new_ticket::ID, cx)), "New ticket opens its sheet");
    bounded("the title to settle", || vcx.simulate_input("Cookie banner"));
    click(vcx, "factory-new-create");
    assert!(!vcx.update(|_, cx| nova_kit::overlays::is_open(factory::new_ticket::ID, cx)), "Create closes the sheet");
    let tickets = vcx.update(|_, cx| factory::state(cx).tickets);
    let filed: Vec<_> = tickets.iter().filter(|t| t.title.as_ref() == "Cookie banner").collect();
    assert_eq!(filed.len(), 1, "the ticket is on the person's board: {:?}", tickets.iter().map(|t| t.title.clone()).collect::<Vec<_>>());
    let id = filed[0].id;

    // Changed contract (wire-commands): the follow-up composer is a working composer that sends on the ticket page
    // itself (Api::ticket_follow_up; scenes/src/pages/factory/ticket.rs tests the send), so a click keeps the person
    // there with the text focused. Changed contract (factory, owner Nov 5: talk inside the work instead of sending people
    // away): the ticket page is the ticket's conversation, so there is no Open thread to leave it by.
    vcx.update(|w, cx| factory::open(id, w, cx));
    bounded("the ticket page to open", || vcx.run_until_parked());
    click(vcx, "ticket-followup");
    assert_eq!(route(&nova, vcx), Route::Factory, "the follow-up is written on the ticket");
    assert!(vcx.update(|w, cx| w.focused(cx).is_some()), "its text takes the keyboard");
    assert!(vcx.debug_bounds("ticket-open-thread").is_none(), "no Open thread");
    assert!(vcx.debug_bounds("ticket-talk").is_some(), "the ticket's talk is on the page");
    bounded("the app to quit", || cx.quit());
}

/// The Tools page's Add MCP server on the person's data: the step dialog (the one Add provider uses) takes a name and
/// the way the server is reached (Server), its command (Connection) and a secret (Secrets), and Save runs `connector_add` then `connector_test` off the window's thread — the row lists the connector
/// and says what the count found (this build has no seqd to run it, so why it failed), all without a restart. Save
/// stays inert until the connector has a name and a way to be reached, a refusal stays in the sheet, and the secret's
/// value is in no drawn line or Debug: the store names it, the credential store keeps it.
#[test]
fn add_mcp_server_saves_with_its_secret_and_the_row_says_what_the_count_found() {
    use nova_data::sequence_core::connectors::{Kind, Place, Secrets};
    let (mut cx, rec, api) = app("glue-mcp-add");
    let (_nova, vcx) = open(&mut cx, Route::SettingsPage("tools".into()));
    let connectors = || api.store.lock().unwrap().connectors().unwrap();
    let open = |vcx: &mut VisualTestContext| {
        click(vcx, "add-mcp");
        vcx.update(|_, cx| nova_kit::overlays::settle(cx));
        assert!(vcx.update(|_, cx| nova_kit::overlays::is_open("mcp-add-sheet", cx)), "Add MCP server opens the sheet");
    };
    let open_sheet = |vcx: &mut VisualTestContext| vcx.update(|_, cx| nova_kit::overlays::is_open("mcp-add-sheet", cx));
    open(vcx);
    // Contract change (Tools slice 2, Max Nov 22: one shared step flow): the sheet's fields are now steps of the dialog.
    let step = |vcx: &mut VisualTestContext, n: usize| vcx.debug_bounds(format!("mcp-add-stepper:{n}of3").leak()).is_some();
    assert!(step(vcx, 1), "the dialog opens on Server");
    for part in ["mcp-add-name", "mcp-add-kind", "mcp-add-next", "mcp-add-cancel"] {
        assert!(vcx.debug_bounds(part).is_some(), "{part} is on Server");
    }
    // An empty name: Next is inert, the dialog stays on Server and the store keeps nothing.
    click(vcx, "mcp-add-next");
    assert!(step(vcx, 1) && connectors().is_empty() && open_sheet(vcx), "no name, no Connection");
    bounded("the name to settle", || vcx.simulate_input("Echo server"));
    click(vcx, "mcp-add-next");
    assert!(step(vcx, 2), "a name goes on to Connection");
    for part in ["mcp-add-command", "mcp-add-args", "mcp-add-back"] {
        assert!(vcx.debug_bounds(part).is_some(), "{part} is on Connection");
    }
    click(vcx, "mcp-add-next");
    assert!(step(vcx, 2) && connectors().is_empty(), "a name without a command goes no further");
    click(vcx, "mcp-add-command");
    bounded("the command to settle", || vcx.simulate_input("true"));
    click(vcx, "mcp-add-next");
    assert!(step(vcx, 3) && vcx.debug_bounds("mcp-add-save").is_some(), "Secrets, with Add");
    // A secret, a name and a value; the value field draws bullets and the value goes to the credential store.
    click(vcx, "mcp-add-secret");
    click(vcx, "mcp-add-secret-key-0");
    bounded("the key to settle", || vcx.simulate_input("ECHO_KEY"));
    click(vcx, "mcp-add-secret-value-0");
    bounded("the value to settle", || vcx.simulate_input("sekret-9"));

    click(vcx, "mcp-add-save");
    let c = bounded("the connector to be stored", || loop {
        vcx.run_until_parked();
        if let Some(c) = connectors().into_iter().find(|c| c.name == "Echo server") {
            break c;
        }
        std::thread::sleep(Duration::from_millis(10));
    });
    assert_eq!((c.kind, c.command.as_str()), (Kind::Stdio, "true"), "the draft the sheet saved");
    assert_eq!(c.secrets.len(), 1, "the profile names the secret, not its value");
    assert_eq!((c.secrets[0].key.as_str(), c.secrets[0].place), ("ECHO_KEY", Place::Env));
    assert!(!format!("{c:?}").contains("sekret-9"), "the connector's Debug never prints the value");
    assert_eq!(Secrets::get(&nova_data::seq_shell::connectors::Vault, &c.id, "ECHO_KEY"), Ok(Some("sekret-9".into())), "the value went to the credential store");
    bounded("the sheet to close", || loop {
        vcx.run_until_parked();
        if !open_sheet(vcx) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    });
    // Without a restart: the row lists the connector, its line the count's answer once it lands.
    let tile = format!("tile-{}", c.id).leak();
    bounded("the new row to be drawn", || loop {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        if vcx.debug_bounds(tile).is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    });
    bounded("the count to answer", || loop {
        vcx.run_until_parked();
        if vcx.update(|_, cx| nova_scenes::pages::settings::mcp_add::fresh(&c.id, cx)).is_some_and(|l| l.as_ref() != "Checking\u{2026}") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    });
    let line = vcx.update(|_, cx| nova_scenes::pages::settings::mcp_add::fresh(&c.id, cx)).unwrap();
    assert!(!line.is_empty(), "the row says the count's result");
    // The value is in no drawn line anywhere (bullets are what a secure field lays out).
    assert!(!rec.drawn().iter().any(|l| l.contains("sekret-9")), "the secret's value is never drawn");

    // A refusal stays in the sheet: the same name is refused, the sheet says so and keeps nothing else.
    open(vcx);
    bounded("the name to settle", || vcx.simulate_input("Echo server"));
    click(vcx, "mcp-add-next");
    click(vcx, "mcp-add-command");
    bounded("the command to settle", || vcx.simulate_input("true"));
    click(vcx, "mcp-add-next");
    click(vcx, "mcp-add-save");
    bounded("the refusal to be drawn", || loop {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        if vcx.debug_bounds("mcp-add-error").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    });
    assert!(open_sheet(vcx), "a refused save keeps the sheet open");
    assert_eq!(connectors().len(), 1, "a refused save added nothing");
    bounded("the app to quit", || cx.quit());
}
