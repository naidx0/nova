use std::collections::HashSet;

use nova_desk::{Over, Side, TabId, View};
use nova_model::ThingId;
use stencil_ui::{DragData, DragKinds, DragOps, DropOp, InputEvent, Key, Modifiers, NodeId, PointerButton};

use crate::nova::box_id;
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };

fn fresh(s: &mut Screen) -> ThingId {
    s.key(Key::Char('t'), CTRL);
    s.run(200.0);
    s.window.nova.here().unwrap()
}

fn tabs(s: &Screen) -> Vec<TabId> {
    s.window.nova.desk.tabs().iter().map(|it| it.id).collect()
}

fn closes_all_but(s: &mut Screen, keep: &[TabId]) {
    let all = tabs(s).into_iter().filter(|it| !keep.contains(it));
    all.for_each(|tab| s.window.nova.act(|d| d.close_tab(tab)));
}

/// Everything that could have the keyboard now, and what kind of thing it is. The document says it, nobody lists it here.
fn places(s: &Screen) -> Vec<(String, NodeId)> {
    let of = |node, name| s.window.ui.attr(node, name).and_then(|it| it.text()).unwrap_or_default().into_owned();
    // A name without the number of what it belongs to.
    let kind = |node| {
        format!(
            "{} {}",
            of(node, "class"),
            of(node, "id").trim_end_matches(|c: char| c.is_ascii_hexdigit() || c == '-')
        )
    };
    s.all("button, input, textarea, [tabindex]").into_iter().map(|it| (kind(it), it)).collect()
}

/// It is one more tab, nothing lies over it, and its empty box has the keyboard.
fn is_fresh(s: &Screen, tabs: usize, wher: &str) {
    let desk = &s.window.nova.desk;
    assert_eq!(desk.tabs().len(), tabs + 1, "{wher}: one more tab");
    let View::New(thing) = desk.front() else { panic!("{wher}: {:?} is in front", desk.front()) };
    let ui = &s.window.ui;
    let has = ui.focused().and_then(|it| ui.attr(it, "id")).and_then(|it| it.text()).unwrap_or_default().into_owned();
    assert_eq!((has, desk.paper(thing).text), (box_id(thing), ""), "{wher}: the caret is in its empty box");
    assert_eq!(desk.over(), Over::Nothing, "{wher}");
    let over = s.all(".sheet:not(.bye), .pop:not(.closing), .find:not(.bye), .from-nova:not(.bye)");
    assert!(over.is_empty(), "{wher}: something lies over it: {}", s.text());
    assert_eq!(
        (s.all(".pane.on .kinds").len(), s.all(".pane.on .new-page").len()),
        (1, 0),
        "{wher}: it is the same one"
    );
}

#[test]
fn a_new_tab_by_key_is_the_same_from_every_place_that_can_have_the_keyboard() {
    let mut s = Screen::new();
    let page = crate::pages::tests::page(&mut s);
    let shell = crate::terminal::tests::shell(&mut s);
    let keep = tabs(&s);
    fresh(&mut s);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let talk = s.window.nova.here().unwrap();
    let go = |s: &mut Screen, view| {
        s.window.nova.act(|d| d.go(view));
        s.window.nova.focus_box();
        s.run(100.0);
    };
    let scenes: [(&str, &dyn Fn(&mut Screen)); 22] = [
        ("a talk", &|_| {}),
        ("a page", &|s| go(s, View::Thing(page))),
        ("the find in a page", &|s| {
            go(s, View::Thing(page));
            s.key(Key::Char('f'), CTRL);
        }),
        ("an address", &|s| {
            go(s, View::Thing(page));
            // It is still being typed when one comes back.
            if s.all(".pane.on .page-types").is_empty() {
                s.press(".pane.on .page-address");
            }
        }),
        ("a new page", &|s| {
            fresh(s);
            s.press("#new-page");
        }),
        ("a terminal", &|s| go(s, View::Thing(shell))),
        ("the changes", &|s| go(s, View::Changes(talk))),
        ("a plan", &|s| go(s, View::Plan(talk))),
        ("the inbox", &|s| s.press("#control")),
        ("the usage", &|s| s.press("#usage")),
        ("the settings", &|s| s.press("#settings")),
        ("find", &|s| s.press("#find")),
        ("find with words", &|s| {
            s.press("#find");
            s.types("hello");
        }),
        ("nova over all", &|s| s.key(Key::Char('j'), Modifiers { primary: true, ..Default::default() })),
        ("nova's talk", &|s| s.press("#nova-tile")),
        ("the models", &|s| s.press("[id^=model-]")),
        ("a menu of the box", &|s| s.press("[id^=plus-]")),
        ("a menu of a tab", &|s| {
            let tab = s.one(".tab.on");
            s.press_with(tab, PointerButton::Secondary);
        }),
        ("a menu of a session", &|s| {
            let row = s.all(".session")[0];
            s.press_with(row, PointerButton::Secondary);
        }),
        ("a name that is changed", &|s| {
            let row = s.all(".session")[0];
            s.press_with(row, PointerButton::Secondary);
            s.run(100.0);
            s.choose("Rename");
        }),
        ("a half beside a talk", &|s| s.window.nova.act(|d| _ = d.split(Side::Right))),
        ("a new tab with words", &|s| {
            fresh(s);
            s.types("half a sentence");
        }),
    ];
    let mut seen = HashSet::new();
    let mut pressed = 0;
    for (name, goes) in scenes {
        // As it opens, and then with the keyboard on each thing in it that no scene before had.
        let mut wher = Some(format!("{name}, as it opens"));
        loop {
            // The talk alone.
            closes_all_but(&mut s, &keep);
            s.window.nova.shut();
            s.window.nova.act(|d| d.go(View::Thing(talk)));
            s.window.nova.focus_box();
            s.run(250.0);
            goes(&mut s);
            s.run(250.0);
            let wher = match wher.take() {
                Some(it) => it,
                None => {
                    let next = places(&s).into_iter().find(|(kind, node)| {
                        // What cannot have it, does not get it.
                        seen.insert(kind.clone()) && {
                            s.window.ui.focus(*node);
                            s.window.ui.focused() == Some(*node)
                        }
                    });
                    let Some((kind, _)) = next else { break };
                    format!("{name}, {kind:?}")
                }
            };
            // An empty one in front is the new one.
            let desk = &s.window.nova.desk;
            let empty = matches!(desk.front(), View::New(it) if desk.paper(it).text.is_empty());
            let alone = desk.tab().is_some_and(|it| it.panes().len() == 1);
            let tabs = desk.tabs().len() - usize::from(empty && alone);
            fresh(&mut s);
            is_fresh(&s, tabs, &wher);
            pressed += 1;
        }
    }
    println!("pressed in {pressed} places");
    assert!(pressed > 60, "only {pressed} places were found");
}

