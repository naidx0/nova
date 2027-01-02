use std::time::Instant;

use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, PointerButton};

use crate::tests::Screen;

/// From the key to a picture that is ready to be shown, in every place where one looks for something, with 20 tabs, on a copy
/// of the folder that `NOVA_BIG` names; `fill_a_folder_with_sessions` in nova-host makes it.
/// `cargo test from_the_key_to_the_picture -- --ignored --nocapture`
#[test]
#[ignore = "needs the folder that NOVA_BIG names"]
fn from_the_key_to_the_picture() {
    let big = std::path::PathBuf::from(std::env::var("NOVA_BIG").expect("a folder"));
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = Screen::with(|data| assert!(std::fs::copy(big.join("nova.db"), data.join("nova.db")).is_ok()));
    s.until("the sessions", |s| s.window.nova.desk.threads().len() > 50);
    let first = s.window.nova.desk.threads()[..20].to_vec();
    for id in first {
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(id)));
        s.window.nova.act(|d| _ = d.new_tab(nova_desk::Strip::Agent));
        s.run(50.0);
    }
    s.window.nova.focus_box();
    s.run(500.0);
    println!("{} sessions, {} tabs", s.window.nova.desk.threads().len(), s.window.nova.desk.tabs().len());
    let ctrl = |letter| (Key::Char(letter), Modifiers { primary: true, ..Modifiers::default() });
    type Opens = Box<dyn Fn(&mut Screen)>;
    let places: [(&str, Opens, &[&str]); 4] = [
        (
            "find",
            Box::new(move |s| {
                let (key, mods) = ctrl('k');
                s.key(key, mods)
            }),
            &["bare", "needle", "resto kiba", "settings"],
        ),
        ("folder", Box::new(|s| s.press("#new-project")), &["project 4", "shop"]),
        ("new tab", Box::new(|_| {}), &["ada lovelace", "make it blue"]),
        ("address", Box::new(|s| s.press("#new-page")), &["example.test", "ada lovelace"]),
    ];
    for (place, opens, all) in places {
        let began = Instant::now();
        opens(&mut s);
        s.window.ui.scene(&gpu, &mut renderer);
        println!("{place} opens after {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
        s.run(300.0);
        let (mut first, mut whole) = (vec![], vec![]);
        for says in all.iter().chain(all.iter()) {
            for letter in says.chars() {
                let began = Instant::now();
                let took = || began.elapsed().as_secs_f64() * 1000.0;
                s.does(InputEvent::Text(letter.to_string()));
                let desk = took();
                s.frame();
                let drawn = took();
                s.window.ui.scene(&gpu, &mut renderer);
                first.push(took());
                if took() > 10.0 {
                    println!(
                        "  {place} {says} {letter}: key {desk:.1}, laid out {:.1}, painted {:.1}, {} lines",
                        drawn - desk,
                        took() - drawn,
                        s.all(".hit").len()
                    );
                }
                while place == "find" && s.window.nova.desk.searching() {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                    s.frame();
                }
                s.frame();
                s.window.ui.scene(&gpu, &mut renderer);
                whole.push(took());
            }
            says.chars().for_each(|_| s.backspace());
            s.run(100.0);
        }
        for (what, mut took) in [("first", first), ("whole", whole)] {
            took.sort_by(f64::total_cmp);
            println!(
                "{place} {what}: middle {:.1} ms, nine of ten {:.1}, worst {:.1}, of {}",
                took[took.len() / 2],
                took[took.len() * 9 / 10],
                took[took.len() - 1],
                took.len()
            );
        }
        if place != "new tab" && place != "address" {
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
        }
    }
}

