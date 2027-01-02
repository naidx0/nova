//! Two windows on two computers of one person, on this computer only.

use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::View;
use nova_model::ThingId;

use crate::devices::tests::{joins_with, screen, shown};
use crate::tests::Screen;

struct Two {
    desk: Screen,
    laptop: Screen,
    thing: ThingId,
}

impl Two {
    /// A thread on the first computer, open in the windows of both.
    fn new() -> Self {
        let book = MemoryLookup::new();
        let (mut desk, mut laptop) = (screen("Desk", &book), screen("Laptop", &book));
        desk.say("say Open on Sundays");
        desk.until("the answer", |s| s.says(".answer").contains("Open on Sundays"));
        let thing = desk.window.nova.here().unwrap();
        desk.until("its end", |s| s.window.nova.desk.running().is_empty());
        let (link, digits) = shown(&mut desk);
        joins_with(&mut laptop, &link, &digits);
        laptop.until("the session of the desk", |s| s.window.nova.desk.thing(thing).is_some());
        for s in [&mut desk, &mut laptop] {
            s.window.nova.shut();
            s.window.nova.act(|d| d.go(View::Thing(thing)));
            s.window.nova.focus_box();
            s.run(100.0);
        }
        Self { desk, laptop, thing }
    }

    fn go(&mut self, what: &str, so: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) {
            assert!(Instant::now() < end, "never: {what}\n{}\nThere:\n{}", self.desk.text(), self.laptop.text());
            self.desk.frame();
            self.laptop.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.desk.run(48.0);
        self.laptop.run(48.0);
    }

    fn says(&mut self, desk: &str, laptop: &str) {
        let text = |s: &Screen, thing| s.window.nova.desk.paper(thing).text.to_owned();
        self.go(&format!("{desk:?} and {laptop:?}"), |two| {
            text(&two.desk, two.thing) == desk && text(&two.laptop, two.thing) == laptop
        });
    }

    fn both_type(&mut self, desk: &str, laptop: &str) {
        // Both within the same second, so neither knows of the other.
        self.desk.types(desk);
        self.laptop.types(laptop);
        self.go("both say so", |two| {
            two.desk.says(".also-on") == "Also typed on Laptop" && two.laptop.says(".also-on") == "Also typed on Desk"
        });
    }
}

#[test]
fn half_a_sentence_is_finished_on_the_other_computer_and_typed_on_both_nothing_is_lost() {
    let mut two = Two::new();
    // Nobody presses anything: it goes out by itself, a second later.
    two.desk.types("say Half a");
    two.says("say Half a", "say Half a");
    two.laptop.types(" sentence");
    two.says("say Half a sentence", "say Half a sentence");
    assert!(two.desk.all(".also").is_empty() && two.laptop.all(".also").is_empty());
    two.laptop.say("");
    two.says("", "");

    two.both_type("At the desk", "On the train");
    two.says("At the desk", "On the train");
    assert_eq!(two.desk.says(".also-says"), "On the train");
    two.desk.press(".draft-both");
    two.says("At the desk\n\nOn the train", "At the desk\n\nOn the train");
    two.go("no line any more", |two| two.desk.all(".also").is_empty() && two.laptop.all(".also").is_empty());
    // Whoever types goes on behind it.
    two.desk.types(", now");
    two.says("At the desk\n\nOn the train, now", "At the desk\n\nOn the train, now");
}