/// A new tab with both lists under it.
fn with_lists(s: &mut Screen) {
    for words in ["say The button sends the order once now.", "say The page has a title.", "choose Red, Green\nwait"] {
        fresh(s);
        s.say(words);
        s.until(words, |s| !s.all(".answer, .question").is_empty());
    }
    closes_all_but(s, &[]);
    s.run(200.0);
    fresh(s);
}

#[test]
fn what_a_new_tab_can_be_stands_in_the_middle_under_its_box() {
    let mut s = Screen::new();
    with_lists(&mut s);
    for wide in [700.0, 900.0, 1440.0, 1920.0] {
        for gone in [&[][..], &["#new-terminal"], &["#new-page", "#new-project"]] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            for it in gone {
                let it = s.one(it);
                s.window.ui.set_style(it, "display: none");
            }
            s.run(200.0);
            let of = |s: &mut Screen, what: &str| {
                let it = s.one(what);
                s.rect(it)
            };
            let under = of(&mut s, ".fresh .box");
            let all: Vec<_> = s.all(".kind").into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect();
            // A page, a terminal, a drawing and a project.
            assert_eq!(all.len(), 4 - gone.len());
            let ends = all.last().map_or(0.0, |it| it[0] + it[2]);
            assert!(
                (all[0][0] + ends - under[0] * 2.0 - under[2]).abs() < 1.0,
                "in the middle at {wide} without {gone:?}: {all:?} under {under:?}"
            );
            let gaps: Vec<_> = all.windows(2).map(|it| it[1][0] - it[0][0] - it[0][2]).collect();
            assert!(gaps.iter().all(|it| (it - gaps[0]).abs() < 0.1), "{gaps:?}");
            let lists: Vec<_> =
                s.all(".now-on, .lasts").into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[2]]).collect();
            assert_eq!(lists, [[under[0], under[2]]; 2], "the lists are as wide as the box");
            for it in gone {
                let it = s.one(it);
                s.window.ui.set_style(it, "");
            }
        }
    }
}

/// To be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_a_new_tab_with_its_lists() {
    let mut s = Screen::new();
    with_lists(&mut s);
    s.shots("new-lists", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
}

#[test]
fn a_new_tab_has_what_one_could_go_on_with_and_the_keys_walk_through_it() {
    let mut s = Screen::new();
    for words in ["say One", "say Two", "choose Red, Green\nwait"] {
        fresh(&mut s);
        s.say(words);
        s.until(words, |s| !s.all(".answer, .question").is_empty());
    }
    let asks = s.window.nova.here().unwrap();
    let rows = |s: &Screen| s.each(".others .goes-first");
    fresh(&mut s);
    // Two of the three stand in a tab, and are there already.
    s.until("only one", |s| rows(s).len() == 1);
    closes_all_but(&mut s, &[]);
    s.run(200.0);
    fresh(&mut s);
    assert_eq!((s.each(".now-on .goes-first").len(), s.each(".others h3")), (1, vec!["Continue with".to_owned()]));
    let names = rows(&s);
    assert_eq!(names.len(), 3, "{}", s.text());
    let ends: Vec<_> = s.all(".others .goes-when").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
    let row = s.rect(s.all(".others .goes")[0]);
    let all: Vec<_> = s.all(".others .goes").into_iter().map(|it| s.rect(it)).collect();
    assert_eq!(ends, [row[0] + row[2] - 12.0; 3], "when it was stands at the right, one under the other: {all:?}");
    let two = s.each(".others .goes").iter().position(|it| it.contains("Two")).expect("the talk about two");
    // Down goes into them, and up out of the first one back into the box.
    let has = |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
    s.key(Key::Down, PLAIN);
    assert!(has(&s).starts_with(&names[0]), "{} has the keyboard", has(&s));
    s.key(Key::Down, PLAIN);
    assert!(has(&s).starts_with(&names[1]));
    s.key(Key::Up, PLAIN);
    s.key(Key::Up, PLAIN);
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.ui.focused(), Some(s.one(&format!("#{}", box_id(here)))));
    for _ in 0..=two {
        s.key(Key::Down, PLAIN);
    }
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert!(s.says(".answer").contains("Two"), "{}", s.text());
    let tabs = s.window.nova.desk.tabs().len();
    fresh(&mut s);
    s.window.ui.focus(s.all(".now-on .goes")[0]);
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(
        (s.window.nova.here(), s.window.nova.desk.tabs().len()),
        (Some(asks), tabs),
        "it took the place of the one that was only looked at"
    );
}

#[test]
fn a_session_is_found_by_its_name_where_one_types() {
    let mut s = Screen::new();
    fresh(&mut s);
    s.say("say Lanterns");
    s.until("an answer", |s| !s.all(".answer").is_empty());
    let talk = s.window.nova.here().unwrap();
    fresh(&mut s);
    s.types("lanterns");
    let at = s.each(".ways .goes-first").iter().position(|it| it.to_lowercase().contains("lanterns"));
    let at = at.unwrap_or_else(|| panic!("{:?}", s.each(".ways .goes")));
    assert!(at > 0, "an agent or the web is likelier");
    (0..at).for_each(|_| s.key(Key::Down, PLAIN));
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(s.window.nova.here(), Some(talk));
}

