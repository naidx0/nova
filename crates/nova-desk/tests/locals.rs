//! The models that run on this computer: one row, whatever its engine says of them.

use nova_desk::{
    Desk, HERE, Out,
    connected::{Connected, Does, Row, ask},
    locals,
};
use nova_model::{
    Act, AgentInfo, Do, Down, Get, Got, HostId, PROTOCOL, StartId, ThingId, Up,
    local::{BROKE_OFF, DoLocal, Goes, Local, LocalIs, LocalModel, Missing, Step},
};

const GIGA: u64 = 1_000_000_000;

fn welcome(d: &mut Desk, id: HostId) {
    let host = nova_model::Host { id, name: "Desk".into(), system: "test".into(), laptop: true, version: "1".into() };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
}

/// With one agent, which is not on this computer.
fn desk() -> Desk {
    with(HostId::new())
}

fn with(host: HostId) -> Desk {
    let mut d = Desk::open([], 0, [0; 16]);
    d.link(HERE);
    welcome(&mut d, host);
    d.take();
    d.look_again();
    let asked = |o: Out| if let Out::Say { up: Up::Get { id, get: Get::Agents }, .. } = o { Some(id) } else { None };
    let id = d.take().into_iter().find_map(asked).expect("the agents are asked for");
    let omp = AgentInfo { name: "omp".into(), label: "Oh My Pi".into(), ..AgentInfo::default() };
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![omp])) });
    d.take();
    d
}

fn model(label: &str, size: u64, is: LocalIs) -> LocalModel {
    let id = format!("ollama/{}", label.to_lowercase());
    LocalModel { id, label: label.into(), by: "Ollama".into(), size, is, ..LocalModel::default() }
}

fn offer() -> LocalModel {
    LocalModel { words: "Small, for text".into(), ..model("Plum 9B", 7_800_000_000, LocalIs::Untried) }
}

fn goes(step: Step, no: &str) -> Option<Goes> {
    let it = offer();
    Some(Goes { id: it.id, label: it.label, step, done: 3_100_000_000, of: it.size, no: no.into() })
}

/// Its two lines, its button, and what that does.
fn row(d: &mut Desk, it: Local) -> Option<(String, String, Option<Does>)> {
    d.hear(HERE, Down::Local(it));
    let mut c = Connected::default();
    c.turn(d, None, 1.0);
    let row = c.rows().iter().find(|it| **it == Row::Local)?;
    let it = c.stands(d, *row);
    assert_eq!(it.title, locals::RUNS_HERE);
    assert!(!it.about.ends_with('.'), "the other lines have no full stop: {}", it.about);
    let (words, does) = it.does.map_or((String::new(), None), |(words, does)| (words.to_owned(), Some(does)));
    Some((it.about, if it.press.is_empty() { words } else { it.press }, does))
}

#[test]
fn one_row_says_what_is_there_or_the_one_that_fits() {
    let d = &mut desk();
    let gets = || DoLocal::Get { id: offer().id, size: offer().size };
    let offers = || vec![offer(), model("Pear 12B", GIGA, LocalIs::Untried)];
    let says = |about: &str, press: &str, does| Some((about.to_owned(), press.to_owned(), does));
    let here = |here| Local { here, offers: offers(), ..Local::default() };

    assert_eq!(row(d, Local::default()), None, "nothing is here, and none fits");
    assert_eq!(row(d, here(vec![])), says("Plum 9B, small, for text", "Get it, 7.8 GB", Some(Does::Local(gets()))));
    let untried = model("Fig 4B", GIGA, LocalIs::Untried);
    let uses = Some(Does::Local(DoLocal::SetUp(untried.id.clone())));
    let no = model("Oak 7B", GIGA, LocalIs::No("It cannot use tools.".into()));
    assert_eq!(row(d, here(vec![untried.clone(), no.clone()])), says("Fig 4B is here already", "Use it", uses));
    let instead = says("Oak 7B cannot use tools", "Get Plum 9B, 7.8 GB", Some(Does::Local(gets())));
    assert_eq!(row(d, here(vec![no.clone()])), instead);
    assert_eq!(row(d, Local { here: vec![no], ..Local::default() }), says("Oak 7B cannot use tools", "", None));
    let one = model("Fig 4B", GIGA, LocalIs::Ready);
    assert_eq!(row(d, here(vec![one.clone(), untried])), says("Fig 4B", "", None));
    let slow = LocalModel { slow: true, ..one.clone() };
    assert_eq!(row(d, here(vec![slow])), says("Fig 4B, slow here", "", None));
    let two = here(vec![one, model("Plum 9B", GIGA, LocalIs::Ready)]);
    assert_eq!(row(d, two), says("Fig 4B, 1 more", "", None));
    let closed = Missing { name: "Ollama".into(), there: true, ..Missing::default() };
    let closed = Local { missing: vec![closed], ..here(vec![]) };
    assert_eq!(row(d, closed), says("Ollama is closed", "Open it", Some(Does::Ollama)), "models can lie in it");
}

