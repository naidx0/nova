//! What nobody looks at on a good day: nothing there yet, something failed, very much of it, and what is on its way.
//! `NOVA_PICTURES=<folder>`, run with `--ignored`.

use nova_desk::{Command, View, words};
use nova_model::{Down, Kind, Profile, ThingId};
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::nova::HERE;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };

/// Gone, as the window hears it when its engine does not answer.
fn away(s: &mut Screen) {
    s.window.nova.act(|d| d.hear(HERE, Down::Bye { words: nova_model::AWAY.into() }));
    s.run(300.0);
}

/// One sits at this computer, so it is not away.
#[test]
fn when_the_engine_is_gone_every_place_says_that_and_not_that_this_computer_is_away() {
    let mut s = Screen::new();
    new(&mut s, "say One", "One");
    away(&mut s);
    assert_eq!(s.says(".foot-away"), nova_model::AWAY);
    assert_eq!(
        super::reach::at_work(&s.window.nova).as_deref(),
        Some("Not answering"),
        "the foot has the sentence, and beside its name is room for two words"
    );
    s.say("And two?");
    s.run(300.0);
    assert!(s.says(".pane.on").contains("Goes out when Nova's engine is back"), "{}", s.says(".pane.on"));
    s.press("#settings");
    s.press("#to-connections");
    s.run(300.0);
    assert!(s.text().contains("Its engine is not answering"), "{}", s.text());
    assert!(!s.text().contains("computer is away") && s.text().contains(words::ENGINE_AWAY), "{}", s.text());
}

/// Nobody can press a picture that is not there, and one that is opens as every link does.
#[test]
fn a_picture_that_is_not_there_says_so_and_one_that_is_opens() {
    let mut s = Screen::new();
    let there = s.folder().join("tea.png");
    std::fs::write(&there, "png").unwrap();
    new(&mut s, &format!("say One ![Sales](/nowhere/a.png) and ![Tea]({}) and `![x](y)`.", there.display()), "One");
    assert_eq!(s.each(".answer .md-img"), ["Sales is not there"]);
    assert_eq!(s.each(".answer a"), ["Tea"]);
    assert!(s.says(".answer").contains("![x](y)"), "code stays as it is: {}", s.says(".answer"));
}