#[test]
fn what_is_typed_says_what_enter_does_and_down_means_another() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    // The very first look for agents has a box of its own height; it is over before one types.
    s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
    let place = |s: &mut Screen| {
        let node = s.one(".fresh .box");
        s.rect(node)
    };
    let first = place(&mut s);
    let ways = |s: &Screen| (s.says(".ways .goes.at .goes-first"), s.all(".ways .goes").len());
    let home = std::env::home_dir().unwrap();
    let here = home.file_name().unwrap().to_string_lossy().into_owned();
    for (typed, does) in [
        ("example.test", "Open example.test".to_owned()),
        ("$ make it so", "Run make it so".into()),
        ("git status", "Run git status".into()),
        ("~", format!("Work in {here}")),
        (&*home.to_string_lossy(), format!("Work in {here}")),
        ("/no/such/folder", "Ask ".into()),
        ("make it faster", "Ask ".into()),
        ("why is the shop slow?", "Ask ".into()),
    ] {
        s.instead(typed);
        let (now, all) = ways(&s);
        assert!(now.starts_with(&does), "{typed:?} does {now:?} and not {does:?}");
        assert!((1..=5).contains(&all), "{typed:?}: {all}");
        assert_eq!(place(&mut s), first, "{typed:?}: typing moves nothing");
        assert!(s.all(".kinds, .lasts").is_empty(), "{typed:?}: only what fits is there");
    }
    // Down means the next one, Up the one before, and what one typed stays.
    s.instead("git status");
    s.key(Key::Down, PLAIN);
    assert!(ways(&s).0.starts_with("Ask "), "{:?}", ways(&s));
    s.types(" of the shop");
    assert!(ways(&s).0.starts_with("Ask "), "an agent stays meant while the words go on");
    s.key(Key::Up, PLAIN);
    assert_eq!(ways(&s).0, "Run git status of the shop");
    // An empty box has forgotten it.
    s.key(Key::Down, PLAIN);
    s.takes_all();
    s.backspace();
    assert_eq!(s.all(".kinds").len(), 1, "what is there for an empty box is back");
    s.instead("git status");
    assert_eq!(ways(&s).0, "Run git status");
    // In words of several lines Up is the caret's as long as the first way is meant.
    s.instead(&"why is the shop so slow ".repeat(8));
    let caret = |s: &Screen| s.window.ui.node(s.one(".fresh .field")).input().caret();
    let end = caret(&s);
    s.does(stencil_ui::InputEvent::Command(stencil_ui::EditCommand::MoveUp { extend: false }));
    let by_command = caret(&s);
    s.instead(&"why is the shop so slow ".repeat(8));
    s.key(Key::Down, PLAIN);
    assert_eq!(caret(&s), end);
    s.key(Key::Up, PLAIN);
    assert_eq!(caret(&s), end, "it went back to the first way");
    assert!(!s.takes(stencil_ui::InputEvent::KeyDown {
        key: Key::Up,
        mods: PLAIN,
        repeat: false,
        physical: Default::default()
    }));
    assert!(by_command < end, "there is a line above");
    s.instead("git status");
    // Enter does what is lit: for an agent, though it looks like a command.
    s.key(Key::Down, PLAIN);
    let thing = s.window.nova.here().unwrap();
    s.key(Key::Enter, PLAIN);
    s.until("a session", |s| s.window.nova.desk.thing(thing).is_some_and(nova_model::Thing::is_thread));
    fresh(&mut s);
    s.types("example.test");
    s.press(".ways .goes.at");
    s.run(64.0);
    assert!(s.says(".page-address").starts_with("example.test"), "{}", s.text());
}

#[test]
fn a_folder_that_is_typed_is_the_project_and_the_box_is_for_the_words() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let folder = s.folder().join("Corner shop");
    std::fs::create_dir(&folder).unwrap();
    s.types(&format!("{}/", folder.to_string_lossy()));
    assert_eq!(s.says(".ways .goes.at .goes-second"), folder.to_string_lossy(), "one folder has one name");
    assert_eq!(s.says(".ways .goes.at .goes-first"), "Work in Corner shop");
    s.key(Key::Enter, PLAIN);
    let thing = s.window.nova.here().unwrap();
    s.until("the project", |s| s.window.nova.desk.paper(thing).project == Some("Corner shop"));
    assert_eq!((s.window.nova.desk.paper(thing).text, s.window.nova.desk.thing(thing).is_none()), ("", true));
    s.types("hello");
    assert_eq!(s.window.nova.desk.paper(thing).text, "hello", "the caret is in the box");
}

/// An absolute path took the place of the folder, so any file of the computer was one of the project, and each letter of a
/// path to a server waited for the network.
#[test]
fn only_what_lies_in_the_project_is_a_file_of_it() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let folder = s.folder().join("Corner shop");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/till.txt"), "in it").unwrap();
    let beside = s.folder().join("beside.txt");
    std::fs::write(&beside, "not in it").unwrap();
    fresh(&mut s);
    let thing = s.window.nova.here().unwrap();
    let whole = folder.to_string_lossy().into_owned();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Corner shop", Some(whole));
        d.choose_project(thing, project);
    });
    s.run(48.0);
    let is_file = |s: &Screen, typed: &str| super::file(&s.window.nova, thing, typed).is_some();
    for typed in ["src/till.txt", "./src/till.txt"] {
        assert!(super::stays(typed) && is_file(&s, typed), "{typed}");
    }
    let beside = beside.to_string_lossy().into_owned();
    for typed in ["/etc/hosts", "../beside.txt", "src/../../beside.txt", "//server/share/a.txt", &*beside] {
        // Said without a look at the disk.
        assert!(!super::stays(typed), "{typed} leads out of it");
        assert!(!is_file(&s, typed), "{typed} is no file of the project");
    }
    #[cfg(windows)]
    assert!(!super::stays(r"\\server\share\a.txt") && !super::stays(r"C:a.txt") && !super::stays(r"\a.txt"));
}

#[test]
fn the_box_of_a_new_tab_grows_with_what_one_types() {
    let mut s = Screen::new();
    fresh(&mut s);
    let high = |s: &mut Screen| {
        let node = s.one(".fresh .box");
        s.rect(node)[3]
    };
    assert_eq!(high(&mut s), 88.0);
    for _ in 0..4 {
        s.types("a line of it");
        s.does(stencil_ui::InputEvent::Command(stencil_ui::EditCommand::InsertNewline));
    }
    s.run(200.0);
    assert!(high(&mut s) > 150.0, "{}", high(&mut s));
}

fn data_folder(s: &Screen, below: &str) -> std::path::PathBuf {
    s.folder().join("disk").join(below)
}

fn project(s: &Screen) -> Option<&str> {
    s.window.nova.desk.paper(s.window.nova.here()?).project
}