#[test]
fn releasing_a_draft_button_after_the_other_device_edits_does_nothing() {
    use stencil_ui::{InputEvent, Modifiers, Pointer, PointerButton};

    for (what, expected) in [(".draft-take", "AB"), (".draft-both", "Here\n\nAB"), (".draft-leave", "Here")] {
        let mut two = Two::new();
        two.both_type("Here", "A");
        let thing = two.thing;
        let offered = |s: &Screen| {
            let it = s.window.nova.desk.also(thing).unwrap();
            (it.id, it.rev)
        };
        let a = offered(&two.desk);
        let node = two.desk.one(what);
        let (x, y) = two.desk.middle(node);
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        two.desk.does(InputEvent::PointerMove { x, y, pointer, mods });
        two.desk.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        two.desk.frame();
        two.laptop.types("B");
        two.go("the revised offer", |two| two.desk.says(".also-says") == "AB");
        let b = offered(&two.desk);
        assert_eq!(a.0, b.0);
        assert_ne!(a.1, b.1);
        two.desk.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        two.desk.run(48.0);
        assert_eq!(two.desk.window.nova.desk.paper(thing).text, "Here", "{what}");
        assert_eq!(offered(&two.desk), b);
        assert_eq!(two.desk.says(".also-says"), "AB");

        two.desk.press(what);
        two.go("the fresh press removes the offer", |two| two.desk.all(".also").is_empty());
        assert_eq!(two.desk.window.nova.desk.paper(thing).text, expected, "{what}");
    }
}

/// Its agent looks for the file where it runs. So the file goes there, and the message right after it.
#[test]
fn a_file_goes_to_the_computer_where_the_agent_works_and_then_the_message() {
    let mut two = Two::new();
    let file = two.laptop.folder().join("prices.txt");
    // More than one piece.
    let words = "Tea 2, Rye 3\n".repeat(50_000);
    std::fs::write(&file, &words).unwrap();
    two.laptop.types("What is in it?");
    let copied = stencil_ui::ClipboardData { files: vec![file], ..Default::default() };
    assert!(stencil_window::Doc::paste(&mut two.laptop.window, &copied));
    let thing = two.thing;
    two.go("it is on its way", |two| two.laptop.window.nova.desk.gives(thing).next().is_some());
    // Whoever is quicker than the file need not press again.
    two.laptop.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
    two.go("the message", |two| {
        two.desk.says(".said .file") == "prices.txt" && two.laptop.says(".said .file") == "prices.txt"
    });
    let pasted = two.desk.folder().join("pasted");
    let of = std::fs::read_dir(pasted).unwrap().flatten().next().unwrap().path();
    assert_eq!(std::fs::read_to_string(of.join("prices.txt")).unwrap(), words);
    assert_eq!(two.laptop.window.nova.desk.paper(thing).text, "");
}

/// Words on the laptop, and a file of so many bytes that only the laptop has.
fn with_a_file(two: &mut Two, name: &str, size: u64) -> String {
    let file = two.laptop.folder().join(name);
    std::fs::File::create(&file).unwrap().set_len(size).unwrap();
    two.laptop.types("say Looked");
    file.to_string_lossy().into_owned()
}

/// The message is on both computers with its file, each once, and nothing of it stands at a box any more.
fn both_came_once(two: &mut Two, name: &str) {
    two.go("the answer", |two| [&two.desk, &two.laptop].iter().all(|s| s.says(".answer").contains("Looked")));
    for s in [&two.desk, &two.laptop] {
        let paper = s.window.nova.desk.paper(two.thing);
        assert_eq!((paper.text, paper.files.len()), ("", 0));
        assert_eq!((s.says(".said .file").as_str(), s.says(".said p").matches("say Looked").count()), (name, 1));
    }
    assert_eq!(std::fs::read_dir(two.desk.folder().join("pasted")).unwrap().count(), 1);
}

#[test]
fn a_second_press_while_a_file_is_read_does_not_send_the_words_alone() {
    let mut two = Two::new();
    let (thing, file) = (two.thing, with_a_file(&mut two, "a.txt", 9));
    let nova = &mut two.laptop.window.nova;
    nova.act(|d| d.attach(thing, vec![file]));
    (0..2).for_each(|_| crate::talk::send_as(nova, thing, None, None));
    assert_eq!(nova.desk.paper(thing).text, "say Looked");
    both_came_once(&mut two, "a.txt");
}

/// As the small window does it with the picture of what lies below it.
#[test]
fn what_is_put_and_sent_at_once_goes_together() {
    let mut two = Two::new();
    let (thing, file) = (two.thing, with_a_file(&mut two, "a.txt", 9));
    let nova = &mut two.laptop.window.nova;
    crate::talk::put(nova, thing, vec![file.into()]);
    crate::talk::send_as(nova, thing, None, None);
    assert_eq!(nova.desk.paper(thing).text, "say Looked");
    both_came_once(&mut two, "a.txt");
}