/// With a letter that nearly everything has, sixty lines were made for the nine that one sees.
#[test]
fn a_letter_draws_what_fits_and_the_rest_comes_when_one_goes_there() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    for n in 0..40 {
        s.window.nova.act(|d| {
            let new = d.new_tab(nova_desk::Strip::Agent);
            d.start(
                new,
                nova_model::Kind::Page { url: format!("https://example.test/{n}"), profile: nova_model::Profile::Mine },
                &format!("Bread {n}"),
            );
        });
    }
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("bread");
    s.until("they are found", |s| s.window.nova.desk.hits().count() == 40);
    s.run(64.0);
    let lines = |s: &Screen| s.all(".hit").len();
    assert_eq!(lines(&s), super::DRAWN);
    // By key to the very last one, which asks Nova.
    for _ in 0..60 {
        s.key(Key::Down, Modifiers::default());
    }
    assert!(s.says(".hit.on").starts_with("Ask Nova"), "{}", s.says(".hit.on"));
    // By wheel, too.
    s.instead("brea");
    s.run(64.0);
    let list = s.one(".hits");
    assert_eq!(s.window.ui.node(list).scroll.y, 0.0, "new words are read from the top, with their head");
    assert_eq!(lines(&s), super::DRAWN);
    for _ in 0..8 {
        s.window.ui.scroll_to(list, 0.0, 9000.0, stencil_ui::ScrollBehavior::Auto);
        s.run(64.0);
    }
    assert!(lines(&s) > 40, "{}", lines(&s));
}

/// What an answer says in Markdown is read here as plain words, and what was looked for is lit in them.
#[test]
fn what_is_found_has_no_marks_of_markdown_in_it() {
    let mut s = Screen::new();
    s.say(
        "called The payments\nsay Done.\\n\\nCards are **charged once** now, by `pay.ts`, see [the test](/tmp/t.rs).",
    );
    // While it still comes in only the question is found.
    s.until("an answer", |s| {
        let thing = s.window.nova.desk.front().thing().unwrap();
        s.says(".answer").contains("charged once") && !s.window.nova.desk.paper(thing).works
    });
    s.press("#new-tab");
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("charged once");
    s.until("it is found", |s| s.says(".hit.on .more").contains("once now"));
    assert_eq!(s.says(".hit.on .more"), "Done. Cards are charged once now, by pay.ts, see the test.");
    assert_eq!(s.each(".hit.on .more .has"), ["charged", "once"]);
}

/// A result and the same session in the list lead to a single tab.
#[test]
fn a_found_session_opens_behind_the_search_and_shift_brings_it_in_front_from_the_list() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("called The payments\nsay Cards are charged once now.");
    s.until("an answer", |s| s.says(".answer").contains("charged once") && s.window.nova.desk.running().is_empty());
    let (there, tab) = (s.window.nova.desk.front(), s.window.nova.desk.tab().unwrap().id);
    s.press("#new-tab");
    s.window.nova.act(|d| d.close_tab(tab));
    let (here, count) = (s.window.nova.desk.front(), s.window.nova.desk.tabs().len());
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("charged once");
    s.until("found", |s| s.says(".hit.on .more").contains("once now"));
    s.run(300.0);
    s.press_with(s.one(".hit.on"), PointerButton::Auxiliary);
    s.run(300.0);
    let desk = &s.window.nova.desk;
    assert_eq!((desk.front(), desk.tabs().len()), (here, count + 1));
    assert!(desk.tabs().iter().any(|tab| !tab.here && tab.main == there));
    if !s.all(".hits").is_empty() {
        s.key(Key::Escape, Modifiers::default());
    }
    s.run(300.0);
    let row = s.one(&format!("#side-{}", there.thing().unwrap()));
    s.press_modified(row, PointerButton::Auxiliary, Modifiers { shift: true, ..Modifiers::default() });
    s.run(300.0);
    assert_eq!(
        (s.window.nova.desk.front(), s.window.nova.desk.tabs().len()),
        (there, count),
        "the empty tab went when it was left"
    );
}

