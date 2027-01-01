//! The first page of Connections, number 147: what needs the person, what works, what would help next, and the directory.

use std::sync::Arc;

use serde_json::json;
use stencil_ui::Key;

use super::orchard::Orchard;
use super::tests::{connected, tells};
use crate::tests::Screen;

const DAY: i64 = 86_400_000;

/// So many agents who are signed out, and two who can answer.
fn arrives(out: usize) -> Screen {
    let mut s = Screen::with(|data| {
        let one = |(n, (name, label)): (usize, (&str, &str))| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": n >= out, "says_who": true});
        let all = [
            ("devin", "Devin"),
            ("claude", "Claude Code"),
            ("codex", "Codex"),
            ("antigravity", "Antigravity"),
            ("grok", "Grok Build"),
            ("opencode", "OpenCode"),
            ("omp", "OMP"),
        ];
        tells(data, "agents.json", &json!(all.into_iter().enumerate().map(one).collect::<Vec<_>>()));
    });
    connected(&mut s);
    s.until("the agents", |s| s.all(".shop-yours .shop-line").len() > 6);
    s.over_nothing();
    s.run(400.0);
    s
}

/// The person was at this site on each of these days, counted back from now.
fn was_at(s: &mut Screen, address: &str, days: &[i64]) {
    let now = s.window.nova.desk.now();
    for ago in days.iter().rev() {
        crate::pages::was_then(&mut s.window.nova, address, now - ago * DAY);
    }
}

/// Away from the page and back: then it looks what would help.
fn comes_back(s: &mut Screen) {
    s.press("#new-tab");
    s.run(200.0);
    s.press("#connections");
    s.run(400.0);
}

#[test]
fn what_needs_the_person_stands_at_the_top_and_its_line_at_the_left_stays_where_it_is() {
    let mut s = arrives(1);
    assert_eq!(s.says(".shop-side h2"), "Devin needs you");
    assert_eq!(s.each(".shop-needs .shop-need b"), ["Devin"]);
    assert_eq!(s.says(".shop-needs .shop-need .act"), "Sign in");
    assert!(s.all(".shop-yours .shop-need").is_empty(), "once is enough");
    let left = s.says(".shop-yours");
    assert!(left.starts_with("Overview"), "{left}");
    assert!(s.each(".shop-yours .shop-line").iter().any(|it| it == "DevinNot signed in"), "{left}");
    // A press at the left opens it, and "Overview" leads back.
    s.press("#program-1");
    s.run(300.0);
    assert_eq!(s.says(".shop-side h2"), "Devin");
    assert!(s.all(".shop-needs").is_empty());
    s.press("#overview");
    s.run(300.0);
    assert_eq!(s.says(".shop-side h2"), "Devin needs you");
}

#[test]
fn what_works_is_one_row_of_signs_that_open() {
    let mut s = arrives(0);
    assert_eq!(s.says(".shop-side h2"), "Everything is working");
    assert!(s.all(".shop-needs").is_empty());
    let names: Vec<_> = s
        .all(".shop-works button")
        .into_iter()
        .filter_map(|it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())))
        .collect();
    assert!(names.contains(&"Codex".to_owned()) && names.contains(&"Devin".to_owned()), "{names:?}");
    s.press("#works-program-3");
    s.run(300.0);
    assert_eq!(s.says(".shop-side h2"), "Codex");
}

#[test]
fn a_site_that_one_is_often_at_is_a_reason_and_one_visit_is_none() {
    let mut s = arrives(0);
    assert!(s.all(".shop-next").is_empty(), "without a reason nothing is offered");
    was_at(&mut s, "https://linear.app/shop/issue/1", &[0, 3, 9]);
    was_at(&mut s, "https://www.figma.com/file/1", &[1]);
    was_at(&mut s, "https://www.notion.so/a", &[30, 31, 32]);
    comes_back(&mut s);
    assert_eq!(s.each(".shop-next .shop-need b"), ["Linear"]);
    assert_eq!(s.says(".shop-next .shop-need span > span"), "Agents could read your tickets");
    // Not now is for good, also in a window that begins anew.
    s.press("#next-not-linear");
    s.run(300.0);
    // Nothing moves up under the pointer, so that a second press is not one for what comes after it.
    assert!(s.says(".shop-next").contains("Won't be suggested again"));
    s.over_nothing();
    s.run(300.0);
    assert!(s.all(".shop-next").is_empty());
    comes_back(&mut s);
    assert!(s.all(".shop-next").is_empty());
    let mut s = s.again();
    connected(&mut s);
    s.run(400.0);
    assert!(s.all(".shop-next").is_empty());
}