/// However its place is written, a picture that is there is not called gone, and what is code stays as it is.
#[test]
fn a_picture_is_found_however_its_place_is_written() {
    let mut s = Screen::new();
    let id = new(&mut s, "say One", "One");
    for name in ["tea.png", "shot (3).png", "tea(1).png"] {
        std::fs::write(s.folder().join(name), "png").unwrap();
    }
    let at = s.folder().display().to_string();
    let all = [
        (format!("![Tea]({at}/tea.png 'Ours')"), format!("[Tea]({at}/tea.png 'Ours')")),
        (format!("![Tea]({at}/tea(1).png) (new)"), format!("[Tea]({at}/tea(1).png) (new)")),
        (format!("![Tea](<{at}/shot (3).png>)"), format!("[Tea](<{at}/shot (3).png>)")),
        ("[![Build](https://a.test/b.svg)](https://ci.test)".into(), "[Build](https://ci.test)".into()),
        ("~~~\n![x](y)\n~~~".into(), "~~~\n![x](y)\n~~~".into()),
        (
            "````\n```\n```\n![x](y)\n````\n![x](/no/y.png)".into(),
            "````\n```\n```\n![x](y)\n````\n![x is not there](/no/y.png)".into(),
        ),
    ];
    let wrong: Vec<_> = all
        .into_iter()
        .map(|(says, reads)| (crate::talk::rows::pictures(&s.window.nova, id, &says).into_owned(), reads))
        .filter(|it| it.0 != it.1)
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn usage_without_the_engine_says_that_and_not_that_no_agent_said_anything() {
    let mut s = Screen::new();
    away(&mut s);
    s.press("#usage");
    s.run(300.0);
    let says = s.says(".usage-none");
    assert!(says.starts_with(words::ENGINE_AWAY) && !says.contains("None has said"), "{says}");
}

/// Where a tab is wide enough for some letters it never stands there without a name.
#[test]
fn a_tab_whose_first_word_is_too_long_says_its_first_letters() {
    let mut s = Screen::new();
    for name in [
        "Rechnungsadressenaenderungsbestaetigungen",
        "顧客への手紙と返品の規則を新しい価格に合わせて書き直す",
        "رسائل إلى الزبائن حول الأسعار الجديدة للشهر القادم",
    ] {
        let it = new(&mut s, "say One", "One");
        s.window.nova.act(|d| d.rename(it, name));
    }
    s.press("#new-tab");
    s.run(300.0);
    let says = s.each(".tab .fades");
    assert!(says.iter().all(|it| !it.trim().is_empty()), "{says:?}");
    // The Arabic one keeps its beginning in sight, which is at the right.
    let name = s.all(".session .name.from-right");
    assert_eq!(name.len(), 1);
}

#[test]
fn a_plan_that_is_used_up_says_the_hour_and_the_way_on_is_as_wide_as_its_words() {
    let mut s = Screen::new();
    new(&mut s, "say One\nlimit 95", "limit is reached. It opens again");
    let says = s.says(".row-ended");
    assert!(says.contains(" at ") && says.contains(':'), "{says}");
    // Nobody is asked for so short a limit. This one wants to be.
    s.until("it goes on by itself", |s| !s.all("#goes-not").is_empty());
    s.press("#goes-not");
    s.until("the way on", |s| s.says(".goes-on").starts_with("Go on "));
    s.run(100.0);
    let way = s.one(".goes-on button");
    // "Go on tomorrow at 0:25" is the longest of them.
    assert!(s.rect(way)[2] < 200.0, "{:?}", s.rect(way));
    // "Go on then" is what one says to somebody who should begin now (#747).
    assert!(s.says(".goes-on").starts_with("Go on ") && s.says(".goes-on").contains(" at "), "{}", s.says(".goes-on"));
    s.press("#control");
    s.run(300.0);
    let card = s.says(".centre");
    assert!(
        card.contains("Go on ") && !card.contains("Go on then") && !card.contains("by itself"),
        "nothing goes on before it is pressed: {card}"
    );
}

/// It goes on by itself when its plan opens, and says so from the first moment, and nobody is asked. The hour stands in the line over that, and once is enough. One press and it waits for the person, and with the next it goes on then after all (#747, #748).
#[test]
fn a_session_that_goes_on_by_itself_later_says_when_and_can_be_told_not_to() {
    let mut s = Screen::new();
    new(&mut s, "say One\nlimit 95", "limit is reached. It opens again");
    s.until("it goes on by itself", |s| !s.all("#goes-not").is_empty());
    s.run(400.0);
    let end = s.says(".row-ended");
    let at = end.split_once("It opens again ").unwrap().1.split_once('.').unwrap().0;
    assert!(at.starts_with("at ") && at.contains(':'), "{end}");
    assert_eq!(s.says(".goes-on-says"), "Then it goes on by itself");
    assert_eq!(s.says("#goes-not"), "Do not");
    assert!(s.window.nova.desk.needs().is_empty(), "nobody is asked");
    s.press("#goes-not");
    s.until("one can choose", |s| s.says(".goes-on").contains(&format!("Go on {at}")));
    assert!(s.all("#goes-not").is_empty());
    s.press(".goes-on button");
    s.until("it does after all", |s| s.says(".goes-on-says") == "Then it goes on by itself");
    s.press("#control");
    s.run(300.0);
    let inbox = s.says(".centre");
    assert!(inbox.contains(&format!("It goes on by itself {at}")), "who pressed it reads what comes of it: {inbox}");
}

/// Each session that stands still for a plan goes on by itself, and "Do not" in one of them is said for that one alone.
#[test]
fn a_second_session_at_the_same_limit_goes_on_too_and_is_told_not_to_alone() {
    let mut s = Screen::new();
    // Both are at work when it comes. One that begins later waits for it, and has nothing to go on with.
    let both = ["One", "Two"].map(|says| {
        s.press("#new-tab");
        s.run(100.0);
        s.say(&format!("say {says}\nhold\nlimit 95"));
        s.until("it is at work", |s| s.says(".pane.on .answer").contains(says));
        s.window.nova.here().unwrap()
    });
    std::fs::write(s.folder().join("go"), "").unwrap();
    for (it, says) in both.into_iter().zip(["One", "Two"]) {
        s.window.nova.act(|d| d.go(View::Thing(it)));
        // Until the next picture the one before stands there, with the same words and the same button.
        s.until("its own talk", |s| s.says(".pane.on .answer").contains(says));
        s.until("the limit", |s| s.says(".pane.on .row-ended").contains("limit is reached. It opens again"));
        s.until("it goes on", |s| s.says(".pane.on .goes-on").contains("Then it goes on by itself"));
    }
    s.press(".pane.on #goes-not");
    s.until("the way on", |s| s.says(".pane.on .goes-on").starts_with("Go on "));
    s.window.nova.act(|d| d.go(View::Thing(both[0])));
    s.run(300.0);
    assert!(s.says(".pane.on .goes-on").contains("Then it goes on by itself"), "{}", s.says(".pane.on .goes-on"));
}

/// The list knows of the limit before the talk that one comes to has its end. "Do not" stood there at once then, and went down
/// by as much as it is high when the end came: a press went past it.
#[test]
fn what_one_can_press_at_a_limit_comes_with_the_end_of_the_turn_and_not_before() {
    let mut s = Screen::new();
    let both = ["One", "Two"].map(|says| {
        s.press("#new-tab");
        s.run(100.0);
        s.say(&format!("say {says}\nhold\nlimit 95"));
        s.until("it is at work", |s| s.says(".pane.on .answer").contains(says));
        s.window.nova.here().unwrap()
    });
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("both stand still", |s| both.iter().all(|it| s.window.nova.desk.goes_on_later(*it).is_some()));
    // The first one was out of sight when it ended.
    s.window.nova.act(|d| d.go(View::Thing(both[0])));
    let mut stood = vec![];
    for _ in 0..60 {
        s.frame();
        if s.says(".pane.on .answer").contains("One") {
            stood.extend(s.all(".pane.on #goes-not").first().map(|it| s.rect(*it)[1]));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    stood.dedup();
    assert_eq!(stood.len(), 1, "it stands still from the first moment on: {stood:?}");
}

/// Said as long as it is so, and not a moment longer.
#[cfg(unix)]
#[test]
fn a_full_disk_is_said_until_there_is_room_again() {
    use std::os::unix::fs::PermissionsExt;
    let mut s = Screen::new();
    let kept = std::fs::read_dir(s.folder()).unwrap().flatten().map(|it| it.path());
    let kept: Vec<_> = kept.filter(|it| it.is_dir()).collect();
    let may =
        |mode| kept.iter().for_each(|it| std::fs::set_permissions(it, std::fs::Permissions::from_mode(mode)).unwrap());
    may(0o500);
    s.say("say One");
    s.until("it is said", |s| s.window.nova.note() == Some(words::DISK));
    may(0o700);
    s.until("it goes on", |s| s.says(".answer").contains("One"));
    s.run(100.0);
    assert_eq!(s.window.nova.note(), None);
}

#[cfg(unix)]
fn in_box(s: &Screen) -> &str {
    let desk = &s.window.nova.desk;
    desk.paper(desk.front().thing().unwrap()).text
}

/// What stands in the box and was not sent is on this disk alone.
#[cfg(unix)]
#[test]
fn words_typed_on_a_full_disk_are_there_again_or_it_is_said_that_they_are_not() {
    use std::cell::RefCell;
    use std::os::unix::fs::PermissionsExt;
    use std::rc::Rc;
    let mut s = Screen::new();
    let folder = s.folder().join("window");
    let may = move |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    s.press(".field");
    may(0o500);
    s.types("half a sentence");
    s.until("it is said while one types", |s| s.window.nova.note() == Some(words::DISK_TYPED));
    may(0o700);
    s.until("not any more", |s| s.window.nova.note().is_none());

    // Closed at once, and somebody makes room when they read it.
    may(0o500);
    s.types(" and more");
    let told = Rc::new(RefCell::new(vec![]));
    let (hears, opens) = (told.clone(), may.clone());
    s.window.nova.told = Some(Box::new(move |words| {
        hears.borrow_mut().push(words.to_owned());
        opens(0o700);
    }));
    let mut s = s.again();
    assert_eq!(*told.borrow(), [words::DISK_LEAVES]);
    assert_eq!(in_box(&s), "half a sentence and more");

    // Nobody makes room: it is said, once, and it ends.
    s.press(".field");
    may(0o500);
    s.types(" that nobody keeps");
    let hears = told.clone();
    s.window.nova.told = Some(Box::new(move |words| hears.borrow_mut().push(words.to_owned())));
    let s = s.again_with(|_| may(0o700));
    assert_eq!(told.borrow().len(), 2);
    assert_eq!(in_box(&s), "half a sentence and more");
}

/// A message on its way to a disk that takes nothing held the window for ever.
#[cfg(unix)]
#[test]
fn a_window_with_a_message_that_no_disk_takes_can_be_closed() {
    use std::os::unix::fs::PermissionsExt;
    let mut s = Screen::new();
    let folder = s.folder().join("window");
    let may = move |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o500);
    s.say("say One");
    s.until("it is said", |s| s.window.nova.note() == Some(words::DISK));
    let opens = may.clone();
    s.window.nova.told = Some(Box::new(move |_| opens(0o700)));
    let mut s = s.again();
    s.until("it went out at the next start", |s| s.says(".answer").contains("One"));
    assert_eq!(s.log().matches("say One").count(), 1, "{}", s.log());
}

/// The real thing, on the small disk of `tools/two-disk.sh window`.
#[cfg(unix)]
#[test]
#[ignore = "needs a disk of its own"]
fn words_typed_on_a_disk_without_room_are_there_at_the_next_start() {
    let disk = std::path::PathBuf::from(std::env::var("NOVA_SMALL_DISK").unwrap());
    let data = tempfile::tempdir_in(&disk).unwrap();
    crate::tests::engine(&data);
    let mut s = Screen::on(data);
    let ballast = disk.join("ballast");
    let fill = |to: &std::path::Path| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(to).unwrap();
        for size in [1 << 20, 4096, 1] {
            while file.write_all(&vec![7; size]).and_then(|_| file.sync_all()).is_ok() {}
        }
    };
    s.press(".field");
    s.types("short");
    s.run(100.0);
    fill(&ballast);
    s.types(&" and so long that it needs a block of its own".repeat(120));
    s.until("it is said while one types", |s| s.window.nova.note() == Some(words::DISK_TYPED));
    let (told, hears) = std::sync::mpsc::channel();
    let its = ballast.clone();
    s.window.nova.told = Some(Box::new(move |words| {
        told.send(words.to_owned()).unwrap();
        std::fs::remove_file(&its).unwrap();
    }));
    let s = s.again();
    assert_eq!(hears.try_iter().collect::<Vec<_>>(), [words::DISK_LEAVES]);
    assert_eq!(in_box(&s).matches("a block of its own").count(), 120);
}

/// Where the line has room for six files it names them, and in a narrow talk it says how many more there are.
#[test]
fn the_line_of_files_names_as_many_as_it_has_room_for() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let edits = (0..9).map(|n| format!("edit f{n}.md one")).collect::<Vec<_>>().join("\n");
    new(&mut s, &format!("{edits}\nsay Done"), "Done");
    s.until("its line", |s| !s.all(".changed").is_empty());
    let seen = |s: &mut Screen, wide: f32| {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        s.sees(".one-file, .more-files")
    };
    let wide = seen(&mut s, 1440.0);
    assert_eq!((wide.len(), &*wide[6]), (7, "and 3 more"), "{wide:?}");
    let narrow = seen(&mut s, 600.0);
    assert!(
        narrow.len() < 7 && narrow.last().is_some_and(|it| *it == format!("and {} more", 9 - (narrow.len() - 1))),
        "{narrow:?}"
    );
}

