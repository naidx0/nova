//! `NOVA_PICTURES=<folder>` and `vault::pictures --ignored`: what #752 shows before anything is built.

use nova_desk::{HERE, Hold, Onto, Side, Strip, View};
use nova_model::{
    Ask, AskId, AskKind, AskState, Body, Choice, Down, Item, ItemId, Kind, Ms, Profile, Said, Sent, ThingId, Wants,
    Who,
};
use stencil_ui::{InputEvent, Key, Modifiers, Pointer};

use super::{Has, Vault};
use crate::pages::look_tests::{starts, talks};
use crate::tests::Screen;

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (860.0, 900.0)];

fn each(name: &str, makes: impl Fn(&mut Screen, ThingId, bool)) {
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

#[test]
#[ignore = "pictures to look at"]
fn the_first_time() {
    each("1-first", |s, _, _| {
        s.window.nova.my::<Vault>().has = Has::Nothing;
        s.window.nova.act(|d| d.go(View::Vault));
    });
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
