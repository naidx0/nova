//! Found by somebody who read the first page of Connections and did not build it.

use nova_desk::{HERE, services};
use nova_model::servers::{Login, Works};
use nova_model::{Down, Row, Server};
use serde_json::json;
use stencil_ui::{NodeId, PointerButton};

use super::tests::{connected, tells};
use crate::tests::Screen;

const DAY: i64 = 86_400_000;
const AGENTS: [(&str, &str); 7] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
    ("grok", "Grok Build"),
    ("omp", "OMP"),
    ("devin", "Devin"),
    ("opencode", "OpenCode"),
];

fn service(key: &str) -> Server {
    crate::plenty::server(services::all().find(|it| it.key == key).unwrap()).unwrap()
}

/// Its sign-in is over, from one moment to the next.
fn breaks(it: &Server) -> Server {
    let works = Works::No("Sign in again to use this service.".into());
    Server { rev: it.rev + 1, login: Some(Login::Expired), works, ..it.clone() }
}

fn hears(s: &mut Screen, all: &[Server]) {
    let rows = all.iter().cloned().map(Row::Server).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(500.0);
}

fn was_at(s: &mut Screen, address: &str) {
    let now = s.window.nova.desk.now();
    for ago in [4, 2, 0] {
        crate::pages::was_then(&mut s.window.nova, address, now - ago * DAY);
    }
}