#[test]
fn a_folder_is_there_at_once_or_after_a_word_of_its_name() {
    let mut s = Screen::with(|data| {
        for it in ["papers/tea shop", "code/tea-house/.git", "code/coffee/.git"] {
            std::fs::create_dir_all(data.join("disk").join(it)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let used = tempfile::tempdir().unwrap();
    crate::talk::projects::of(&mut s.window.nova, used.path());
    s.run(64.0);
    s.types("make it blue");
    s.press("[id^=project-]");
    s.run(200.0);
    let rows = |s: &Screen| s.each(".sheet:not(.bye) .folder-name");
    let last = used.path().file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!((rows(&s)[0].clone(), rows(&s).len()), (last, 2), "what one has, and the way of the system");
    s.types("tea");
    s.until("they were found", |s| rows(s).len() == 3);
    assert_eq!(rows(&s)[..2], ["tea-house", "tea shop"], "a repository is first");
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!((project(&s), s.typed(".field")), (Some("tea shop"), "make it blue"), "what one typed stays");
    // A path goes on with what is there, and Escape changes nothing.
    s.press("[id^=project-]");
    s.types(&format!("{}/cof", s.folder().join("disk/code").display()));
    // What stood there stays until the disk answers.
    s.until("the path was read", |s| rows(s)[0] == "coffee");
    s.key(Key::Escape, PLAIN);
    s.run(200.0);
    assert_eq!(project(&s), Some("tea shop"));
    // The last line is the window of the system, also by key.
    s.press("[id^=project-]");
    s.types("nothing is called so");
    assert_eq!(rows(&s).len(), 1);
    // While the disk is walked it may still come, and nothing is lit.
    s.until("the disk was walked", |s| !s.all(".folder-row.on").is_empty());
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    let (_, then) = s.window.nova.take_dialogs().pop().expect("the window of the system");
    let coffee = data_folder(&s, "code/coffee");
    then(&mut s.window.nova, vec![coffee]);
    s.run(64.0);
    assert_eq!(project(&s), Some("coffee"));
}

/// Its folder is called something else, and as many folders as the list has lines begin with that very name.
#[test]
fn a_project_is_found_by_its_name_before_the_folders_of_the_disk() {
    let mut s = Screen::with(|data| {
        for n in 0..8 {
            std::fs::create_dir_all(data.join(format!("disk/code/shop-{n}/.git"))).unwrap();
        }
        std::fs::create_dir_all(data.join("disk/code/backend/.git")).unwrap();
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let backend = data_folder(&s, "code/backend");
    let shop = crate::talk::projects::of(&mut s.window.nova, &backend);
    s.window.nova.act(|d| d.rename_project(shop, "Shop"));
    s.until("its name", |s| s.window.nova.desk.project(shop).is_some_and(|it| it.name == "Shop"));
    s.press("#new-project");
    s.types("shop");
    let rows = |s: &Screen| s.each(".sheet:not(.bye) .folder-name");
    s.until("the disk was walked", |s| rows(s).len() >= 9);
    assert_eq!(rows(&s)[0], "Shop", "{:?}", rows(&s));
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    assert_eq!(project(&s), Some("Shop"));
}

#[test]
fn a_folder_is_let_go_over_the_box_or_anywhere_in_the_window() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let made = |s: &Screen, name: &str| {
        let it = s.folder().join(name);
        std::fs::create_dir(&it).unwrap();
        it
    };
    let toss = |s: &mut Screen, over: &str, file: std::path::PathBuf| {
        let (x, y) = s.middle(s.one(over));
        let (allowed, mods) = (DragOps::COPY, Modifiers::default());
        s.does(InputEvent::DragEnter { x, y, kinds: DragKinds { files: 1, text: false, urls: false }, allowed, mods });
        s.does(InputEvent::DragOver { x, y, allowed, mods });
        s.run(32.0);
        s.does(InputEvent::Drop { x, y, data: DragData { files: vec![file], ..Default::default() }, op: DropOp::Copy });
        s.run(200.0);
        assert!(s.all(".window-takes, .talk-takes").is_empty());
    };
    let tabs_before = tabs(&s).len();
    let shop = made(&s, "shop");
    toss(&mut s, ".fresh .box", shop);
    assert_eq!((project(&s), tabs(&s).len()), (Some("shop"), tabs_before));
    assert!(
        s.window.nova.desk.paper(s.window.nova.here().unwrap()).files.is_empty(),
        "it is where one works, and not a file to read"
    );
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let talk = s.window.nova.here();
    let tea = made(&s, "tea");
    toss(&mut s, ".left", tea);
    assert_eq!(project(&s), Some("tea"));
    assert_ne!(s.window.nova.here(), talk, "it is a session of its own");
    s.types("a");
    assert_eq!(s.typed(".pane.on .field"), "a", "the caret is in its box");
}

/// A folder that is let go beside the box of an empty tab is for that tab. Nobody aims at a box to say where they work, and
/// while the agents are looked for the box may just find its place.
#[test]
fn a_folder_let_go_beside_an_empty_box_is_for_it_and_makes_no_second_tab() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    let (here, before) = (s.window.nova.here(), tabs(&s).len());
    s.types("make it blue");
    for (over, name) in [(".left", "shop"), (".top", "tea")] {
        let folder = s.folder().join(name);
        std::fs::create_dir(&folder).unwrap();
        let (x, y) = s.middle(s.one(over));
        let (allowed, mods) = (DragOps::COPY, Modifiers::default());
        s.does(InputEvent::DragEnter { x, y, kinds: DragKinds { files: 1, text: false, urls: false }, allowed, mods });
        s.does(InputEvent::Drop {
            x,
            y,
            data: DragData { files: vec![folder], ..Default::default() },
            op: DropOp::Copy,
        });
        s.run(200.0);
        assert_eq!((project(&s), tabs(&s).len(), s.window.nova.here()), (Some(name), before, here), "{over}");
        assert_eq!(s.typed(".pane.on .field"), "make it blue", "what one typed stays");
    }
}

/// 25 December: "We just need to differentiate when to search Google or not."
#[test]
fn a_name_is_for_the_web_an_order_for_an_agent_and_tab_turns_it() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
    let web = format!("Search {}", s.window.nova.desk.searches().0);
    let both = |s: &Screen| {
        let (first, keys) = (s.each(".ways .goes-first"), s.each(".ways .goes-when"));
        (first[0].clone(), first[1].clone(), [keys[0].clone(), keys[1].clone()])
    };
    s.types("Ada Lovelace");
    let (first, second, keys) = both(&s);
    assert!(first == web && second.starts_with("Ask "), "{first}, {second}");
    assert_eq!(keys, ["Enter", "Tab"]);
    s.instead("make the button blue");
    let (first, second, keys) = both(&s);
    assert!(first.starts_with("Ask ") && second == web, "{first}, {second}");
    assert_eq!(keys, ["Enter", "Tab"]);
    // Tab means the other one, also while the words go on, and once more the first.
    s.key(Key::Tab, PLAIN);
    s.types(" now");
    assert_eq!((s.says(".ways .goes.at .goes-first"), both(&s).2), (web.clone(), ["Tab".into(), "Enter".into()]));
    s.key(Key::Tab, PLAIN);
    assert!(s.says(".ways .goes.at .goes-first").starts_with("Ask "));
    // Who asks an agent for a name twice, means that with names.
    for n in 0..2 {
        s.instead("Ada Lovelace");
        assert_eq!(both(&s).0, web, "{n}");
        s.key(Key::Tab, PLAIN);
        s.key(Key::Enter, PLAIN);
        s.run(200.0);
        fresh(&mut s);
    }
    s.types("Grace Hopper");
    assert!(both(&s).0.starts_with("Ask "));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_folders() {
    let mut s = Screen::with(|data| {
        for it in [
            "papers/tea shop",
            "code/tea-house/.git",
            "code/teapot-site/.git",
            "code/coffee/.git",
            "code/old/tea notes",
        ] {
            std::fs::create_dir_all(data.join("disk").join(it)).unwrap();
        }
    });
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for it in ["code/coffee", "papers/tea shop"] {
        let path = data_folder(&s, it);
        crate::talk::projects::of(&mut s.window.nova, &path);
    }
    for (wide, high) in [(900.0, 700.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(100.0);
        for typed in ["", "tea"] {
            s.press("#new-project");
            s.types(typed);
            s.run(600.0);
            s.still(&format!("folders-{wide}-{typed}"));
            s.key(Key::Escape, PLAIN);
            s.run(300.0);
        }
        for (name, typed) in [("web", "Ada Lovelace"), ("ask", "make the button blue")] {
            s.instead(typed);
            s.still(&format!("ways-{wide}-{name}"));
        }
        s.takes_all();
        s.backspace();
    }
}

/// A pretend list: what an engine says of this session.
pub fn runs(s: &mut Screen, talk: ThingId, all: &[(&str, u16, Option<&str>)]) -> Vec<nova_model::JobId> {
    use nova_model::{Down, Job, JobId, JobKind, JobState, Port};
    let jobs: Vec<_> = all
        .iter()
        .zip(1..)
        .map(|((words, port, page), n)| Job {
            id: JobId(uuid::Uuid::from_u128(n)),
            thing: talk,
            kind: if *port > 0 { JobKind::Server } else { JobKind::Command },
            words: (*words).into(),
            folder: "/shop".into(),
            call: None,
            terminal: None,
            ports: (*port > 0).then(|| Port { port: *port, page: page.map(Into::into) }).into_iter().collect(),
            since: crate::nova::now() - 180_000 + n as i64,
            state: JobState::Runs,
            settled: false,
            idle: None,
        })
        .collect();
    let ids = jobs.iter().map(|it| it.id).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(jobs)));
    s.run(200.0);
    ids
}

pub const FIVE: [(&str, u16, Option<&str>); 5] = [
    ("npm run dev", 5173, Some("Shop")),
    ("npm run docs", 4000, Some("Docs of the shop")),
    ("node tools/mcp.js", 7001, None),
    ("cargo watch -x test", 0, None),
    ("tail -f server.log", 0, None),
];

/// The owner, 25 December: "when you open a new tab side by side you can see the running servers active in your chat."
#[test]
fn a_new_tab_in_a_side_shows_what_runs_and_a_press_opens_it_there() {
    let mut s = Screen::new();
    s.say("say See [it](http://127.0.0.1:5173/).");
    s.until("it rests", |s| !s.all(".answer a").is_empty() && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    runs(&mut s, talk, &FIVE);
    assert_eq!(s.says(".side-many"), "5");
    s.press(".side-turns");
    s.run(300.0);
    assert_eq!(
        s.each(".run .goes-first"),
        ["Shop", "Docs of the shop", "node tools/mcp.js", "cargo watch -x test", "tail -f server.log"]
    );
    assert_eq!(s.each(".run .goes-second")[..4], ["localhost:5173", "localhost:4000", "localhost:7001", ""]);
    assert_eq!(s.each(".run .goes-when")[0], "3 min");
    // One that answers with no page is there, and opens none.
    let mcp = s.all(".run .goes")[2];
    s.press_with(mcp, PointerButton::Primary);
    s.run(200.0);
    assert_eq!((s.all(".tool").len(), s.all(".in-side").len()), (1, 1));
    // The page takes the place of the new tab, and the same server by another name is the same one.
    let shop = s.all(".run .goes")[0];
    s.press_with(shop, PointerButton::Primary);
    s.run(300.0);
    assert_eq!((s.each(".tool-name"), s.all(".in-side").len()), (vec!["localhost:5173".to_owned()], 0));
    s.press(".answer a");
    s.run(200.0);
    assert_eq!(s.all(".tool").len(), 1);
    // Hidden, its page and the server are one thing.
    s.press(".side-turns");
    s.run(200.0);
    assert_eq!(s.says(".side-many"), "5");
    // Nothing runs: no heading and no number but that of the page.
    runs(&mut s, talk, &[]);
    assert_eq!(s.says(".side-many"), "1");
    s.press(".side-turns");
    s.press("[id^=\"adds-\"]");
    s.run(200.0);
    assert_eq!((s.all(".in-side .head").len(), s.all(".run").len(), s.all(".side-many").len()), (0, 0, 0));
}

#[test]
fn what_comes_and_goes_while_one_looks_moves_nothing_under_the_pointer() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    runs(&mut s, talk, &FIVE);
    s.press(".side-turns");
    s.run(300.0);
    let watch = s.all(".run .goes")[3];
    let tops = |s: &mut Screen| {
        s.all(".fresh .box, .run, .in-side .head, .in-side .kinds")
            .into_iter()
            .map(|it| s.rect(it)[1])
            .collect::<Vec<_>>()
    };
    let was = s.rect(watch);
    let all = tops(&mut s);
    s.over(watch);
    s.run(100.0);
    assert_eq!((s.rect(watch), tops(&mut s)), (was, all.clone()), "to point at it moves nothing");
    // The first one ends, and so does nothing else.
    let left = nova_model::Down::Jobs(s.window.nova.desk.jobs_of(talk).into_iter().skip(1).cloned().collect());
    s.window.nova.act(|d| d.hear(nova_desk::HERE, left));
    s.run(100.0);
    assert_eq!(tops(&mut s), all, "{:?}", s.each(".run"));
    assert_eq!((s.rect(watch), s.each(".run .goes-when")[0].as_str(), s.all(".run").len()), (was, "Ended", 5));
    let box_ = s.one(".answer");
    s.over(box_);
    s.run(100.0);
    assert_eq!((s.all(".run").len(), s.each(".run .goes-first")[0].as_str()), (4, "Docs of the shop"));
}

/// The engine looks every two seconds what runs. A terminal got another row in that moment, and a press on it was lost.
#[test]
fn a_press_on_a_terminal_counts_also_when_it_turns_out_what_runs_there_meanwhile() {
    use nova_model::{Job, JobId, JobKind, JobState};
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.press(".side-turns");
    s.press("#new-terminal");
    s.run(200.0);
    let id = s.window.nova.desk.front().thing().unwrap();
    s.window.nova.by_itself();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Jobs(vec![])));
    s.press("[id^=\"adds-\"]");
    s.run(200.0);
    assert_ne!(s.window.nova.desk.front(), View::Thing(id));
    let (x, y) = s.middle(s.one(".in-side .goes"));
    let (pointer, button) = (stencil_ui::Pointer::default(), PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods: PLAIN });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods: PLAIN });
    s.frame();
    let job = Job {
        id: JobId(uuid::Uuid::from_u128(1)),
        thing: talk,
        kind: JobKind::Command,
        words: "npm run dev".into(),
        folder: "/shop".into(),
        call: None,
        terminal: Some(id),
        ports: vec![],
        since: crate::nova::now(),
        state: JobState::Runs,
        settled: false,
        idle: None,
    };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Jobs(vec![job])));
    s.frame();
    assert_eq!(s.each(".in-side .goes-first"), ["npm run dev"]);
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods: PLAIN });
    s.run(100.0);
    assert_eq!(s.window.nova.desk.front(), View::Thing(id));
}