/// It was gone from the box, and the next Enter sent the words alone.
#[test]
fn a_file_that_cannot_go_stays_at_the_box_and_so_do_the_words() {
    let mut two = Two::new();
    let (thing, film) = (two.thing, with_a_file(&mut two, "film.mov", 33 << 20));
    let shop = two.laptop.folder().join("Shop");
    std::fs::create_dir(&shop).unwrap();
    let shop = shop.to_string_lossy().into_owned();
    for (it, why) in [(film, "film.mov is too large. Up to 32 MB can go"), (shop, "Shop cannot be read as a file")] {
        two.laptop.window.nova.act(|d| d.attach(thing, vec![it.clone()]));
        for _ in 0..2 {
            two.laptop.window.nova.tell("");
            crate::talk::send_as(&mut two.laptop.window.nova, thing, None, None);
            two.go(why, |two| two.laptop.window.nova.note() == Some(why));
            // Nor is it tried again and again.
            crate::talk::sends(&mut two.laptop.window.nova);
            let paper = two.laptop.window.nova.desk.paper(thing);
            assert_eq!((paper.text, paper.files), ("say Looked", &[it.clone()][..]));
        }
    }
}

/// The line to the computer of the talk is being made, and the picture waits for it.
#[test]
fn a_picture_that_is_pasted_in_the_first_second_is_not_refused() {
    let mut two = Two::new();
    let file = two.laptop.folder().join("Order.png");
    stencil_image::write_png(&file, 2, 2, &[Default::default(); 4]).unwrap();
    let road = two.laptop.window.nova.desk.road_of(two.thing).unwrap().to_owned();
    // Nothing is said on this road any more, so it stays as in that second.
    two.laptop.window.nova.act(|d| d.link(&road));
    let copied = stencil_ui::ClipboardData { files: vec![file], ..Default::default() };
    assert!(stencil_window::Doc::paste(&mut two.laptop.window, &copied));
    let thing = two.thing;
    two.go("it waits at the box", |two| two.laptop.window.nova.desk.gives(thing).next().is_some());
    assert_eq!(two.laptop.window.nova.note(), None);
}

/// The way back to the one it was sent from is known only while that window is open.
#[test]
fn a_picture_that_went_to_another_computer_is_seen_in_the_next_window_too() {
    let mut two = Two::new();
    let folder = two.laptop.folder().join("pasted");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Shop, Order 14.32.05.png");
    stencil_image::write_png(&file, 2, 2, &[Default::default(); 4]).unwrap();
    two.laptop.types("What is wrong here?");
    let copied = stencil_ui::ClipboardData { files: vec![file], ..Default::default() };
    assert!(stencil_window::Doc::paste(&mut two.laptop.window, &copied));
    // So small a picture can be there before anybody looks.
    two.go("it is on its way, or there", |two| {
        let desk = &two.laptop.window.nova.desk;
        desk.gives(two.thing).next().is_some() || !desk.paper(two.thing).files.is_empty()
    });
    two.laptop.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
    // The laptop shows it before the desk has it, and from here on nobody drives its window.
    two.go("the message with its picture", |two| {
        [&two.laptop, &two.desk].iter().all(|s| !s.all(".said .made-small > *").is_empty())
    });
    let [picture, words] = [".said .given-picture", ".said p"].map(|it| two.laptop.all(it).pop().unwrap());
    let [picture, words] = [picture, words].map(|it| two.laptop.rect(it));
    assert!(picture[1] + picture[3] <= words[1], "{picture:?} over {words:?}");
    let mut next = two.laptop.beside();
    let thing = two.thing;
    next.until("the talk of the other computer", |s| s.window.nova.desk.thing(thing).is_some());
    // Its computers come from the disk, in any order.
    assert!(!next.window.nova.desk.is_here(thing) && next.window.nova.desk.is_far(thing));
    next.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    next.until("its picture", |s| !s.all(".said .made-small > *").is_empty());
}

