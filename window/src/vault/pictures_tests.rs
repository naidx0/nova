//! `NOVA_PICTURES=<folder>` and `vault::pictures_tests --ignored`: what #752 shows before anything is built.

use nova_desk::{HERE, Hold, Onto, Side, Strip, View};
use nova_model::{
    Ask, AskId, AskKind, AskState, Body, Choice, Down, Item, ItemId, Kind, Ms, Profile, Said, Sent, ThingId, Wants,
    Who,
};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer};

use super::{Has, Vault};
use crate::pages::look_tests::{starts, talks};
use crate::pages::set_up;
use crate::pages::set_up_tests::{at_home, browser};
use crate::tests::Screen;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (860.0, 900.0)];

pub(super) fn each(name: &str, makes: impl Fn(&mut Screen, ThingId, bool)) {
    for (wide, high) in SIZES {
        let mut s = starts(|_| ());
        let of = talks(&mut s);
        s.window.ui.set_viewport(wide, high, 2.0);
        s.over_nothing();
        s.run(600.0);
        makes(&mut s, of, wide > 1000.0);
        // Over the strip, where nothing stands: no row is lit.
        let (x, y) = (wide * 0.66, 24.0);
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: Modifiers::default() });
        s.run(900.0);
        s.still(&format!("vault-{name}-{wide}"));
    }
}

fn hears(s: &mut Screen, of: ThingId, all: impl IntoIterator<Item = Body>) {
    let at: Ms = crate::nova::now() - 60_000;
    let item = |(body, n): (Body, u64)| {
        let id = if let Body::Ask(ask) = &body { ItemId(ask.id.0) } else { ItemId::new() };
        Item { id, thing: of, n, rev: 5_000, at, run: None, stands: None, body }
    };
    let items = all.into_iter().zip(1..).map(item).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Items { thing: of, rev: 5_000, items, older: Some(false), anew: true }));
    s.run(400.0);
}