/// What begins while one points comes last, whatever it runs in. Else a press on the server ends on what the agent began.
#[test]
fn what_begins_while_one_points_comes_last_whatever_it_runs_in() {
    use nova_model::{Down, Job, JobId, JobKind, JobState, Port};
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.press(".side-turns");
    s.press("#new-terminal");
    s.run(200.0);
    let id = s.window.nova.desk.front().thing().unwrap();
    s.window.nova.by_itself();
    let job = |n: u128, words: &str, port: Option<u16>, terminal| Job {
        id: JobId(uuid::Uuid::from_u128(n)),
        thing: talk,
        kind: if port.is_some() { JobKind::Server } else { JobKind::Command },
        words: words.into(),
        folder: "/shop".into(),
        call: None,
        terminal,
        ports: port.map(|port| Port { port, page: None }).into_iter().collect(),
        since: crate::nova::now() + n as i64,
        state: JobState::Runs,
        settled: false,
        idle: None,
    };
    let server = job(1, "npm run dev", Some(5173), Some(id));
    let command = job(2, "cargo watch -x test", None, None);
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(vec![server.clone()])));
    s.press("[id^=\"adds-\"]");
    s.run(200.0);
    let line = s.one(".run .goes");
    let was = s.rect(line);
    s.over(line);
    s.run(100.0);
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(vec![server, command])));
    s.run(100.0);
    assert_eq!(s.each(".run .goes-first"), ["npm run dev", "cargo watch -x test"], "under the hand");
    assert_eq!(s.rect(line), was, "it moved under the hand");
    let away = s.one(".answer");
    s.over(away);
    s.run(100.0);
    assert_eq!(s.each(".run .goes-first"), ["npm run dev", "cargo watch -x test"], "at rest what listens is first");
}

