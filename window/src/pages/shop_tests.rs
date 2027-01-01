//! The page Connections as a person sees it. A part of `pages`, as `look_tests` is, for the browser of a test is made up there.
//! `NOVA_PICTURES=<folder>` and `shop_tests:: --ignored`.

use nova_desk::{HERE, Over, View};
use nova_model::servers::{Login, NO_PROGRAM, Reach, Tool, Works};
use nova_model::{Down, Row, Server, ServerId};
use stencil_ui::{InputEvent, NodeId, Pointer, PointerButton};

use super::look_tests::{LOOKS, PLAIN, agents, six, skill, starts};
use crate::tests::Screen;

/// A server as its computer tells of it.
fn connected_to(name: &str, reach: Reach, does: impl FnOnce(&mut Server)) -> Row {
    let tool = |n: usize| Tool { name: format!("look-{n}"), about: String::new(), reads: true };
    let mut it = Server {
        id: ServerId::new(),
        rev: 0,
        name: name.into(),
        reach,
        keys: vec![],
        login: Some(Login::Saved),
        on: true,
        not_in: vec![],
        works: Works::Yes,
        tools: (0..12).map(tool).collect(),
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: false,
        presses: false,
        apart: false,
        brings: vec![],
        trying: None,
        loading: false,
        made: 0,
    };
    does(&mut it);
    Row::Server(it)
}

/// Services that work, one only in one project, one whose sign-in ran out and one that lacks its program.
fn connections() -> Screen {
    let mut all = six();
    all.as_array_mut()
        .unwrap()
        .iter_mut()
        .filter(|it| it["name"] == "devin")
        .for_each(|it| it["signed_in"] = false.into());
    let mut s = starts(|data| {
        agents(data, &all);
        for (name, about) in [
            ("letters", "Answer a customer in a few friendly words."),
            ("plain-words", "Say it so that everybody understands it."),
            ("proofread", "Find mistakes and leave the tone as it is."),
            ("labels", "Print labels for the jars, twelve on a page."),
        ] {
            skill(&data.join(".agents/skills"), name, about);
        }
    });
    super::web(&mut s.window.nova).extensions.there = true;
    for name in ["Shop", "Website"] {
        let at = s.folder().join(name.to_lowercase());
        std::fs::create_dir_all(&at).unwrap();
        s.window.nova.act(|d| d.make_project(0, name, Some(at.to_string_lossy().into_owned())));
    }
    let named =
        |s: &Screen| s.window.nova.desk.projects().iter().filter(|it| ["Shop", "Website"].contains(&it.name)).count();
    s.until("the projects", |s| named(s) == 2);
    let not: Vec<_> =
        s.window.nova.desk.projects().into_iter().filter(|it| it.name != "Shop").map(|it| it.id).collect();
    let at = |url: &str| Reach::Address(url.into());
    let rows = vec![
        connected_to("notion", at("https://mcp.notion.com/mcp"), |_| ()),
        connected_to("figma", at("https://mcp.figma.com/mcp"), |_| ()),
        connected_to("stripe", at("https://mcp.stripe.com"), |it| it.not_in = not),
        connected_to("granola", at("https://mcp.granola.ai/mcp"), |_| ()),
        connected_to("vercel", at("https://mcp.vercel.com"), |_| ()),
        connected_to("supabase", at("https://mcp.supabase.com/mcp"), |_| ()),
        connected_to("clickup", at("https://mcp.clickup.com/mcp"), |_| ()),
        connected_to("Fairs", at("https://fairs.invalid/mcp"), |_| ()),
        connected_to("sentry", at("https://mcp.sentry.dev/mcp"), |it| it.login = Some(Login::Expired)),
        connected_to("Stock", Reach::Program { command: "npx".into(), args: vec!["stock".into()] }, |it| {
            it.login = None;
            it.works = Works::No(format!("{}npx{}", NO_PROGRAM[0], NO_PROGRAM[1]));
        }),
    ];
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s
}

/// The pointer lies beside the pages, where nothing lights up under it.
fn rests(s: &mut Screen) {
    let (x, y) = (s.window.ui.viewport.w / 2.0, s.window.ui.viewport.h - 8.0);
    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: PLAIN });
    s.frame();
}

/// The line of this one at the left.
fn line(s: &Screen, name: &str) -> NodeId {
    let all = s.all(".shop-line, .shop-need");
    let is = |it: &NodeId| s.window.ui.text_content(*it).starts_with(name);
    all.into_iter().find(is).unwrap_or_else(|| panic!("{name} has a line in {:?}", s.each(".shop-line, .shop-need")))
}

/// What one has is there.
fn page() -> Screen {
    let mut s = connections();
    s.press("#connections");
    s.until("what one has", |s| s.all(".shop-line").len() > 8);
    s
}