fn asked() -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: "Compare what the till took in December with the receipts, and tell me what is missing.".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn words(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn question() -> Body {
    let choice = |label: &str| Choice { label: label.into(), note: String::new() };
    Body::Ask(Ask {
        id: AskId::new(),
        kind: AskKind::Choice { options: ["Once", "Always here", "No"].map(choice).into(), many: false, free: false },
        text: "Sign in to Tidepool for Claude Code?".into(),
        why: "As orders@honeyjar.example. It never sees the password.".into(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Wants::Leave,
        state: AskState::Open,
    })
}

fn page(s: &mut Screen, of: ThingId) {
    let kind = Kind::Page { url: "https://tidepool.example/login".into(), profile: Profile::Mine };
    s.window.nova.act(|d| d.page_beside(of, kind, "Tidepool"));
    s.run(700.0);
}

/// The signs of Chrome and Edge as they come out of their programs on this computer. Their folders are made up and hold nothing.
fn signs(s: &mut Screen) {
    let mut any = false;
    at_home(s, |home| {
        for name in ["Chrome", "Edge"] {
            browser(home, name, &["Default"], &["https://bread.example/"], &[]);
            let sign = nova_pages::programs::place(name).and_then(|it| nova_pages::programs::sign(&it, 96));
            any |= sign.is_some();
            std::fs::write(home.join("programs").join(name), sign.map(|it| it.dots).unwrap_or_default()).unwrap();
        }
    });
    set_up::finds(&mut s.window.nova);
    s.until("the browsers", |s| set_up::here(&s.window.nova).count() == 2);
    if any {
        s.until("their signs", |s| set_up::has_signs(&s.window.nova));
        s.run(400.0);
    }
}

fn stands(name: &str, has: Has) {
    each(name, |s, _, _| {
        signs(s);
        s.window.nova.my::<Vault>().has = has;
        s.window.nova.act(|d| d.go(View::Vault));
    });
}

/// The first page with the real signs, as it is on the system that this runs on.
#[test]
#[ignore = "pictures to look at"]
fn the_first_page_with_real_signs() {
    stands("1-first", if cfg!(windows) { Has::Beside } else { Has::Nothing });
}

/// Windows, from the first page until the file is gone.
#[test]
#[ignore = "pictures to look at"]
fn the_way_through_a_file() {
    for (name, has) in
        [("w1-first", Has::Alone), ("w2-chrome", Has::Waits), ("w3-hello", Has::Asks), ("w4-in", Has::Filed)]
    {
        stands(name, has);
    }
}

/// What Chrome and Edge do with the address of their own page when another program passes it, in a folder that is new and
/// empty and goes afterwards. `opens.txt` says it.
#[test]
#[ignore = "starts the browsers of this computer"]
fn what_a_browser_does_with_its_own_address() {
    use std::io::{Read, Write};
    let mut all = String::new();
    for (name, address) in [
        ("Chrome", "chrome://password-manager/settings"),
        ("Edge", "edge://wallet/passwords"),
        ("Edge", "edge://settings/passwords"),
    ] {
        let Some(program) = nova_pages::programs::place(name) else { continue };
        let folder = std::env::temp_dir().join(format!("nova-empty-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut runs = std::process::Command::new(program)
            .arg(format!("--user-data-dir={}", folder.display()))
            .args(["--no-first-run", "--remote-debugging-port=0", address])
            .spawn()
            .unwrap();
        let mut says = "it did not answer".to_owned();
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let Ok(port) = std::fs::read_to_string(folder.join("DevToolsActivePort")) else { continue };
            // What stands first may still be on its way.
            std::thread::sleep(std::time::Duration::from_secs(4));
            let Ok(mut line) = std::net::TcpStream::connect(format!("127.0.0.1:{}", port.lines().next().unwrap())) else {
                continue;
            };
            line.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            line.write_all(b"GET /json/list HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
            let mut got = vec![];
            _ = line.read_to_end(&mut got);
            let got = String::from_utf8_lossy(&got).into_owned();
            says = got.lines().filter(|it| it.contains("\"url\"") || it.contains("\"title\"")).collect::<Vec<_>>().join(" ");
            break;
        }
        _ = runs.kill();
        _ = runs.wait();
        _ = std::fs::remove_dir_all(&folder);
        all += &format!("{name} {address} -> {says}\n");
    }
    println!("{all}");
    std::fs::write(std::path::Path::new(&std::env::var("NOVA_PICTURES").unwrap()).join("opens.txt"), all).unwrap();
}

#[test]
#[ignore = "pictures to look at"]
fn the_first_time() {
    each("2-came", |s, _, _| {
        s.window.nova.my::<Vault>().has = Has::Came;
        s.window.nova.act(|d| d.go(View::Vault));
    });
}

#[test]
#[ignore = "pictures to look at"]
fn the_table() {
    each("3-table", |s, _, _| s.window.nova.act(|d| d.go(View::Vault)));
    each("4-open", |s, _, _| {
        s.window.nova.act(|d| d.go(View::Vault));
        s.window.nova.my::<Vault>().open = true;
    });
    each("5-beside", |s, of, _| {
        s.window.nova.act(|d| d.go(View::Vault));
        s.run(300.0);
        let vault = s.window.nova.desk.tab().unwrap().id;
        s.window.nova.act(|d| d.go(View::Thing(of)));
        s.run(300.0);
        let pane = s.window.nova.desk.tab().unwrap().at;
        s.window.nova.act(|d| d.put_down(Hold::Tab(vault), Onto::Pane(pane, Side::Right)));
        s.run(600.0);
        hears(s, of, [asked(), words("The till says 4,738.45 for December. I go through the receipts now.")]);
    });
}

#[test]
#[ignore = "pictures to look at"]
fn an_agent_signs_in() {
    each("6-asks", |s, of, wide| {
        if wide {
            page(s, of);
        }
        hears(s, of, [asked(), words("The receipts come to 4,512.10. For the other half I need the payouts at Tidepool."), question()]);
    });
    each("7-after", |s, of, _| {
        hears(s, of, [
            asked(),
            words("The receipts come to 4,512.10. For the other half I need the payouts at Tidepool."),
            Body::Note("Signed in to Tidepool as orders@honeyjar.example".into()),
            words("Three receipts of 21 December are missing, 226.35 together. The payouts at Tidepool have all three."),
        ]);
    });
}

#[test]
#[ignore = "pictures to look at"]
fn the_address_line() {
    each("8-line", |s, _, _| {
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, Kind::Page { url: "https://tidepool.example/start".into(), profile: Profile::Mine }, "Tidepool");
        });
        s.run(600.0);
        s.key(Key::Char('l'), Modifiers { primary: true, ..Modifiers::default() });
        s.instead("tide");
    });
    each("9-new-tab", |s, _, _| {
        s.window.nova.act(|d| _ = d.new_tab(Strip::Browser));
        s.window.nova.focus_box();
        s.run(100.0);
        s.types("tide");
    });
}