/// Two terminals stand there, and under the hand it turns out what runs in the second. It stays the second.
#[test]
fn a_terminal_keeps_its_place_under_the_hand_when_it_turns_out_what_runs_there() {
    use nova_model::{Down, Job, JobId, JobKind, JobState, Port};
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.press(".side-turns");
    s.press("#new-terminal");
    s.run(200.0);
    s.press("[id^=\"adds-\"]");
    s.press("#new-terminal");
    s.run(200.0);
    let second = s.window.nova.desk.front().thing().unwrap();
    s.window.nova.by_itself();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(vec![])));
    s.press("[id^=\"adds-\"]");
    s.run(200.0);
    assert_eq!(s.all(".run .goes").len(), 2, "{:?}", s.each(".run"));
    let line = s.all(".run .goes")[0];
    s.over(line);
    s.run(100.0);
    let server = Job {
        id: JobId(uuid::Uuid::from_u128(1)),
        thing: talk,
        kind: JobKind::Server,
        words: "npm run dev".into(),
        folder: "/shop".into(),
        call: None,
        terminal: Some(second),
        ports: vec![Port { port: 5173, page: None }],
        since: crate::nova::now(),
        state: JobState::Runs,
        settled: false,
        idle: None,
    };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Jobs(vec![server])));
    s.run(100.0);
    let names = s.each(".run .goes-first");
    assert_eq!((names.len(), names[1].as_str()), (2, "npm run dev"), "it keeps its place: {names:?}");
    let away = s.one(".answer");
    s.over(away);
    s.run(100.0);
    assert_eq!(s.each(".run .goes-first")[0], "npm run dev", "at rest what listens is first");
}