/// 93: "it should open up like the usage page".
#[test]
fn the_plug_opens_the_connections_in_a_tab_and_not_over_the_window() {
    let mut s = page();
    let stands = |s: &Screen| (s.window.nova.desk.front(), s.window.nova.desk.over(), s.all(".set").len());
    assert_eq!(stands(&s), (View::Connections, Over::Nothing, 0));
    assert_eq!((s.all(".shop").len(), s.all("#connections.on").len(), s.all("#settings.on").len()), (1, 1, 0));
    let tabs = s.window.nova.desk.tabs().len();
    s.press("#connections");
    s.run(400.0);
    assert_eq!((stands(&s).0, s.window.nova.desk.tabs().len()), (View::Connections, tabs), "it is there once");
    // The settings keep the word, and it leads to the page.
    s.press("#settings");
    s.run(400.0);
    assert_eq!(
        (s.window.nova.desk.over(), s.all("#settings.on").len(), s.all("#connections.on").len()),
        (Over::Settings, 1, 0)
    );
    s.press("#to-connections");
    s.run(600.0);
    assert_eq!(stands(&s), (View::Connections, Over::Nothing, 0));
}

/// The page is not over a session any more, so one goes elsewhere and comes back to what one looked at.
#[test]
fn what_is_open_in_the_connections_is_still_open_when_one_comes_back() {
    let mut s = page();
    let row = line(&s, "Stripe");
    s.press_with(row, PointerButton::Primary);
    s.run(300.0);
    assert!(s.says(".shop-side").starts_with("Add more") || s.says(".shop-of").contains("Stripe"));
    s.window.nova.act(|d| d.go(View::Control));
    s.run(400.0);
    s.press("#connections");
    s.run(400.0);
    assert!(s.says(".shop-of").contains("Stripe"));
}

/// 93: "It opens up pretty central." At 1440 as it is drawn, and on a wide one in the middle.
#[test]
fn the_connections_stand_in_the_middle_with_air_around_them() {
    let mut s = page();
    for (wide, least) in [(1440.0, 44.0), (2200.0, 200.0)] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(500.0);
        let pane = s.one(".shop");
        let [x, _, w, _] = s.rect(pane);
        let (yours, side) = (s.one(".shop-yours"), s.one(".shop-side"));
        let ([a, ..], [b, _, wb, _]) = (s.rect(yours), s.rect(side));
        let (before, behind) = (a - x, x + w - b - wb);
        assert!(before >= least, "{wide}: {before} before it");
        assert!((before - behind).abs() < 24.0, "{wide}: {before} before it and {behind} behind it");
    }
}

/// 93, as drawn: two sign-ins that are missing have one white press, and those in their rows are quiet.
#[test]
fn what_needs_a_sign_in_has_one_white_press_for_all_with_one_computer_too() {
    let mut s = page();
    assert_eq!(s.each(".shop-needs .act.main"), ["Sign in to all"]);
    let quiet = s.each(".shop-need .act:not(.main)");
    assert_eq!(quiet, ["Sign in again", "Get Node", "Sign in"]);
    let head = s.one(".shop-needs-head");
    assert!(s.window.ui.text_content(head).contains("need you"));
}

/// Nothing moves away under the pointer: what works again goes to the others when it left.
#[test]
fn what_was_mended_stays_where_it_is_until_the_pointer_leaves() {
    let mut s = page();
    let row = line(&s, "Sentry");
    s.over(row);
    s.run(200.0);
    let id = |s: &Screen| s.window.nova.desk.servers().into_iter().find(|it| it.name == "sentry").cloned().unwrap();
    let mut it = id(&s);
    it.login = Some(Login::Saved);
    it.works = Works::Yes;
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 1, rows: vec![Row::Server(it)], anew: false }));
    s.run(300.0);
    let needs = |s: &Screen| s.each(".shop-need").iter().any(|it| it.starts_with("Sentry"));
    assert!(needs(&s), "{:?}", s.each(".shop-need"));
    s.over_nothing();
    s.run(600.0);
    assert!(!needs(&s), "{:?}", s.each(".shop-need"));
    assert!(s.each(".shop-line").iter().any(|it| it.starts_with("Sentry")));
}

/// 84: what one has, beside what one could add.
#[test]
#[ignore = "pictures to look at"]
fn the_page_of_the_connections() {
    for look in LOOKS {
        let mut s = connections();
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.window.nova.act(|d| d.go(View::Connections));
        s.until("what one has", |s| s.all(".shop-line").len() > 8 && !s.all(".shop-skills").is_empty());
        for wide in [1440.0, 860.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            rests(&mut s);
            s.run(900.0);
            s.still(&format!("84-1-page-{look}-{wide}"));
            if wide < 600.0 {
                s.press("#half-overview");
                rests(&mut s);
                s.run(700.0);
                s.still(&format!("84-2-adds-{look}-{wide}"));
                s.press("#half-yours");
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(500.0);
        let row = s.all(".shop-line").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Stripe"));
        s.press_with(row.expect("its line"), PointerButton::Primary);
        rests(&mut s);
        s.run(900.0);
        s.still(&format!("84-3-open-{look}-1440"));
    }
}