#[test]
fn a_full_disk_says_how_much_is_missing_before_anything_is_fetched() {
    let d = &mut desk();
    let with = |free| Local { free, offers: vec![offer()], ..Local::default() };
    let (about, press, does) = row(d, with(Some(4_850_000_000))).unwrap();
    assert_eq!((&*about, &*press, does), ("Plum 9B needs 3 GB more room", "Look again", Some(Does::Look)));
    assert_eq!(row(d, with(Some(7_800_000_000))).unwrap().1, "Get it, 7.8 GB");
    assert_eq!(row(d, with(None)).unwrap().1, "Get it, 7.8 GB", "nobody knows how much is free");
    // What came already needs no room any more.
    let broke = |free| Local { goes: goes(Step::Download, "The disk is too full. It takes 8 GB."), ..with(free) };
    assert_eq!(row(d, broke(Some(2_700_000_000))).unwrap().0, "Plum 9B needs 2 GB more room");
    assert_eq!(row(d, broke(Some(5 * GIGA))).unwrap().0, "The disk is too full");
}

#[test]
fn a_download_says_how_far_it_is_and_goes_on_where_it_broke() {
    let d = &mut desk();
    let with = |goes| Local { goes, offers: vec![offer()], ..Local::default() };
    let stop = Some(Does::Local(DoLocal::Stop));
    let (about, press, does) = row(d, with(goes(Step::Download, ""))).unwrap();
    assert_eq!((&*about, &*press, does), ("Plum 9B, 3.1 of 7.8 GB", "Stop", stop.clone()));
    let part = Connected::default().stands(d, Row::Local).part.unwrap();
    assert!((part - 3.1 / 7.8).abs() < 0.001, "{part}");
    assert!(locals::goes_on(d));
    for (step, says) in [(Step::Context, "Plum 9B, getting ready"), (Step::Try, "Trying Plum 9B")] {
        let (about, _, does) = row(d, with(goes(step, ""))).unwrap();
        assert_eq!((&*about, does), (says, stop.clone()));
        assert_eq!(Connected::default().stands(d, Row::Local).part, None);
    }

    let again = Some(Does::Local(DoLocal::Get { id: offer().id, size: offer().size }));
    let (about, press, does) = row(d, with(goes(Step::Download, BROKE_OFF))).unwrap();
    assert_eq!((&*about, &*press, does), ("Broke off at 3.1 GB", "Go on", again));
    assert!(!locals::goes_on(d));
    assert_eq!(locals::more(d).1, [("Leave it".to_owned(), DoLocal::Stop)]);
    let (about, press, _) =
        row(d, with(goes(Step::Try, "It did not answer in ten minutes. It is too slow here."))).unwrap();
    assert_eq!((&*about, &*press), ("It did not answer in ten minutes", "Try again"));
    assert_eq!(
        locals::more(d).0[0],
        "It did not answer in ten minutes. It is too slow here.",
        "all of it is in the second line"
    );
}