/// So many of the seven are signed out. Linear and Stripe are connected, and they are often at Figma, Notion, Sentry and Vercel.
fn page(out: usize) -> (Screen, Vec<Server>) {
    let mut s = Screen::with(|data| {
        let one = |(n, (name, label)): (usize, &(&str, &str))| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": n >= out, "says_who": true, "sign_in": "sleep 20"});
        tells(data, "agents.json", &json!(AGENTS.iter().enumerate().map(one).collect::<Vec<_>>()));
        std::fs::write(data.join("absent"), "").unwrap();
    });
    for site in ["figma.com", "www.notion.so", "sentry.io", "vercel.com"] {
        was_at(&mut s, &format!("https://{site}/somewhere"));
    }
    let has = vec![service("linear"), service("stripe")];
    hears(&mut s, &has);
    connected(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.over_nothing();
    s.run(600.0);
    (s, has)
}

fn at(s: &mut Screen, what: &str) -> [f32; 4] {
    let node = s.one(what);
    s.rect(node)
}

/// A service stops to work while the pointer is over something else on the page: that stays where it is, so that a press meant
/// for one thing is not one for another. What is new comes when the pointer has left.
#[test]
fn what_the_pointer_is_at_stays_while_something_comes_that_needs_the_person() {
    let mut moved = vec![];
    for what in ["#next-figma", "#works-program-2", ".shop-grid .shop-one", "#connect", "#shop-every"] {
        for out in [0, 1] {
            let (mut s, has) = page(out);
            let node: NodeId = s.all(what)[0];
            s.over(node);
            s.run(300.0);
            let was = s.rect(node);
            hears(&mut s, &[breaks(&has[1])]);
            s.run(600.0);
            let there = s.all(what).contains(&node);
            let is = if there { s.rect(node) } else { [0.0; 4] };
            if was != is {
                moved.push(format!("{what}, with {out} signed out: from {was:?} to {is:?}"));
            }
            // The words say at once how it is.
            let says = s.says(".shop-side h2");
            let right = if out == 0 { "Stripe needs you" } else { "2 need you" };
            if says != right {
                moved.push(format!("{what}, with {out} signed out, it says: {says}"));
            }
            s.over_nothing();
            s.run(600.0);
            assert!(s.each(".shop-needs .shop-need b").contains(&"Stripe".to_owned()), "{what}: it never comes");
        }
    }
    assert!(moved.is_empty(), "{moved:#?}");
}

/// "Not now" is for good and nothing takes it back, so a second press at the same place is not one for the next of them.
#[test]
fn two_quick_presses_on_not_now_are_for_one() {
    let (mut s, _) = page(0);
    let all = s.each(".shop-next .shop-need b");
    assert_eq!(all.len(), 3);
    let first = s.all("[id^=\"next-not-\"]")[0];
    let (x, y) = s.middle(first);
    s.press_at(x, y, PointerButton::Primary);
    s.press_at(x, y, PointerButton::Primary);
    s.run(300.0);
    s.over_nothing();
    s.run(300.0);
    let gone = ["figma", "notion", "sentry", "vercel"].into_iter().filter(|it| s.window.nova.desk.needs_it_not(it));
    assert_eq!(gone.count(), 1, "{all:?}");
}

/// Where the person was is in the window's own two files, and nowhere else: not with the engine, in no log, in no copy.
#[test]
fn where_the_person_was_stays_in_the_window() {
    let (mut s, _) = page(1);
    was_at(&mut s, "https://figma.com/file/my-own-secret-page");
    s.press("#new-tab");
    s.run(300.0);
    s.press("#connections");
    s.run(1_000.0);
    s.press("#next-not-figma");
    s.run(1_500.0);
    super::connected::checks(&mut s.window.nova);
    s.until("what the check found", |s| {
        let found = s.window.nova.see::<super::Links>().0.borrow().connected.found();
        found && !nova_desk::connected::checking(&s.window.nova.desk)
    });
    super::connected::copies(&mut s.window.nova);
    s.run(200.0);
    let copied = s.clipboard().unwrap_or_default();
    assert!(!copied.is_empty());
    for it in [copied, s.log(), s.text()] {
        assert!(!it.contains("figma.com") && !it.contains("my-own-secret-page"), "{it}");
    }
    let mut all = vec![s.folder().to_owned()];
    let mut read = 0;
    while let Some(it) = all.pop() {
        for it in std::fs::read_dir(it).unwrap().flatten().map(|it| it.path()) {
            if it.is_dir() {
                all.push(it);
                continue;
            }
            let Ok(has) = std::fs::read(&it) else { continue };
            read += 1;
            let name = it.file_name().unwrap().to_string_lossy().into_owned();
            let has = String::from_utf8_lossy(&has);
            assert!(!has.contains("my-own-secret-page") || name.starts_with("sites"), "{}", it.display());
        }
    }
    assert!(read > 3, "{read}");
}

/// Also in a window that begins anew, and however often they are there after it.
#[test]
fn not_now_holds_in_a_new_window_and_after_more_visits() {
    let (mut s, _) = page(0);
    s.press("#next-not-figma");
    s.over_nothing();
    s.run(500.0);
    let mut s = s.again();
    for _ in 0..3 {
        was_at(&mut s, "https://www.figma.com/file/2");
    }
    connected(&mut s);
    s.run(500.0);
    assert!(s.all("#next-not-figma").is_empty());
}

/// Six need the person, and they go through them one after the other.
#[test]
fn with_six_that_need_somebody_each_has_its_press_and_none_moves_by_it() {
    let (mut s, _) = page(6);
    assert_eq!(s.says(".shop-side h2"), "6 need you");
    let names = s.each(".shop-needs .shop-need b");
    assert_eq!(names.len(), 6, "{names:?}");
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(600.0);
        let side = at(&mut s, ".shop-side");
        for act in s.all(".shop-needs .act") {
            let is = s.rect(act);
            assert!(is[2] > 0.0 && is[0] >= side[0] && is[0] + is[2] <= side[0] + side[2] + 0.5, "{wide}: {is:?}");
        }
        s.still(&format!("first-six-{wide}"));
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(600.0);
    assert_eq!(s.all(".shop-grid .shop-one").len() % 3, 0, "whole rows, also after the window was narrow");
    // One signs in elsewhere while the pointer is at another one.
    let node = s.all(".shop-needs .shop-need")[3];
    let act = s.part(node, ".act");
    s.over(act);
    s.run(300.0);
    let was = s.rect(act);
    let one = |(n, (name, label)): (usize, &(&str, &str))| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": n != 2 && n != 3, "says_who": true, "sign_in": "sleep 20"});
    tells(s.folder(), "agents.json", &json!(AGENTS.iter().enumerate().map(one).collect::<Vec<_>>()));
    super::connected::checks(&mut s.window.nova);
    s.until("one is in", |s| s.each(".shop-needs .shop-need").iter().any(|it| it.contains("Connected")));
    s.run(600.0);
    assert_eq!(s.rect(act), was);
    assert_eq!(s.says(".shop-side h2"), "2 need you", "so many as are left");
    s.still("first-six-some-in");
}

/// Somebody who has nothing at all is told of nothing that works, and what to begin with is in sight.
#[test]
fn with_nothing_connected_the_page_says_what_to_begin_with() {
    let mut s = Screen::with(|data| {
        let none = |(name, label): &(&str, &str)| json!({"name": name, "label": label});
        tells(data, "agents.json", &json!(AGENTS.iter().map(none).collect::<Vec<_>>()));
        std::fs::write(data.join("absent"), "").unwrap();
    });
    s.run(200.0);
    s.press("#connections");
    s.run(3_000.0);
    s.over_nothing();
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(600.0);
        s.still(&format!("first-none-{wide}"));
    }
    assert!(!s.says(".shop-side").contains("works"), "{}", s.says(".shop-side"));
}