/// What is typed is written a second later, also when nobody looks at the window and nothing in it moves.
#[test]
fn the_window_wakes_itself_to_write_what_was_typed() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.types("half a thought");
    let due = s.window.nova.turn().expect("it wakes itself");
    let clock = s.window.nova.clock;
    assert!(due > clock && due <= clock + 1.1, "{due} at {clock}");
    assert!(super::turn(&mut s.window.nova).is_some());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let mut two = Two::new();
    let long = "And tell the people who come on Mondays that we are closed then, from the first of the month";
    two.both_type("Ask the staff first", long);
    for wide in [700.0, 1440.0] {
        two.desk.window.ui.set_viewport(wide, 900.0, 2.0);
        two.desk.run(300.0);
        two.desk.shot(&format!("drafts-also-{wide}"));
    }
}

/// A new session begins where that works which is given to it, by hand and from the menu, whatever is in front (194). Only in
/// a project of another computer it cannot have what is here, and that is said before one lets go.
#[test]
fn a_new_session_begins_where_it_can_have_what_is_given() {
    use crate::float::Under;
    use crate::gives;
    use nova_desk::Hold;
    let mut two = Two::new();
    let folder = two.desk.folder().join("Till");
    std::fs::create_dir_all(&folder).unwrap();
    two.desk.press("#new-tab");
    let till = two.desk.window.nova.here().unwrap();
    two.desk.window.nova.act(|d| {
        let project = d.make_project(0, "Till", Some(folder.to_string_lossy().into_owned()));
        d.choose_project(till, project);
        // By itself a new one stands under no head.
        d.choose_group(till, Some("Till".into()));
    });
    two.desk.say("say Counted");
    let of_the_desk = |two: &Two| {
        let desk = &two.laptop.window.nova.desk;
        let project = desk.thing(till)?.workspace;
        (0..).map_while(|at| desk.group(at)).find(|it| it.project == Some(project)).map(|it| it.name.clone())
    };
    two.go("its project", |two| of_the_desk(two).is_some());
    let group = of_the_desk(&two).unwrap();
    let (thing, s) = (two.thing, &mut two.laptop);
    let terminal = crate::terminal::tests::shell(s);
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(300.0);
    let tabs = s.window.nova.desk.tabs().len();
    assert!(!s.window.nova.desk.is_here(thing) && s.window.nova.desk.is_here(terminal));
    let hold = Hold::Tab(s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(terminal)).unwrap().id);
    let below = gives::Below::Group(group.clone(), [0.0; 4]);
    let says = gives::held_over(&s.window.nova, hold, &below, None).unwrap();
    assert!(matches!(says.to, gives::To::No), "{}", says.says);
    assert_eq!(says.says, "On another computer");
    // It said "already" for what lay nowhere, and an empty session stood there.
    assert!(!gives::hold_lands(&mut s.window.nova, hold, &gives::To::New(Some(group)), stencil_math::Vec2::ZERO));
    assert_eq!((s.window.nova.desk.tabs().len(), s.window.nova.note()), (tabs, Some("On another computer")));

    let empty = gives::Below::Empty([0.0; 4]);
    let says = gives::held_over(&s.window.nova, hold, &empty, None).unwrap();
    assert!(matches!(says.to, gives::To::New(None)), "{}", says.says);
    assert!(gives::hold_lands(&mut s.window.nova, hold, &says.to, stencil_math::Vec2::ZERO));
    s.run(300.0);
    let View::New(new) = s.window.nova.desk.front() else { panic!("no new session by hand") };
    let desk = &s.window.nova.desk;
    assert!(desk.paper(new).files.len() == 1 && desk.on_one_computer(terminal, new), "by hand");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(300.0);

    let given = gives::held(&s.window.nova, terminal).unwrap();
    gives::chooses(&mut s.window.nova, given, Under::Node("tabs".into()));
    s.run(300.0);
    s.choose("New session");
    s.run(300.0);
    let View::New(new) = s.window.nova.desk.front() else { panic!("no new session") };
    let desk = &s.window.nova.desk;
    assert_eq!((desk.paper(new).files.len(), s.window.nova.note()), (1, Some("Given to the new session")));
    assert!(desk.on_one_computer(terminal, new) && desk.project_of(new) == desk.project_of(terminal));
}