#[test]
fn what_would_help_is_connected_with_its_one_press_and_then_it_is_gone_from_there() {
    let site: Arc<Orchard> = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = arrives(0);
    was_at(&mut s, "https://linear.app/shop", &[0, 1, 2]);
    comes_back(&mut s);
    s.press("#next-linear");
    s.until("it asks once", |s| !s.all("#yes").is_empty());
    s.press("#yes");
    super::tests::allows(&mut s, 1);
    s.until("it is among what one has", |s| s.each(".shop-yours .shop-line b").contains(&"Linear".to_owned()));
    s.press("#overview");
    s.run(300.0);
    assert!(s.all(".shop-next").is_empty(), "{}", s.says(".shop-side"));
}

/// The page opens where the pointer lies, and a service asks for its sign-in only a moment after it came. Its line comes all
/// the same: the head said "needs you", and there was nothing to press until the pointer went away.
#[test]
fn what_one_just_connected_gets_its_line_also_under_a_pointer_that_rests() {
    let site: Arc<Orchard> = Orchard::open();
    let mut s = arrives(0);
    site.holds(true);
    super::tests::connects(&mut s, &site.link());
    s.until("it is there", |s| s.window.nova.desk.servers().len() == 1);
    s.run(400.0);
    s.over_nothing();
    s.run(100.0);
    s.over(s.one(".shop-side .shop-in"));
    s.run(100.0);
    assert!(s.all(".shop-needs").is_empty(), "nobody knows yet that it wants a sign-in: {}", s.says(".shop-side"));
    site.holds(false);
    s.until("its sign-in waits", |s| {
        s.window.nova.desk.servers()[0].login == Some(nova_model::servers::Login::Waiting)
    });
    s.run(400.0);
    assert_eq!(s.each(".shop-needs .shop-need .act"), ["Cancel"], "{}", s.says(".shop-side"));
}

/// The same for one that does not work after all: the head says so, and under it stands why.
#[test]
fn what_one_just_connected_and_does_not_work_gets_its_line_under_the_pointer_too() {
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let link = format!("http://{}/mcp", door.local_addr().unwrap());
    let waits = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let it = Arc::clone(&waits);
    super::orchard::serve(door, move |_, _, _| {
        while it.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    });
    let mut s = arrives(0);
    super::tests::connects(&mut s, &link);
    s.until("it is there", |s| s.window.nova.desk.servers().len() == 1);
    s.run(400.0);
    s.over_nothing();
    s.run(100.0);
    s.over(s.one(".shop-side .shop-in"));
    s.run(100.0);
    assert!(s.all(".shop-needs").is_empty(), "nobody knows yet: {}", s.says(".shop-side"));
    waits.store(false, std::sync::atomic::Ordering::SeqCst);
    s.until("it does not answer", |s| {
        matches!(s.window.nova.desk.servers()[0].works, nova_model::servers::Works::No(_))
    });
    s.run(400.0);
    assert_eq!(s.all(".shop-needs .shop-need").len(), 1, "{}", s.says(".shop-side"));
}

