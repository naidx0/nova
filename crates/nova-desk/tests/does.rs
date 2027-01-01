//! Words that people type to do or to find something, and what stands first then.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;

const TYPED: &[(&str, &str)] = &[
    ("dark", "Theme"),
    ("dark mode", "Theme"),
    ("theme", "Theme"),
    ("memory", "Memory"),
    ("rules", "Memory"),
    ("sign in github", "Connections"),
    ("log out", "Connections"),
    ("accounts", "Connections"),
    ("phone", "Connections"),
    ("skills", "Connections"),
    ("font", "Interface size in percent"),
    ("text size", "Interface size in percent"),
    ("change the font", "Interface size in percent"),
    ("zoom", "Zoom in"),
    ("bigger", "Zoom in"),
    ("close all", "Close all tabs"),
    ("close all tabs", "Close all tabs"),
    ("close", "Close tab"),
    ("undo close", "Reopen closed tab"),
    ("restore", "Reopen closed tab"),
    ("new session", "New tab"),
    ("new", "New tab"),
    ("terminal", "New terminal"),
    ("shell", "New terminal"),
    ("inbox", "Inbox"),
    ("settings", "Settings"),
    ("preferences", "Settings"),
    ("shortcuts", "Keyboard shortcuts"),
    ("routines", "Routines"),
    ("schedule", "Routines"),
    ("repeat", "Routines"),
    ("keyboard", "Keyboard shortcuts"),
    ("notifications", "Inbox"),
    ("archive", "Settle"),
    ("limits", "Usage"),
    ("cost", "Usage"),
    ("full screen", "Expand or shrink pane"),
    ("sidebar", "Collapse sidebar"),
    // Its own choice, which Enter takes. A word for all of them brings the setting.
    ("google", "Search engine: Google"),
    ("history", "Let agents search your browsing history"),
    ("visited", "Let agents search your browsing history"),
    ("sign-ins", "Let agents use your sign-ins"),
    ("logins", "Let agents use your sign-ins"),
    ("agents", "Let agents search your browsing history"),
    ("search engine", "Search engine"),
    ("autocomplete", "Complete words with Tab"),
    ("spelling", "Correct typos automatically"),
    ("side by side", "New session to the side"),
    ("split", "New session to the side"),
    ("library", "Library"),
    ("reports", "Library"),
    ("badge", "Badge on the app icon"),
    ("bug", "Report a problem on GitHub"),
    ("report a problem", "Report a problem on GitHub"),
    ("feedback", "Report a problem on GitHub"),
    ("github", "Connections"),
];

fn app() -> App {
    let mut pc = vec![Engine::new("PC", 7)];
    pc[0].calm = true;
    pc[0].space("Work");
    let mut app = App::new(1, 7);
    app.settle(&mut pc, &mut Rng(7));
    app
}