/// Read by a second reader of 194. Where nobody here can answer a new session goes to the other computer by itself, so a
/// terminal of this one was not given to it, and an empty tab stood there.
#[test]
fn a_new_session_has_what_is_here_also_when_only_the_other_computer_can_answer() {
    use crate::gives;
    use nova_desk::Hold;
    let (mut s, [cart, ..]) = crate::devices::tests::only_the_macbook_answers();
    let terminal = crate::terminal::tests::shell(&mut s);
    s.window.nova.act(|d| d.go(View::Thing(cart)));
    s.run(300.0);
    let hold = Hold::Tab(s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(terminal)).unwrap().id);
    let says = gives::held_over(&s.window.nova, hold, &gives::Below::Empty([0.0; 4]), None).unwrap();
    assert!(matches!(says.to, gives::To::New(None)), "{}", says.says);
    assert!(gives::hold_lands(&mut s.window.nova, hold, &says.to, stencil_math::Vec2::ZERO));
    s.run(300.0);
    let View::New(new) = s.window.nova.desk.front() else { panic!("no new session") };
    let desk = &s.window.nova.desk;
    assert_eq!((desk.paper(new).files.len(), s.window.nova.note()), (1, Some("Given to the new session")));
    assert!(desk.on_one_computer(terminal, new));
}

/// Its name is all that is given of a file on another computer, and a file with the same one can lie here. That went there
/// instead, and the agent read the wrong one.
#[test]
fn a_file_that_lies_there_already_is_not_taken_for_the_one_with_its_name_here() {
    use crate::gives::{To, files::Files};
    use crate::table::Taken;
    let mut two = Two::new();
    let thing = two.thing;
    two.desk.press("#new-tab");
    two.desk.say("say The till");
    two.desk.until("the answer", |s| s.says(".answer").contains("The till"));
    two.desk.until("its end", |s| s.window.nova.desk.running().is_empty());
    let from = two.desk.window.nova.here().unwrap();
    two.go("both know it", |two| two.laptop.window.nova.desk.thing(from).is_some());
    // As Nova writes a file of another computer, also of a PC.
    let path = with_a_file(&mut two, "prices.txt", 9).replace('\\', "/");
    let nova = &mut two.laptop.window.nova;
    let given = std::rc::Rc::new(Files::of(nova, from, &path).unwrap());
    assert!(given.lands(nova, To::Line(thing), stencil_math::Vec2::ZERO));
    let lies = |s: &Screen| {
        let desk = &s.window.nova.desk;
        (desk.paper(thing).files.to_vec(), desk.astray(thing, &path).is_none())
    };
    assert_eq!(lies(&two.laptop), (vec![path.clone()], true));
    // What lies in a box is kept, and so is where it lies.
    two.laptop.run(1_500.0);
    let mut two = Two { laptop: two.laptop.again(), ..two };
    two.go("it is there again", |two| two.laptop.window.nova.desk.thing(thing).is_some());
    assert_eq!(lies(&two.laptop), (vec![path.clone()], true));
    crate::talk::send_as(&mut two.laptop.window.nova, thing, None, None);
    two.go("the answer", |two| {
        [&two.desk, &two.laptop].iter().all(|s| s.log().contains("Looked") || s.says(".answer").contains("Looked"))
    });
    assert!(!two.desk.folder().join("pasted").exists(), "nothing went there from here");
    // The same name of a file that is here goes there as ever.
    let nova = &mut two.laptop.window.nova;
    nova.act(|d| d.typed(thing, "say Looked"));
    crate::talk::put(nova, thing, vec![path.clone().into()]);
    let pasted = two.desk.folder().join("pasted");
    two.go("this one goes", |_| pasted.exists());
}