/// At most one screen, also with six that need the person and with all that could help.
#[test]
fn the_first_page_is_one_screen() {
    let mut s = arrives(6);
    for (site, days) in [
        ("https://linear.app/a", [0, 1, 2]),
        ("https://figma.com/a", [1, 2, 3]),
        ("https://sentry.io/a", [0, 2, 3]),
        ("https://vercel.com/a", [0, 2, 3]),
    ] {
        was_at(&mut s, site, &days);
    }
    comes_back(&mut s);
    assert_eq!(s.says(".shop-side h2"), "6 need you");
    assert_eq!(s.all(".shop-next .shop-need").len(), 3, "three at most");
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(600.0);
        let side = s.one(".shop-side");
        let ([_, top, _, room], [_, y, _, h]) = (s.rect(side), s.rect(s.one(".shop-side .shop-in")));
        assert!(y + h <= top + room + 1.0, "at {wide} it goes on below: {h} in {room}");
        let (edge, box_) = (s.rect(side)[0], s.rect(s.one(".shop-needs"))[0]);
        assert!(box_ >= edge, "its corners are whole at {wide}: {box_} in {edge}");
        assert!(!s.all(".shop-grid .shop-one").is_empty(), "the directory is there at {wide}");
        assert!(!s.all("#shop-every").is_empty());
    }
    s.press("#shop-every");
    s.run(300.0);
    assert!(s.all(".shop-one").len() > 30 && !s.all("#add-mailbox").is_empty());
}

/// "Some of the fonts look very thick": one line on the page is thicker, the one that says that something needs the person, and
/// no other letter shouts beside it. The signs at the right are as calm as those at the left.
#[test]
fn no_letter_on_the_page_is_thicker_than_the_words_around_it() {
    use stencil_ui::css::Property;
    let mut s = arrives(2);
    was_at(&mut s, "https://linear.app/a", &[0, 1, 2]);
    comes_back(&mut s);
    assert_eq!(s.says(".shop-side h2"), "2 need you");
    let weight = |s: &Screen, it| s.window.ui.node(it).style().computed.number(Property::FontWeight);
    for what in [".shop h2", ".shop h3", ".shop b", ".shop .act", ".shop .shop-what span", ".shop .shop-line"] {
        let all = s.all(what);
        assert!(!all.is_empty(), "{what}");
        for it in all {
            let words = s.window.ui.text_content(it);
            let is = if words == "2 need you" { 500.0 } else { 400.0 };
            assert_eq!(weight(&s, it), Some(is), "{what}: {words}");
        }
    }
    let colour = |s: &Screen, what: &str| {
        let all: Vec<_> =
            s.all(what).into_iter().map(|it| s.window.ui.node(it).style().computed.color(Property::Color)).collect();
        assert!(!all.is_empty(), "{what}");
        all
    };
    let left = colour(&s, ".shop-yours .shop-sign")[0];
    for what in [".shop-needs .shop-sign", ".shop-works .shop-sign", ".shop-next .shop-sign", ".shop-grid .shop-sign"] {
        assert!(colour(&s, what).iter().all(|it| *it == left), "{what}");
    }
}

#[test]
fn in_a_narrow_window_the_same_page_comes_first() {
    let mut s = arrives(1);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(500.0);
    assert_eq!(s.each(".shop-halves button"), ["Overview", "Yours"]);
    let shown = |s: &mut Screen, part: &str| s.rect(s.one(part))[2] > 0.0;
    assert!(shown(&mut s, ".shop-side") && !shown(&mut s, ".shop-yours"));
    s.press("#half-yours");
    s.run(300.0);
    assert!(!shown(&mut s, ".shop-side") && shown(&mut s, ".shop-yours"));
    s.press("#half-overview");
    s.run(300.0);
    assert!(shown(&mut s, ".shop-side"));
    s.key(Key::Escape, Default::default());
    s.run(200.0);
    assert!(shown(&mut s, ".shop-side"));
}

/// None of them is on this computer.
fn without_any() -> Screen {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("only-those"), "").unwrap();
        let one = |(name, label): (&str, &str)| json!({"name": name, "label": label});
        let all = [("claude", "Claude Code"), ("codex", "Codex"), ("grok", "Grok Build"), ("omp", "OMP")];
        tells(data, "agents.json", &json!(all.into_iter().map(one).collect::<Vec<_>>()));
    });
    connected(&mut s);
    s.over_nothing();
    s.run(400.0);
    s
}