/// From the first of them that one sees to the end of the last.
fn ends(s: &mut Screen, what: &str) -> [f32; 2] {
    let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect();
    [all.first().unwrap()[0], all.last().map(|it| it[0] + it[2]).unwrap()]
}

/// What runs stands still under the pointer. Whoever goes elsewhere by key with the pointer on it, and comes back with it
/// somewhere else, sees what runs now.
#[test]
fn what_ended_is_not_kept_for_a_pointer_that_is_gone() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    runs(&mut s, talk, &FIVE);
    s.press(".side-turns");
    s.run(300.0);
    s.over(s.all(".run .goes")[3]);
    s.run(100.0);
    s.window.nova.act(|d| d.go(View::Control));
    s.until("the Inbox", |s| s.all(".run").is_empty());
    s.over_nothing();
    let left = nova_model::Down::Jobs(s.window.nova.desk.jobs_of(talk).into_iter().skip(1).cloned().collect());
    s.window.nova.act(|d| d.hear(nova_desk::HERE, left));
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.until("what runs", |s| !s.all(".run").is_empty());
    s.over_nothing();
    s.run(300.0);
    assert_eq!(s.each(".run .goes-first").len(), 4, "{:?}", s.each(".run"));
}

/// A talk that changed three files, and a new tab beside it for one who knows some sites.
pub fn beside_a_talk() -> Screen {
    let mut s = Screen::new();
    s.say("edit README.md one\nedit make.sh one\nedit lines.txt one\nsay Done.");
    s.until("it rests", |s| s.says(".answer").contains("Done") && s.window.nova.desk.running().is_empty());
    let long = "The shop of the street: tea, cups and what else one drinks from in winter, with all that was said";
    for (address, title) in [
        ("https://news.example.test/home", "News"),
        ("https://shop.example.test/tea/cups/winter/what-was-said-about-it", long),
        ("https://mail.example.test/", "Mail"),
    ] {
        crate::pages::was_at(&mut s.window.nova, address, title);
    }
    s.press(".side-turns");
    s.run(300.0);
    s
}

/// Beside a talk as anywhere else: what a new tab can be, what changed last and the sites stand in the middle under the box, and
/// the list begins with its words.
#[test]
fn beside_a_talk_the_row_stands_in_the_middle_and_the_list_begins_with_the_words_of_the_box() {
    let mut s = beside_a_talk();
    for wide in [1440.0, 1100.0, 920.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        let x = |s: &mut Screen, what: &str| {
            let it = s.all(what)[0];
            s.rect(it)
        };
        // What one types begins 12 inside the field, and its hint a space further, behind the caret. A sign is drawn 2
        // inside its place, and it is the drawing that one sees.
        let field = s.all(".pane .field").into_iter().map(|it| s.rect(it)[0]).fold(0.0, f32::max) + 12.0;
        let paper = s.all(".fresh .box").pop().map(|it| s.rect(it)).unwrap();
        let row = ends(&mut s, ".in-side .kinds:not(.made-line) > *");
        let made = ends(&mut s, ".in-side .made-line > *");
        let sites = ends(&mut s, ".in-side ~ .sites .site");
        for (what, [from, to]) in [("the row", row), ("changed last", made), ("the sites", sites)] {
            let off = (from + to) / 2.0 - paper[0] - paper[2] / 2.0;
            assert!(off.abs() < 1.0, "{wide}: {what} is {off} beside the middle: {from} to {to} under {paper:?}");
        }
        assert!(s.all(".bring-first").is_empty(), "nothing else is offered beside a talk");
        // The row belongs to the box, and the sites stand by themselves.
        let (kind, first) = (x(&mut s, ".made-last"), x(&mut s, ".in-side ~ .sites .site"));
        assert!(first[1] + 4.0 - (kind[1] + kind[3]) >= 16.0, "{wide}: {kind:?} {first:?}");
        // While one types, only what Enter does stands there.
        let typed = s.all(".fresh .field").pop().unwrap();
        s.press_with(typed, stencil_ui::PointerButton::Primary);
        s.types("news");
        s.run(100.0);
        let sign = x(&mut s, ".fresh .ways .goes-picture .ico")[0] + 2.0;
        assert!(s.all(".in-side, .sites").is_empty(), "{wide}: {}", s.text());
        assert!((sign - field).abs() < 1.0, "{wide}: the list begins at {sign}, the words of the box at {field}");
        let mut seen = 0;
        for line in s.all(".fresh .ways .goes") {
            let Some(key) = s.window.ui.query_all_in(line, ".goes-key").unwrap().first().copied() else { continue };
            let Some(second) = s.window.ui.query_all_in(line, ".goes-second").unwrap().first().copied() else {
                continue;
            };
            seen += 1;
            let (key, second) = (s.rect(key), s.rect(second));
            // Its last 14 fade.
            assert!(key[0] + 8.0 - (second[0] + second[2] - 14.0) >= 12.0, "{wide}: {second:?} {key:?}");
        }
        assert!(seen > 0, "{wide}: a line with an address and a key");
        s.takes_all();
        s.backspace();
        s.run(100.0);
    }
    assert_eq!(s.says(".kinds-last"), "Recently changed");
}