#[test]
fn what_one_would_type_for_it_brings_it_first() {
    let app = app();
    let mut wrong = vec![];
    for (typed, first) in TYPED {
        let all: Vec<_> = app.desk.can_do(typed).into_iter().map(|it| it.name).collect();
        if all.first().map_or("", |it| it) != *first {
            wrong.push(format!("{typed}: {first} is not first in {all:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {}\n{}", wrong.len(), TYPED.len(), wrong.join("\n"));
    // So it was called until 0.0.7. Another one has the word in its own name.
    assert!(app.desk.can_do("look").iter().any(|it| it.name == "Theme"));
    assert!(app.desk.can_do("").is_empty() && app.desk.can_do("xyzzy").is_empty());
}

/// Its whole name brings it among the first two: each setting, and each command of a key but those that only make sense where
/// one is.
#[test]
fn every_setting_and_every_command_is_found_by_its_own_name() {
    let app = app();
    for it in app.desk.settings() {
        let found = app.desk.can_do(&it.whole());
        assert!(found.iter().take(2).any(|can| can.does == Doable::Set(it.key)), "{}: {found:?}", it.whole());
    }
    let away = |it: &Command| matches!(it, Command::Find | Command::Escape | Command::Tab(_) | Command::Nova);
    for (_, command, name) in KEYS.iter().filter(|it| !away(&it.1)) {
        let found = app.desk.can_do(name);
        assert!(found.iter().take(2).any(|can| can.does == Doable::Run(*command)), "{name}: {found:?}");
    }
}

/// The name of a look found nothing but a word to Nova. What agents may do is only ever set where it stands.
#[test]
fn a_choice_of_the_frame_and_of_the_search_is_taken_by_its_own_name() {
    let mut app = app();
    for (words, key, to) in [
        ("Ultra black", "frame", "black"),
        ("Night", "frame", "night"),
        ("black", "frame", "ultra"),
        ("dusk", "frame", "dusk"),
        ("bing", "search-with", "Bing"),
    ] {
        let does = app.desk.can_do(words)[0].does;
        let Doable::Take(_, at) = does else { panic!("{words}: {does:?}") };
        assert_eq!(does, Doable::Take(app.desk.setting(key).unwrap().key, at), "{words}");
        app.desk.take_choice(key, at);
        assert_eq!(app.desk.setting(key).unwrap().now, to);
    }
    for words in ["dark", "ultra dark"] {
        assert_eq!(app.desk.can_do(words)[0].does, Doable::Set("frame"), "one word of it, or its name of before");
    }
    for it in app.desk.settings() {
        for (_, says) in &it.all {
            for can in app.desk.can_do(says) {
                assert!(
                    !matches!(can.does, Doable::Take(key, _) if !["frame", "search-with"].contains(&key)),
                    "{can:?}"
                );
            }
        }
    }
    let may = app.desk.setting("agents-may").map(|it| it.now);
    (0..4).for_each(|at| app.desk.take_choice("agents-may", at));
    assert_eq!(app.desk.setting("agents-may").map(|it| it.now), may);
}

/// The changes and the plan are those of the session one is in, so without one there are none.
#[test]
fn what_belongs_to_a_session_is_found_from_there_and_from_nowhere_else() {
    let (mut rng, mut pc) = (Rng(7), vec![Engine::new("PC", 7)]);
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let shop = pc[0].thread(space, "Shop");
    let mut app = App::new(1, 7);
    app.settle(&mut pc, &mut rng);
    let first = |desk: &Desk, words: &str| desk.can_do(words).first().map(|it| it.does);
    for (words, to) in
        [("changes", Where::Changes), ("diff", Where::Changes), ("plan", Where::Plan), ("steps", Where::Plan)]
    {
        app.desk.go(View::Control);
        assert_ne!(first(&app.desk, words), Some(Doable::Go(to)), "{words} of no session");
        app.desk.go(View::Thing(shop));
        assert_eq!(first(&app.desk, words), Some(Doable::Go(to)), "{words}");
    }
}

#[test]
fn all_tabs_are_closed_with_one_and_come_back_one_by_one() {
    let (mut rng, mut pc) = (Rng(7), vec![Engine::new("PC", 7)]);
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let all = ["Shop", "Taxes", "Letters"].map(|name| pc[0].thread(space, name));
    let mut app = App::new(1, 7);
    app.settle(&mut pc, &mut rng);
    all.iter().for_each(|it| app.desk.go(View::Thing(*it)));
    let tabs = |desk: &Desk| desk.tabs().iter().map(|it| it.main).collect::<Vec<_>>();
    let was = tabs(&app.desk);
    app.desk.close_all();
    assert!(matches!(tabs(&app.desk)[..], [View::New(_)]), "a new one is there to type in");
    assert_eq!(app.desk.threads().len(), 3, "and nothing ended");
    all.iter().for_each(|_| app.desk.run(Command::Reopen));
    assert_eq!(tabs(&app.desk).into_iter().filter(|it| !matches!(it, View::New(_))).collect::<Vec<_>>(), was);
}
