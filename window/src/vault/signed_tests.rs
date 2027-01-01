//! `NOVA_PICTURES=<folder>` and `vault::signed_tests --ignored`: what #753 shows for 165 before anything is built.

use nova_desk::View;

use super::Vault;
use super::pictures_tests::each;
use super::signed::Shows;
use crate::float::Ask;
use crate::marks;
use crate::tests::Screen;

fn stands(s: &mut Screen, shows: Shows) {
    s.window.nova.my::<Vault>().shows = Some(shows);
    let to = if shows.in_connections() { View::Connections } else { View::Vault };
    s.window.nova.act(|d| d.go(to));
}

fn shoots(name: &str, shows: Shows) {
    each(name, |s, _, _| stands(s, shows));
}

/// Four ways to see where one is signed in.
#[test]
#[ignore = "pictures to look at"]
fn the_four_ways() {
    for (name, shows) in [
        ("signed-1-table", Shows::Table),
        ("signed-2-differs", Shows::Differs),
        ("signed-3-account", Shows::Account),
        ("signed-4-each", Shows::Each),
    ] {
        shoots(name, shows);
    }
}

/// The first of them while one uses it.
#[test]
#[ignore = "pictures to look at"]
fn in_use() {
    for (name, shows) in [
        ("signed-5-open", Shows::Open),
        ("signed-6-leaves", Shows::Leaves),
        ("signed-7-round", Shows::Round),
        ("signed-8-desk", Shows::Desk),
    ] {
        shoots(name, shows);
    }
    each("signed-9-all", |s, _, _| {
        stands(s, Shows::Desk);
        s.run(400.0);
        s.window.nova.yes_or_no(Ask {
            sign: marks::computer(nova_model::computer::Kind::Desktop),
            title: "Sign out of everything on Desk?".into(),
            line: "17 sign-ins, also those of your agents there. Your passwords stay.".into(),
            yes: "Sign out",
            ..Ask::default()
        });
    });
}