/// In a narrow window the way back to the session stands before the tabs of a pane. Its name was cut at the edge of the first.
#[test]
fn the_name_of_the_way_back_fades_before_the_first_tab() {
    let mut s = beside_a_talk();
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(500.0);
    let (name, tab) = (s.one(".other .fades"), s.all(".tools .tool")[0]);
    let ([x, _, wide, _], [tab, ..]) = (s.rect(name), s.rect(tab));
    assert!(wide > 40.0 && x + wide + 3.0 <= tab, "it ends at {}, and the tab begins at {tab}", x + wide);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_new_tab_beside_a_talk() {
    let mut s = beside_a_talk();
    for dark in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", dark));
        s.shots(&format!("beside-{dark}"), &[(1440.0, 900.0), (1000.0, 800.0), (480.0, 800.0)], 500.0);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_runs() {
    let mut s = Screen::new();
    s.say("say The shop runs.");
    s.until("it rests", |s| s.says(".answer").contains("runs") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.press(".side-turns");
    for many in [0, 1, 5] {
        runs(&mut s, talk, &FIVE[..many]);
        for w in [1440.0, 1000.0, 860.0] {
            s.window.ui.set_viewport(w, 800.0, 2.0);
            s.still(&format!("runs-{many}-{w}"));
        }
    }
    s.window.ui.set_viewport(1440.0, 800.0, 2.0);
    s.run(300.0);
    let line = s.all(".run-line")[1];
    s.over(line);
    s.still("runs-pointed-1440");
}

/// Whoever pressed Page by mistake is back with one press or one key, and the row says what the tab is for.
#[test]
fn a_tab_for_a_page_becomes_one_for_an_agent_again() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    crate::pages::was_at(&mut s.window.nova, "https://news.example/", "News");
    let lit = |s: &Screen| -> Vec<String> { s.each(".pane.on .kind.on") };
    let web = |s: &Screen| crate::pages::begins(&s.window.nova, s.window.nova.desk.front().thing().unwrap());
    s.press("#new-tab");
    s.run(200.0);
    let tabs = tabs(&s).len();
    assert_eq!((lit(&s), web(&s)), (vec![], false));
    s.press("#new-page");
    s.run(200.0);
    assert_eq!((lit(&s), web(&s)), (vec!["Page".to_owned()], true), "also over what it offers");
    assert_eq!(s.all(".pane.on .site").len(), 1);
    s.key(Key::Escape, PLAIN);
    s.run(200.0);
    assert_eq!((lit(&s), web(&s)), (vec![], false));
    // With words in it Escape takes nothing away.
    s.press("#new-page");
    s.run(200.0);
    s.types("ne");
    s.key(Key::Escape, PLAIN);
    s.run(64.0);
    assert!(web(&s));
    s.takes_all();
    s.backspace();
    s.run(64.0);
    // The other way back: its press chooses who answers at once.
    s.press("#new-agent");
    s.run(300.0);
    assert_eq!((lit(&s), web(&s), s.all(".models").len()), (vec![], false, 1), "{}", s.text());
    // Of the pretend agent, which is asked with "fine" when nobody chose.
    s.types("slow");
    s.key(Key::Enter, PLAIN);
    s.run(200.0);
    let thing = s.window.nova.desk.front().thing().unwrap();
    assert_eq!(s.window.nova.desk.paper(thing).model, "slow");
    assert_eq!(s.window.nova.desk.tabs().len(), tabs, "it is the same tab all the time");
}

/// Nobody chose a project and there is one computer: neither has a word in the box. Once something is typed the four words
/// under it are gone, so the way to a project is a quiet sign in the box, and the name of it when there is one.
#[test]
fn an_empty_box_says_only_where_it_goes() {
    let mut s = Screen::new();
    s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
    let its = |s: &Screen| [".box .word", ".box .word-computer", ".box [id^=project-]"].map(|it| s.all(it).len());
    assert_eq!((its(&s), s.says(".box .word")), ([1, 0, 1], "Home".into()), "{}", s.says(".box"));
    s.types("make it blue");
    assert_eq!((its(&s), s.all(".kinds").len()), ([1, 0, 1], 0));
    let folder = tempfile::tempdir().unwrap();
    crate::talk::projects::of(&mut s.window.nova, folder.path());
    s.run(64.0);
    let name = folder.path().file_name().unwrap().to_string_lossy().into_owned();
    s.works_in(&name);
    s.run(100.0);
    assert_eq!((its(&s), s.says(".box .word")), ([1, 0, 1], name));
}

/// Once a session was in no project, "No project" stood in the box of the next one and behind "Ask", as if it was chosen. The
/// box says by its one name where it goes, also before the first one, and "Ask" says nothing of it.
#[test]
fn to_be_in_no_project_is_home_in_the_box_and_nothing_else_says_it() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    fresh(&mut s);
    let its = |s: &Screen| (s.all(".box .word").len(), s.all(".box [id^=project-]").len());
    assert_eq!((its(&s), s.says(".box .word")), ((1, 1), "Home".into()), "{}", s.says(".box"));
    s.types("make it blue");
    assert_eq!((its(&s), s.says(".box .word")), ((1, 1), "Home".into()));
    let ways = s.says(".ways");
    assert!(!ways.is_empty() && !ways.contains("No project") && !ways.contains("Home"), "{ways}");
}

const IDEAS: [&str; 4] = [
    "Find out where to see the northern lights",
    "Make a page with a tea timer",
    "Plan three dinners and the shopping list",
    "List what's in my Downloads",
];

/// Who is new here has an empty box and no idea what to write into it. The words that stand there are the words that go, also
/// where they could be meant for a search in the web, and with the first work the lines are gone.
#[test]
fn four_ideas_stand_under_the_box_until_a_first_work_was_begun() {
    for (n, words) in IDEAS.into_iter().enumerate() {
        let mut s = Screen::new();
        // The line is there before, for what it will say.
        s.until("who answers", |s| !s.says(".now-ready").is_empty());
        assert_eq!(s.each(".idea"), IDEAS);
        s.press(&format!("#idea-{n}"));
        s.until("it goes", |s| !s.all(".said").is_empty());
        // Until its agent took it, "Reads it after this step" stands under it.
        assert!(s.says(".said").starts_with(words), "{}", s.says(".said"));
        s.until("it is heard", |s| s.log().contains(words));
        assert_eq!(s.log().matches(words).count(), 1, "once");
        fresh(&mut s);
        assert!(s.all(".idea").is_empty(), "one knows now how it goes");
    }
}

/// They stand under an empty box alone: not beside a talk, not where an address is typed, not while one writes.
#[test]
fn the_ideas_give_way_for_what_one_types_and_are_reached_with_the_keys() {
    let mut s = Screen::new();
    s.until("who answers", |s| s.all(".idea").len() == 4);
    let thing = s.window.nova.here().unwrap();
    s.types("Hello");
    assert!(s.all(".idea").is_empty(), "{}", s.text());
    s.window.nova.act(|d| d.typed(thing, ""));
    s.run(200.0);
    assert_eq!(s.all(".idea").len(), 4);
    s.key(Key::Down, PLAIN);
    s.run(100.0);
    assert_eq!(s.window.ui.focused(), Some(s.all(".idea")[0]));
    s.key(Key::Down, PLAIN);
    s.key(Key::Enter, PLAIN);
    s.until("the second goes", |s| s.says(".said").starts_with(IDEAS[1]));
}