/// It said Ctrl on a Mac, and called the Inbox by a name that stands nowhere else.
#[test]
fn a_thing_to_do_has_the_keys_of_this_computer_and_the_name_of_its_page() {
    let mut s = Screen::new();
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("inbox");
    s.run(300.0);
    assert!(s.says(".hit").contains(&format!("Inbox{}", crate::keys::here("Ctrl+0"))), "{}", s.says(".hits"));
}

/// Other programs call them threads, and Nova did once.
#[test]
fn whoever_types_thread_finds_the_sessions() {
    let mut s = Screen::new();
    s.say("called The payments\nsay Done.");
    // At first it is called as I wrote it, and its own name comes a moment later.
    s.until("its own name", |s| s.says(".left").contains("Payments"));
    s.press("#new-tab");
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("thread");
    s.run(300.0);
    assert!(s.says(".hits").starts_with("Sessions") && s.says(".hits").contains("Payments"), "{}", s.says(".hits"));
}

fn finds(s: &mut Screen, words: &str) {
    s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.types(words);
    s.until("all was looked through", |s| !s.window.nova.desk.searching());
    s.run(300.0);
}

/// Its box had all of it in small letters, the names of files too. What is looked for is found in any case.
#[test]
fn what_goes_to_nova_stands_there_as_it_was_typed() {
    let mut s = Screen::new();
    s.until("Nova", |s| s.window.nova.desk.nova().is_some());
    finds(&mut s, "BLACK");
    assert_eq!(s.says(".hit.on .name"), "Theme: Black");
    s.does(InputEvent::Command(EditCommand::SelectAll));
    let words = "Why does CI fail for README.md?";
    s.types(words);
    s.run(300.0);
    assert!(s.says(".hits").contains(&format!("Ask Nova {words}")), "{}", s.says(".hits"));
    s.key(Key::Tab, Modifiers::default());
    s.run(300.0);
    let nova = s.window.nova.desk.nova().unwrap();
    assert_eq!(s.window.nova.desk.paper(nova).text, words);
}

/// The name of a choice did nothing but lead to Nova. Now Enter takes it.
#[test]
fn enter_on_the_name_of_a_look_puts_it_on() {
    let mut s = Screen::new();
    assert!(s.window.nova.desk.ground() == nova_desk::Ground::Night);
    finds(&mut s, "black");
    assert_eq!(s.says(".hit.on .name"), "Theme: Black");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert!(s.window.nova.desk.ground() == nova_desk::Ground::Ultra && s.all(".find").is_empty());
}