/// Nobody uses what one connects before an agent is there. The page did not say so, and in a narrow window it showed none
/// of them: whoever came over "Choose one" had nothing to choose.
#[test]
fn without_any_agent_the_page_begins_with_those_that_one_can_get() {
    let mut s = without_any();
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(500.0);
        assert_eq!(s.each(".shop-side h2"), ["No agents installed yet"], "{wide}");
        assert_eq!(s.each(".shop-side .shop-way b"), ["Claude Code", "Codex", "Grok Build", "OMP"], "{wide}");
        assert_eq!(s.each(".shop-side .shop-way .act"), ["Install"; 4], "{wide}");
        for it in s.all(".shop-side .shop-way .act") {
            let [_, y, w, h] = s.rect(it);
            assert!(w > 0.0 && y > 0.0 && y + h < 800.0, "one sees it without a turn of the wheel: {y} at {wide}");
        }
        let at = |s: &mut Screen, what: &str| s.rect(s.all(what)[0])[1];
        assert!(at(&mut s, ".shop-way") < at(&mut s, ".shop-ask"), "first an agent, then what it uses");
        // Once is enough.
        assert!(s.each(".shop-yours .shop-line b").iter().all(|it| it != "Codex"), "{}", s.says(".shop-yours"));
    }
    s.press("#does-program-0");
    s.until("it comes", |s| !s.all(".term").is_empty());
}

/// Whether the words of this one go into the edge where they fade.
fn cut(s: &mut Screen, it: stencil_ui::NodeId) -> bool {
    let [x, _, w, _] = s.rect(it);
    let ui = &s.window.ui;
    let text = *ui.children(it).first().expect("words");
    let [from, to] = [0, ui.text_content(text).len()].map(|at| stencil_ui::TextPos::new(ui, text, at));
    ui.text_rects(from, to).iter().any(|it| it.x + it.w > x + w - 13.4)
}

/// "Agents could read the errors of your programs there" ended in the edge of a narrow window.
#[test]
fn what_one_gets_by_a_service_is_read_to_its_end_in_a_narrow_window() {
    let mut s = arrives(0);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    let all: Vec<_> = nova_desk::services::all().filter(|it| it.gets().is_some()).collect();
    assert!(all.len() > 15, "{}", all.len());
    for it in &all {
        was_at(&mut s, &format!("https://{}/", it.site()), &[0, 1, 2]);
    }
    let mut seen = 0;
    while seen < all.len() {
        comes_back(&mut s);
        let now = s.all(".shop-next .shop-need .shop-what > span");
        assert!(!now.is_empty(), "{seen} of {}", all.len());
        for it in now {
            assert!(!cut(&mut s, it), "{}", s.window.ui.text_content(it));
            seen += 1;
        }
        let keys: Vec<_> = all.iter().filter(|it| !s.all(&format!("#next-{}", it.key)).is_empty()).collect();
        s.window.nova.act(|d| keys.iter().for_each(|it| d.needs_not(it.key)));
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_page_without_any_agent() {
    let mut s = without_any();
    was_at(&mut s, "https://sentry.io/a", &[0, 1, 2]);
    was_at(&mut s, "https://posthog.com/a", &[0, 1, 4]);
    comes_back(&mut s);
    s.over_nothing();
    s.shots("overview-none", &[(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)], 600.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_first_page_of_connections() {
    let mut s = arrives(2);
    let has = ["notion", "stripe", "supabase", "slack"];
    let all: Vec<_> =
        nova_desk::services::all().filter(|it| has.contains(&it.key)).filter_map(crate::plenty::server).collect();
    let rows = all.into_iter().map(nova_model::Row::Server).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev: 0, rows, anew: false }));
    was_at(&mut s, "https://linear.app/a", &[0, 1, 2]);
    was_at(&mut s, "https://figma.com/a", &[0, 1, 4]);
    comes_back(&mut s);
    for dark in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", dark));
        s.over_nothing();
        s.shots(&format!("overview-{dark}"), &[(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)], 600.0);
    }
}