fn shot(s: &mut Screen, name: &str) {
    s.shots(&format!("state-{name}"), &[(1440.0, 900.0), (900.0, 700.0)], 900.0);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
}

fn alt(s: &mut Screen, digit: char) {
    s.key(Key::Char(digit), Modifiers { alt: true, ..NONE });
}

/// Says it in a new tab and waits until this stands there.
fn new(s: &mut Screen, says: &str, until: &str) -> ThingId {
    s.press("#new-tab");
    s.run(100.0);
    s.say(says);
    s.until(until, |s| {
        let rests = !s.window.nova.desk.running().contains(&s.window.nova.here().unwrap());
        !s.all(".pane.on .question").is_empty()
            || rests && s.says(".pane.on :is(.answer, .row-ended, .work-line, .told-quiet)").contains(until)
    });
    s.run(200.0);
    s.window.nova.here().unwrap()
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_nothing() {
    let mut s = Screen::new();
    s.press("#control");
    s.run(300.0);
    for (digit, name) in [('1', "inbox"), ('2', "works"), ('3', "learned"), ('4', "done")] {
        alt(&mut s, digit);
        shot(&mut s, &format!("no-{name}"));
    }
    s.window.nova.act(|d| d.run(Command::Nova));
    s.until("its field", |s| !s.all("#new-routine").is_empty());
    shot(&mut s, "no-nova");
    s.press("#new-tab");
    s.window.nova.act(|d| d.make_project(0, "Shop", None));
    s.until("the project", |s| s.window.nova.desk.projects().iter().any(|it| it.name == "Shop"));
    shot(&mut s, "no-session");
    let quiet = new(&mut s, "ran true", "");
    s.window.nova.act(|d| d.go(View::Changes(quiet)));
    shot(&mut s, "no-changes");
    let talk = new(&mut s, "ran true =>", "");
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    if let [line, ..] = s.all(".told-quiet")[..] {
        s.press_with(line, PointerButton::Primary);
    }
    shot(&mut s, "no-words");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_failed() {
    let mut s = Screen::new();
    let far = "/nowhere/chart.png";
    new(&mut s, &format!("say The chart: ![Sales of the week]({far}) and the [report](report.md)."), "The chart");
    shot(&mut s, "fail-picture");
    for (name, says, until) in [
        ("words", "say I began with the tests.\nfail The tests stopped: the disk is full", "disk is full"),
        ("died", "say I began with the tests.\ndie", "began"),
        ("limit", "say I began with the tests.\nlimit 95", "limit is reached"),
        ("limit-open", "say I began with the tests.\nlimit 0", "open again"),
    ] {
        new(&mut s, says, until);
        s.run(1500.0);
        shot(&mut s, &format!("fail-{name}"));
    }
    s.window.nova.tell(words::DISK);
    shot(&mut s, "fail-disk");
    s.jump(20.0);
    away(&mut s);
    shot(&mut s, "away-talk");
    s.say("And the letters to customers?");
    s.run(300.0);
    shot(&mut s, "away-said");
    s.press("#control");
    shot(&mut s, "away-inbox");
    s.press("#usage");
    shot(&mut s, "away-usage");
    s.press("#new-tab");
    shot(&mut s, "away-new");
    s.press("#settings");
    s.press("#to-connections");
    shot(&mut s, "away-connected");
    s.key(Key::Escape, NONE);
    s.window.nova.act(|d| d.run(Command::Nova));
    shot(&mut s, "away-nova");
    let mut s = s.beside();
    away(&mut s);
    if let [line, ..] = s.all(".session")[..] {
        s.press_with(line, PointerButton::Primary);
    }
    shot(&mut s, "away-not-loaded");
}

const LONG: &str = "Rechnungsadressenänderungsbestätigung for every customer who moved in the last twelve months and has not told the shop, the post office or the bank where the parcels are to go from the first of January on";

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_very_much() {
    let mut s = Screen::new();
    let code = (0..320).map(|n| format!("item{n} => {n};")).collect::<Vec<_>>().join(" ");
    let row = |of: &dyn Fn(usize) -> String| format!("| {} |", (1..=14).map(of).collect::<Vec<_>>().join(" | "));
    let table = format!(
        "{}\\n{}\\n{}\\n{}",
        row(&|n| format!("Month {n}")),
        row(&|_| "---".into()),
        row(&|n| format!("{}", n * 1375)),
        row(&|n| format!("tea and {n} cups"))
    );
    new(&mut s, &format!("called {LONG}\nsay The rules of {LONG}, one line each."), "one line each");
    shot(&mut s, "much-name");
    s.press("#new-tab");
    new(
        &mut s,
        &format!(
            "say One line:\\n\\n```rust\\n{code}\\n```\\n\\nAnd `{}` in the middle.",
            "a/very/long/path".repeat(12)
        ),
        "in the middle",
    );
    shot(&mut s, "much-code");
    new(&mut s, &format!("say All months:\\n\\n{table}\\n\\nThat is all."), "That is all");
    shot(&mut s, "much-table");
    new(
        &mut s,
        "called 顧客への手紙と返品の規則を新しい価格に合わせて書き直す\nsay 手紙は書けました。四つの文で、何がいつから変わるかを伝えます。価格は税込みです。",
        "税込み",
    );
    shot(&mut s, "much-japanese");
    new(
        &mut s,
        "called رسائل إلى الزبائن حول الأسعار الجديدة\nsay الرسالة جاهزة. تقول في أربع جمل ما الذي يتغير ومتى. السعر 25 يورو مع الضريبة.",
        "جاهزة",
    );
    shot(&mut s, "much-arabic");
    let nine = [
        "The left one: as it was before",
        "The right one: new and wider",
        "Both: one after the other, with a week in between",
        "Neither",
        "Ask the shop",
        "Ask the bank",
        "Wait until January",
        "Only for gifts",
        "Only above 50 euros, because everything below costs more to send back than it is worth",
    ];
    new(
        &mut s,
        &format!(
            "say I read the terms.\nchoose Which of them is it to be? {}",
            nine.map(|it| it.replace(", ", " ")).join(", ")
        ),
        "Which of them",
    );
    shot(&mut s, "much-answers");
    s.press("#control");
    shot(&mut s, "much-inbox");
    let shop = s.window.nova.act(|d| d.make_project(0, "Shop", None));
    for n in 0..300 {
        s.window.nova.act(|d| {
            let tab = d.new_tab(nova_desk::Strip::Browser);
            d.start(
                tab,
                Kind::Page { url: format!("https://shop.example/{n}"), profile: Profile::Mine },
                &format!("Order {n}"),
            );
            _ = shop;
        });
    }
    s.run(2000.0);
    shot(&mut s, "much-pages");
    for n in 0..300 {
        s.press("#new-tab");
        s.say(&format!("say Order {n} is on its way"));
    }
    s.until("all rest", |s| s.window.nova.desk.running().is_empty());
    s.run(1000.0);
    shot(&mut s, "much-sessions");
}

/// The frame, and all that is empty or new: at three widths, in both of the darks.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_frame() {
    fn all(s: &mut Screen, name: &str) {
        for frame in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", frame));
            for wide in [1440.0, 900.0, 480.0] {
                s.window.ui.set_viewport(wide, 800.0, 2.0);
                s.run(500.0);
                s.still(&format!("{name}-{frame}-{wide}"));
            }
        }
        s.window.ui.set_viewport(1440.0, 800.0, 2.0);
        s.run(300.0);
    }
    let ctrl = Modifiers { primary: true, ..NONE };
    let mut s = Screen::new();
    s.until("the agents", |s| s.all(".agents-come").is_empty());
    all(&mut s, "first");
    s.key(Key::Char('k'), ctrl);
    all(&mut s, "find-nothing");
    s.key(Key::Escape, NONE);
    let names =
        ["Refund twice in March", "Opening hours on Sundays", "Invoice 2041 for the bakery", "Login breaks on Safari"];
    for name in names {
        new(&mut s, &format!("called {name}\nsay The tests pass, and the page is mended."), "The tests pass");
    }
    s.press("#new-tab");
    all(&mut s, "new");
    s.types("make the order page faster");
    all(&mut s, "new-typed");
    s.window.nova.act(|d| d.run(Command::Close));
    s.key(Key::Char('k'), ctrl);
    all(&mut s, "find");
    s.types("in");
    s.until("all was looked through", |s| !s.window.nova.desk.searching());
    all(&mut s, "find-typed");
    s.key(Key::Escape, NONE);
    s.key(Key::Char('d'), ctrl);
    all(&mut s, "split");
    s.window.nova.act(|d| d.run(Command::Close));
    for n in 0..14 {
        s.window.nova.act(|d| {
            let new = d.new_tab(nova_desk::Strip::Browser);
            let kind =
                nova_model::Kind::Page { url: format!("https://example.org/{n}"), profile: nova_model::Profile::Mine };
            d.start(new, kind, names[n % 4]);
        });
    }
    s.run(300.0);
    s.window.ui.set_viewport(900.0, 800.0, 2.0);
    s.run(300.0);
    s.press("#more-tabs");
    s.run(400.0);
    s.still("tabs-gray-900");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_comes() {
    let mut s = Screen::with(|data| std::fs::write(data.join("silent"), "").unwrap());
    shot(&mut s, "comes-agents");
    s.say("say Later");
    s.run(200.0);
    shot(&mut s, "comes-first-words");
    s.press("#control");
    shot(&mut s, "comes-inbox");
    std::fs::remove_file(s.folder().join("silent")).unwrap();
}