/// A key opens it under a pointer that lies there, and the line under that was lit beside the one the keys are at. The same
/// for a menu.
#[test]
fn a_pointer_that_lies_still_lights_nothing_in_what_a_key_opens() {
    let mut s = Screen::new();
    for says in ["say One", "say Two", "say Three", "say Four"] {
        s.press("#new-tab");
        s.say(says);
        s.until("it rests", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
    }
    let find = (Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
    s.key(find.0, find.1);
    s.run(300.0);
    let third = s.all(".hit")[2];
    let (x, y) = s.middle(third);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let moves = |s: &mut Screen, x: f32| {
        let (pointer, mods) = Default::default();
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(100.0);
    };
    moves(&mut s, x);
    s.key(find.0, find.1);
    s.run(300.0);
    assert_eq!((s.all(".hit.on").len(), s.all(".hit:hover").len()), (1, 0));
    moves(&mut s, x + 1.0);
    assert_eq!(s.all(".hit:hover").len(), 1, "it moved, so it is meant");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    // The menu of a pane, by its key: whatever line comes under the pointer.
    let more = s.one(".pane.on .head-floats [title=More]");
    let menu = |s: &mut Screen| {
        s.window.ui.focus(more);
        s.key(Key::Enter, Modifiers::default());
        s.run(300.0);
        s.all(".pop:not(.closing) .mi")
    };
    let line = menu(&mut s)[2];
    let (x, y) = s.middle(line);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.run(100.0);
    menu(&mut s);
    assert!(s.all(".pop:not(.closing) .mi:hover").is_empty(), "{}", s.says(".mi:hover"));
}

/// Three letters and Enter, and the keyboard is on the setting itself.
#[test]
fn a_setting_is_found_by_the_word_one_would_type_and_enter_goes_there() {
    let mut s = Screen::new();
    for (words, name, at) in
        [("dark", "Theme", "frame-night"), ("spelling", "Correct typos automatically", "help-slips")]
    {
        finds(&mut s, words);
        assert!(s.says(".hit.on").starts_with(name), "{words}: {}", s.says(".hits"));
        s.key(Key::Enter, Modifiers::default());
        s.run(400.0);
        assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Settings);
        let focused = s.window.ui.focused().and_then(|it| s.window.ui.attr(it, "id")?.text().map(|it| it.into_owned()));
        assert_eq!(focused.as_deref(), Some(at), "{words}");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
    finds(&mut s, "sign in github");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert!(!s.all(".shop").is_empty(), "the services stand there");
}

/// Before one types: the last five sessions, and three things to do with their keys.
#[test]
fn an_empty_find_has_five_sessions_and_three_commands_with_their_keys() {
    let mut s = Screen::new();
    for n in 0..7 {
        s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
        s.say(&format!("say Number {n}"));
        s.until("an answer", |s| s.says(".answer").contains(&format!("Number {n}")));
    }
    finds(&mut s, "");
    assert_eq!(s.each(".find h3"), ["Last used", "Commands"]);
    let names = s.each(".hit .name");
    assert_eq!(names.len(), 8, "{names:?}");
    assert_eq!(names[5..], ["New tab", nova_desk::words::CONTROL, "Settings"]);
    let hits = s.all(".hit");
    for (hit, keys) in hits[5..].iter().zip(["Ctrl+T", "Ctrl+0", "Ctrl+,"]) {
        let says = s.window.ui.text_content(*hit);
        assert!(says.ends_with(&crate::keys::here(keys)), "{says}");
    }
    let (list, last) = (s.one(".hits"), *hits.last().unwrap());
    let (list, last) = (s.rect(list), s.rect(last));
    assert!(last[1] + last[3] <= list[1] + list[3], "all of it is in sight: {last:?} in {list:?}");
}

/// Where nothing is there yet, nobody asked for anything either.
#[test]
fn nothing_is_missing_before_something_is_typed() {
    let mut s = Screen::new();
    finds(&mut s, "");
    assert_eq!((s.each(".find h3"), s.all(".none").len()), (vec!["Commands".to_owned()], 0), "{}", s.says(".find"));
    s.types("zebra");
    s.until("all was looked through", |s| !s.window.nova.desk.searching());
    s.run(100.0);
    assert_eq!(s.says(".find .none"), "No results.");
}

/// Two letters are the beginning of much that is here. A service that is not connected comes with the third one, and below
/// what Nova can do itself.
#[test]
fn a_service_comes_with_the_third_letter_and_below_what_nova_can_do() {
    let mut s = Screen::new();
    // Whether each line is a service.
    let mut lines = |words: &str| {
        finds(&mut s, words);
        let all: Vec<_> = s.all(".hit").into_iter().map(|it| s.window.ui.attr(it, "id").is_some()).collect();
        assert_eq!(all.iter().filter(|it| **it).count(), s.all(".hit[id^=find-]").len());
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        all
    };
    for (two, three) in [("in", "int"), ("no", "not")] {
        assert!(!lines(two).contains(&true), "{two}");
        assert!(lines(three).contains(&true), "{three}");
    }
    // Notion, and what waits for one, which is called notifications elsewhere.
    let all = lines("not");
    assert!(!all[0], "{all:?}");
}

/// A session in which the word was only said does not push away what is called so.
#[test]
fn what_is_called_so_stands_before_where_it_was_only_said() {
    let mut s = Screen::new();
    s.say("called The payments\nsay The memory of it is dark.");
    s.until("an answer", |s| s.says(".answer").contains("dark") && s.window.nova.desk.running().is_empty());
    s.press("#new-tab");
    finds(&mut s, "memory");
    assert!(s.says(".hit.on").starts_with("Memory"), "{}", s.says(".hits"));
    s.until("where it was said", |s| s.each(".hits .head").contains(&"Messages".into()));
    s.key(Key::Escape, Modifiers::default());
    finds(&mut s, "payments");
    assert!(s.says(".hit.on").starts_with("Payments"), "{}", s.says(".hits"));
}

/// A page one was at that is open nowhere comes back in a tab.
#[test]
fn a_page_one_was_at_is_found_after_it_was_closed() {
    let mut s = Screen::new();
    crate::pages::was_at(&mut s.window.nova, "https://example.test/bread", "How to bake bread");
    finds(&mut s, "bake");
    assert!(s.says(".hit.on").starts_with("How to bake bread"), "{}", s.says(".hits"));
    s.key(Key::Enter, Modifiers::default());
    s.until("the page", |s| {
        let desk = &s.window.nova.desk;
        desk.tabs()
            .iter()
            .any(|tab| tab.here && tab.strip == nova_desk::Strip::Browser && tab.look.name == "How to bake bread")
    });
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_find_by_words() {
    let mut s = Screen::new();
    s.say("called The payments\nsay The memory of it is dark.");
    s.until("an answer", |s| s.says(".answer").contains("dark") && s.window.nova.desk.running().is_empty());
    for words in ["dark", "memory", "close all", "sign in github", "zoom", "terminal"] {
        finds(&mut s, words);
        s.shots(&format!("find-{}", words.replace(' ', "-")), &[(1440.0, 900.0), (860.0, 700.0)], 300.0);
        s.key(Key::Escape, Modifiers::default());
        s.run(200.0);
    }
}

/// The keyboard stays in the field, so a screen reader heard nothing while the keys went from line to line.
#[test]
fn up_and_down_say_the_line_they_are_at() {
    use stencil_ui::a11y;
    let mut s = Screen::new();
    for words in ["called Pay the till\nsay One", "called Close the till\nsay Two"] {
        s.press("#new-tab");
        s.say(words);
        s.until("it rests", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
    }
    finds(&mut s, "till");
    // As the system hears it: a live line, whose words are said each time they change.
    let hears = |s: &mut Screen| {
        let line = a11y::node_id(s.one(".find-at"));
        let tree = s.window.ui.accessibility_tree(None);
        let (_, node) = tree.nodes.into_iter().find(|it| it.0 == line).expect("the system has it");
        assert_eq!(node.live(), Some(a11y::accesskit::Live::Polite));
        node.label().unwrap_or_default().to_owned()
    };
    assert_eq!(hears(&mut s), "", "while one types the letters are heard");
    let count = s.all(".hit").len();
    assert!(count >= 3, "{}", s.says(".hits"));
    let mut said = vec![];
    for (key, at) in [(Key::Down, 2), (Key::Up, 1), (Key::Down, 2)] {
        s.key(key, Modifiers::default());
        s.run(48.0);
        let (now, name) = (hears(&mut s), s.says(".hit.on .name"));
        assert!(now.starts_with(&name) && now.ends_with(&format!(", Session, {at} of {count}")), "{name}: {now}");
        said.push(now);
    }
    assert!(said[0] != said[1] && said[0] == said[2], "{said:?}");
    for _ in 0..count {
        s.key(Key::Down, Modifiers::default());
    }
    s.run(48.0);
    let last = hears(&mut s);
    assert!(last.starts_with("Ask Nova till") && last.ends_with(&format!("{count} of {count}")), "{last}");
    s.types("s");
    s.run(48.0);
    assert_eq!(hears(&mut s), "", "other words are other lines");
}