#[test]
fn what_has_to_come_first_is_the_one_thing_to_press() {
    let d = &mut desk();
    let with = |missing| Local { goes: goes(Step::Programs, ""), missing, offers: vec![offer()], ..Local::default() };
    let ollama = Missing { name: "Ollama".into(), ..Missing::default() };
    let agent = Missing { name: "Oh My Pi".into(), agent: "omp".into(), ..Missing::default() };
    let (about, press, does) = row(d, with(vec![ollama, agent.clone()])).unwrap();
    assert_eq!((&*about, &*press), ("Plum 9B needs Ollama first", "Get Ollama"));
    assert!(matches!(does, Some(Does::Page(_))), "{does:?}");
    // An agent comes as each of them does.
    let (about, _, does) = row(d, with(vec![agent])).unwrap();
    assert_eq!((&*about, does), ("Plum 9B needs Oh My Pi first", Some(Does::Of(0))));
    assert_eq!(row(d, with(vec![])).unwrap().0, "Plum 9B, getting ready");
}

#[test]
fn who_looks_for_one_hears_that_none_fits() {
    let d = &mut desk();
    assert!(!d.no_model_here("ollama"), "nobody knows yet");
    d.hear(HERE, Down::Local(Local { looks: true, ..Local::default() }));
    assert!(!d.no_model_here("ollama"), "it still looks");
    d.hear(HERE, Down::Local(Local::default()));
    for typed in ["local", "Ollama", "model", " models "] {
        assert!(d.no_model_here(typed), "{typed}");
    }
    for typed in ["", "lo", "linear", "localhost"] {
        assert!(!d.no_model_here(typed), "{typed}");
    }
    d.hear(HERE, Down::Local(Local { offers: vec![offer()], ..Local::default() }));
    assert!(!d.no_model_here("ollama"), "it has a row");
}

#[test]
fn its_engine_is_asked_once_and_again_when_it_began_anew() {
    let id = HostId::new();
    let mut d = with(id);
    let (mut c, asks) = (Connected::default(), |d: &mut Desk| {
        let is = |o: &Out| matches!(o, Out::Say { up: Up::Get { get: Get::Local, .. }, .. });
        d.take().iter().filter(|o| is(o)).count()
    });
    let mut turn = |d: &mut Desk, clock| c.turn(d, None, clock).asks.into_iter().for_each(|row| ask(d, row));
    turn(&mut d, 1.0);
    assert_eq!(asks(&mut d), 0, "the list is just coming into view");
    turn(&mut d, 2.0);
    turn(&mut d, 3.0);
    assert_eq!(asks(&mut d), 1);
    d.link(HERE);
    turn(&mut d, 4.0);
    assert_eq!(asks(&mut d), 0, "nobody hears it");
    welcome(&mut d, id);
    turn(&mut d, 5.0);
    assert_eq!(asks(&mut d), 1);
}

#[test]
fn what_is_there_gives_its_room_back() {
    let mut d = desk();
    let plum = LocalModel { holds: GIGA, takes: 9_500_000_000, ..model("Plum 9B", 7_800_000_000, LocalIs::Ready) };
    let own = LocalModel { id: "own/x".into(), by: "127.0.0.1:8000".into(), ..model("X", 0, LocalIs::Ready) };
    d.hear(HERE, Down::Local(Local { here: vec![plum.clone(), own], ..Local::default() }));
    let (says, ways) = locals::more(&d);
    assert_eq!(says, ["Plum 9B runs with Ollama. Takes 9.5 GB of memory.", "X runs with 127.0.0.1:8000."]);
    let delete = DoLocal::Delete(plum.id.clone());
    let frees = ("Free the memory of Plum 9B".to_owned(), DoLocal::LetGo(plum.id.clone()));
    assert_eq!(ways, [frees, ("Delete Plum 9B".to_owned(), delete.clone())], "Nova deletes only what lies in Ollama");
    assert_eq!(locals::frees(&d, &plum.id), Some(("Plum 9B".into(), "7.8 GB".into())));
    d.take();
    d.do_local(delete.clone());
    let sent = |o: &Out| matches!(o, Out::Say { up: Up::Do(Do { act: Act::Local(it), .. }), .. } if *it == delete);
    assert!(d.take().iter().any(sent));
}
