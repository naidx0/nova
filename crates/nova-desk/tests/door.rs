//! Other programs that start sessions, as the person sees them: one place for all of their computers.
#![allow(clippy::unwrap_used)]

use nova_desk::{Desk, HERE, Out, Show};
use nova_model::door::{Asking, Door, Program};
use nova_model::*;

fn road(desk: &mut Desk, road: &str, name: &str) {
    desk.link(road);
    let host = nova_model::Host {
        id: HostId::new(),
        name: name.into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    desk.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
}

fn sent(desk: &mut Desk) -> Vec<(String, DoDoor)> {
    let does = |it| match it {
        Out::Say { road, up: Up::Do(Do { act: Act::Door(does), .. }) } => Some((road, does)),
        _ => None,
    };
    desk.take().into_iter().filter_map(does).collect()
}

#[test]
fn it_shows_this_computer_and_of_the_others_only_where_a_program_may_something() {
    let mut desk = Desk::open([], 0, [0; 16]);
    road(&mut desk, "far", "Laptop");
    road(&mut desk, HERE, "Desk");
    assert!(desk.doors().is_empty(), "an engine from before this says nothing of it, so nothing is offered");

    desk.hear(HERE, Down::Door(Door::default()));
    desk.hear("far", Down::Door(Door::default()));
    let all = desk.doors();
    assert!(all.len() == 1 && all[0].here, "a closed one elsewhere is no news, and it opens only there");

    let id = CallerId::new();
    let one = Program { id, name: "Script".into(), may: Rights::Asks, since: 0, here: false, last: None };
    desk.hear("far", Down::Door(Door { programs: vec![one], ..Door::default() }));
    let all: Vec<_> = desk.doors().iter().map(|it| (it.at, it.here, it.on.clone())).collect();
    assert_eq!(all.iter().map(|it| it.1).collect::<Vec<_>>(), [true, false], "this computer comes first");
    assert_eq!(all[1].2, "Laptop");

    sent(&mut desk);
    desk.do_door(all[1].0, DoDoor::End { id });
    assert_eq!(sent(&mut desk), [("far".to_owned(), DoDoor::End { id })], "taking back works from here");
}

/// What the person said here is kept until that computer hears it, and a refusal is shown.
#[test]
fn a_yes_goes_out_once_and_a_no_from_the_engine_is_shown() {
    let mut desk = Desk::open([], 0, [0; 16]);
    road(&mut desk, HERE, "Desk");
    let ask = Asking { id: CallerId::new(), name: "Script".into(), code: "1234".into(), at: 0 };
    let id = ask.id;
    desk.hear(HERE, Down::Door(Door { open: true, asks: vec![ask], ..Door::default() }));
    desk.take();
    let at = desk.doors()[0].at;
    desk.do_door(at, DoDoor::Let { id, may: Rights::Asks });
    let out = desk.take();
    let act = out.iter().find_map(|it| match it {
        Out::Say { up: Up::Do(it), .. } => Some(it.id),
        _ => None,
    });
    let no = No { code: NoCode::Late, words: "It asks no more.".into() };
    desk.hear(HERE, Down::Done { id: act.unwrap(), outcome: Outcome::No(no) });
    assert!(desk.take().iter().any(|it| matches!(it, Out::Show(Show::Note(words)) if words == "It asks no more.")));
}
