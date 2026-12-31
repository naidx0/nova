//! The page Connections as a person sees it. A part of `pages`, as `look_tests` is, for the browser of a test is made up there.
//! `NOVA_PICTURES=<folder>` and `shop_tests:: --ignored`.

use nova_desk::{HERE, View};
use nova_model::servers::{Login, NO_PROGRAM, Reach, Tool, Works};
use nova_model::{Down, Row, Server, ServerId};
use stencil_ui::{InputEvent, Pointer, PointerButton};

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

/// 84: what one has, beside what one could add.
#[test]
#[ignore = "pictures to look at"]
fn the_page_of_the_connections() {
    for look in LOOKS {
        let mut s = connections();
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.window.nova.act(|d| d.go(View::Connections));
        s.until("what one has", |s| s.all(".shop-line").len() > 8 && !s.all(".shop-skills").is_empty());
        for wide in [1440.0, 860.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            rests(&mut s);
            s.run(900.0);
            s.still(&format!("84-1-page-{look}-{wide}"));
            if wide < 1000.0 {
                s.press("#shop-add");
                rests(&mut s);
                s.run(700.0);
                s.still(&format!("84-2-adds-{look}-{wide}"));
                s.press("#shop-yours");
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
