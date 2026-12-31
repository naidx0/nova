//! With a program of our own that nobody sees, through the real way of the system. Nothing listens to the person here, and
//! no other program is asked for anything. By hand, because whoever runs it must be allowed already to work in other
//! programs, and the screen must not be locked: a locked Mac tells nobody what is in a window.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::{act, is_locked, see, works};
use crate::line::{Line, Shared};
use crate::{Answer, Ask, End, LentId, News, Uuid, Want, WindowId, Windows};

struct Shop {
    child: Running,
    log: PathBuf,
    shared: Arc<Shared>,
    _folder: tempfile::TempDir,
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill().and_then(|()| self.0.wait());
    }
}

fn until<T>(mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(5) {
        if let Some(found) = look() {
            return Some(found);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// The program is made once, with the compiler that Rust needs here anyway.
fn made() -> &'static PathBuf {
    static MADE: OnceLock<PathBuf> = OnceLock::new();
    MADE.get_or_init(|| {
        let to = std::env::temp_dir().join(format!("nova-specimen-{}", std::process::id()));
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mac/specimen.m");
        let done = Command::new("cc").args(["-fobjc-arc", "-framework", "Cocoa", from, "-o"]).arg(&to).status();
        assert!(done.unwrap().success());
        to
    })
}

impl Shop {
    fn new() -> Self {
        Self::with("")
    }

    fn with(how: &str) -> Self {
        assert!(act::may(false) && !is_locked(), "Not allowed to work in other programs, or the screen is locked.");
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("log");
        let child = Command::new(made())
            .arg(&log)
            .args(["Shop of the walk", how])
            .stdin(Stdio::piped())
            .spawn()
            .map(Running)
            .unwrap();
        let ready =
            || std::fs::read_to_string(&log).ok()?.lines().find_map(|it| it.strip_prefix("ready ")?.parse().ok());
        let window = until(|| ready().map(WindowId).filter(|it| see::one(*it).is_some())).expect("it is open");
        let shared = Arc::new(Shared::new(LentId(Uuid::now_v7()), window, Arc::new(|_, _: News| ())));
        Self { child, log, shared, _folder: folder }
    }

    fn does(&self, program: &str) -> Answer {
        let (tell, hears) = channel();
        let run = self.shared.note(|board| {
            board.run += 1;
            board.until = Some(Instant::now() + Duration::from_secs(20));
            board.done = Some(Box::new(move |answer| _ = tell.send(answer)));
            board.run
        });
        works(Line { shared: self.shared.clone(), run }, &Want::Run { program: program.into() });
        self.shared.note(|board| board.run = run);
        hears.recv_timeout(Duration::from_secs(25)).unwrap()
    }

    /// Whether it was told exactly this since it began, in this order. What it hears of each letter counts for nothing.
    fn did(&self, all: &[&str]) {
        let mut now = vec![];
        let look = || {
            let log = std::fs::read_to_string(&self.log).unwrap();
            now = log
                .lines()
                .filter(|it| !["ready ", "twin is ", "typed "].iter().any(|word| it.starts_with(word)))
                .map(str::to_owned)
                .collect();
            (now == all).then_some(())
        };
        let done = until(look);
        assert!(done.is_some(), "it did {now:?} and not {all:?}");
    }

    fn done(&self, program: &str) -> String {
        let answer = self.does(program);
        assert_eq!(answer.end, End::Done, "{program}: {}", answer.text);
        answer.text
    }
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn a_window_reads_as_short_text_and_a_password_is_never_in_it() {
    let shop = Shop::new();
    let said = shop.done("return look()");
    println!("{said}");
    for words in [
        "\"Shop of the walk\" ",
        "field \"Name\"",
        "password \"Password\" = (hidden)",
        "choice \"Country\" = \"Iceland\"",
        "checkbox \"Remember me\" (off)",
        "slider \"Loud\" = \"10\"",
        "button \"Save\"",
        "button \"Later\" (switched off)",
        "Not saved",
        &format!("Menus: {}, File", made().file_name().unwrap().to_string_lossy()),
    ] {
        assert!(said.contains(words), "{words} is not in it");
    }
    assert!(said.contains("option \"Fruit 2\"") && !said.contains("Fruit 30"), "only what one sees of the list");
    assert!(!said.contains("plum-tree"));
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn an_errand_is_done_in_the_background_and_the_program_hears_of_it() {
    let shop = Shop::new();
    let front = see::open().first().map(|it| it.id);
    let said = shop.done("type('Name', 'Grace'); press('Remember me'); type('Loud', '40'); press('Save'); waitFor('Saved'); return read('Name')");
    assert_eq!(said, "Grace");
    shop.did(&["remember 1", "loud 40", "save"]);
    let log = std::fs::read_to_string(&shop.log).unwrap();
    assert!(log.contains("typed Grace\n"), "the program hears that somebody types: {log}");
    shop.done("type('Name', ' Hopper', { add: true }); key('Enter', 'Name')");
    shop.did(&["remember 1", "loud 40", "save", "entered Grace Hopper"]);
    shop.done("menu('File > Save as')");
    shop.did(&["remember 1", "loud 40", "save", "entered Grace Hopper", "menu save"]);
    assert_eq!(see::open().first().map(|it| it.id), front, "nothing came to the front");
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn a_key_with_cmd_does_what_its_line_in_the_menu_does() {
    let shop = Shop::new();
    shop.done("key('Cmd+S')");
    shop.did(&["menu save"]);
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn a_line_of_a_list_is_chosen_also_when_it_is_out_of_sight() {
    let shop = Shop::new();
    shop.done("choose('Fruits', 'Fruit 3')");
    shop.did(&["fruit 3"]);
    let said = shop.done("const more = scroll('down', 'Fruits'); say(more); return look()");
    assert!(said.starts_with("true") && !said.contains("option \"Fruit 2\""), "{said}");
    shop.done("choose('Fruits', 'Fruit 38')");
    shop.did(&["fruit 3", "fruit 38"]);
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn a_question_of_the_program_is_answered_too() {
    let shop = Shop::new();
    shop.done("press('Delete'); waitFor('cannot be undone'); press('Yes, delete')");
    shop.did(&["dialog", "deleted"]);
}

/// As Nova does it: lent, asked, warned and given back, with the thread that watches.
#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn it_is_lent_warned_of_and_taken_back() {
    let mut shop = Shop::new();
    let (tell, news) = channel();
    let all = Windows::new(move |_, news| _ = tell.send(news));
    let id = all.lend(shop.shared.window).unwrap();
    assert!(all.lend(shop.shared.window).is_err(), "only once");
    all.warns(id);
    let asks = |program: &str| {
        let (tell, hears) = channel();
        let want = Want::Run { program: program.into() };
        all.ask(id, Ask { by: Uuid::now_v7(), want, limit: Duration::from_secs(20) }, move |answer| {
            _ = tell.send(answer)
        });
        hears
    };
    let answer = asks("press('Send'); return 'out'").recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((answer.end, &*answer.text), (End::Done, "out"));
    let said: Vec<News> = news.try_iter().collect();
    assert!(said.contains(&News::Soon(Some("press \"Send to 3 people\"".into()))), "{said:?}");
    shop.did(&["send"]);
    // Stop, and then the person takes it: neither of them sends a second time.
    let answer = asks("press('Send')");
    while !matches!(news.recv_timeout(Duration::from_secs(5)).unwrap(), News::Soon(Some(_))) {}
    all.let_mouse(id, false);
    assert!(answer.recv_timeout(Duration::from_secs(1)).unwrap().text.contains("stopped this"));
    let answer = asks("press('Send')");
    while !matches!(news.recv_timeout(Duration::from_secs(5)).unwrap(), News::Soon(Some(_))) {}
    all.take(id);
    assert_eq!(answer.recv_timeout(Duration::from_secs(1)).unwrap().end, End::Taken);
    all.give_back(id);
    std::thread::sleep(Duration::from_millis(3_200));
    shop.did(&["send"]);
    // One that is closed is not lent any more, and that is said.
    let _ = shop.child.0.kill();
    let gone = |it: News| matches!(it, News::Gone(_)).then_some(());
    assert!(until(|| news.try_recv().ok().and_then(gone)).is_some());
    assert!(all.holder(id).is_none());
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn what_cannot_be_done_is_said_and_nothing_happens() {
    let shop = Shop::new();
    for (program, says) in [
        ("press('Later')", "switched off"),
        ("menu('File > Print')", "Save as"),
        ("key('PageDown')", "in the background"),
        ("mouse('Save')", "stays theirs"),
        ("choose('Fruits', 'Plum')", "Plum"),
    ] {
        let answer = shop.does(program);
        assert!(answer.end == End::Failed && answer.text.contains(says), "{program}: {}", answer.text);
    }
    shop.did(&[]);
}

#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn a_picture_of_a_part_says_where_it_is() {
    let shop = Shop::new();
    let answer = shop.does("picture('Save')");
    assert_eq!((answer.end, answer.pictures.len()), (End::Done, 1), "{}", answer.text);
    let (picture, _) = shop.shared.board().picture.clone().unwrap();
    assert!(
        picture.scale >= 1.0 && picture.corner.0 > 0 && picture.corner.1 > 300,
        "{} {:?}",
        picture.scale,
        picture.corner
    );
}

use crate::reach::{Part, Role};
use crate::words::{Numbers, tell};

fn node(at: usize, deep: usize, role: Role, name: &str, value: &str) -> Part {
    Part { at, key: vec![at as i32], role, deep, seen: true, name: name.into(), value: value.into(), ..Part::default() }
}

#[test]
fn row_uses_first_public_text_once_and_keeps_the_field() {
    let mut tree = [
        node(0, 0, Role::Thing("option"), "", ""),
        node(1, 1, Role::Cell, "", ""),
        node(2, 2, Role::Thing("password"), "", ""),
        node(3, 2, Role::Thing("field"), "", "Fruit 3"),
        node(4, 2, Role::Words, "Ripe", ""),
        node(5, 1, Role::Thing("button"), "Buy", ""),
    ];
    tree[2].hidden = true;
    tree[3].field = true;
    act::describe(&mut tree);
    let said = tell(&tree, &mut Numbers::default(), "Shop", "Shop", false);
    assert_eq!(tree[0].name, "Fruit 3");
    assert_eq!(said.matches("Fruit 3").count(), 1, "{said}");
    assert!(said.contains("[3] field") && said.contains("Ripe") && said.contains("[4] button \"Buy\""), "{said}");
}

#[test]
fn buttons_have_names_even_outside_the_form() {
    let mut tree = [node(0, 0, Role::Thing("button"), "", ""), node(1, 0, Role::Thing("button"), "Save", "")];
    act::describe(&mut tree);
    assert_eq!(act::button("AXCloseButton"), "Close");
    assert_eq!(act::button("AXIncrementPage"), "Page forward");
    assert_eq!(tree[0].name, "Unlabelled");
    assert_eq!(tree[1].name, "Save");
}

#[test]
fn a_focused_window_of_a_background_program_cannot_take_page_down() {
    let tree = [node(0, 0, Role::Group("dialog"), "Shop", "")];
    let focused = !tree.is_empty();
    let why = act::key_code("PageDown", focused, false).unwrap_err();
    assert!(String::from(why).contains("in the background"));
    assert_eq!(act::key_code("PageDown", focused, true).unwrap(), 121);
}

#[test]
fn a_line_of_a_menu_is_known_by_its_sign_or_by_the_number_of_its_key() {
    assert!(act::has_key("S", "", "s") && act::has_key("1", "", "1") && act::has_key("", "36", "Enter"));
    assert!(!act::has_key("", "", "s") && !act::has_key("", "", "Enter") && !act::has_key("S", "1", "d"));
}

#[test]
fn capture_preflight() {
    println!("locked={} capture={}", is_locked(), see::may_see());
    assert!(see::capture_access(true, false).is_ok());
    let why = |allowed, locked| String::from(see::capture_access(allowed, locked).unwrap_err());
    assert!(why(false, false).contains("Screen & System Audio Recording"));
    assert!(why(true, true).contains("Unlock"));
}

#[test]
fn large_tree() {
    let mut tree = Vec::new();
    for row in 0..200 {
        let name = format!("Fruit {row}");
        tree.push(node(tree.len(), 0, Role::Thing("option"), "", ""));
        for depth in 1..=11 {
            tree.push(node(tree.len(), depth, Role::Group("group"), "", ""));
            tree.push(node(tree.len(), depth + 1, Role::Other, "", ""));
        }
        tree.push(node(tree.len(), 12, Role::Thing("field"), "", &name));
        tree.push(node(tree.len(), 1, Role::Thing("button"), "Buy", ""));
    }
    act::describe(&mut tree);
    let said = tell(&tree, &mut Numbers::default(), "Shop", "Shop", false);
    let numbers =
        said.lines().filter_map(|line| line.trim_start().strip_prefix('[')?.split_once(']')?.0.parse::<usize>().ok());
    assert!(numbers.eq(1..=600));
}

#[test]
fn a_password_is_black_in_the_picture_at_two_dots_for_a_point() {
    use crate::{Room, canvas::Canvas};
    let mut it = Canvas { wide: 20, high: 10, dots: vec![0xff_ffff; 200] };
    it.covers(
        &[Room { left: 102, top: 201, right: 104, bottom: 203 }],
        Room { left: 100, top: 200, right: 110, bottom: 205 },
        2.0,
    );
    let black =
        it.dots.iter().enumerate().filter(|(_, dot)| **dot == 0).map(|(n, _)| (n % 20, n / 20)).collect::<Vec<_>>();
    assert_eq!((black.len(), black[0], black[15]), (16, (4, 2), (7, 5)));
}

/// Without the word of the person the system gives no names, and two windows of one program must not look the same.
#[test]
fn windows_without_a_name_get_that_of_their_program_or_are_counted() {
    let one = |id, process, program: &str| see::Seen {
        id: WindowId(id),
        process,
        layer: 0,
        shown: true,
        room: crate::Room::default(),
        name: program.into(),
        program: program.into(),
    };
    let named = |titles: &dyn Fn(i32) -> Vec<(WindowId, String)>| {
        let mut all = [one(1, 7, "Shop"), one(2, 8, "Paper"), one(3, 7, "Shop")];
        see::names(&mut all, titles);
        all.map(|it| it.name)
    };
    assert_eq!(named(&|_| vec![]), ["Shop, 1 from the front", "Paper", "Shop, 2 from the front"]);
    let told = |process| {
        if process == 7 { vec![(WindowId(3), "Order".into()), (WindowId(1), "Order".into())] } else { vec![] }
    };
    assert_eq!(named(&told), ["Order", "Paper", "Order"], "as their programs call them");
}

/// Two windows with one name in one place: the number decides, and one that cannot be reached is not mixed up with its twin.
#[test]
#[ignore = "by hand: looks at a window through the real system"]
fn of_two_windows_that_look_the_same_only_the_lent_one_is_reached() {
    let shop = Shop::with("twins");
    let ready = std::fs::read_to_string(&shop.log).unwrap();
    let twin: usize = ready.lines().find_map(|it| it.strip_prefix("twin is ")).unwrap().parse().unwrap();
    assert_ne!(twin, shop.shared.window.0);
    shop.done("press('Save')");
    shop.did(&["save"]);
    let other = Shop {
        shared: Arc::new(Shared::new(LentId(Uuid::now_v7()), WindowId(twin), Arc::new(|_, _: News| ()))),
        ..shop
    };
    other.done("press('Save')");
    other.did(&["save", "twin save"]);
}

/// They are called on this Mac as we wrote them down.
#[test]
fn what_apple_brings_along_is_lent_window_by_window() {
    use objc2_foundation::{NSBundle, NSString};
    for path in [
        "/System/Library/CoreServices/Finder.app",
        "/System/Applications/Utilities/Terminal.app",
        "/System/Applications/Utilities/Script Editor.app",
        "/System/Applications/Utilities/Activity Monitor.app",
        "/System/Applications/Utilities/Disk Utility.app",
        "/System/Applications/Utilities/Screen Sharing.app",
        "/System/Applications/System Settings.app",
        "/System/Applications/Passwords.app",
        "/Applications/Safari.app",
    ] {
        let Some(it) = NSBundle::bundleWithPath(&NSString::from_str(path)) else {
            println!("{path} is not on this one");
            continue;
        };
        let called = it.bundleIdentifier().expect(path).to_string();
        println!("{path}: {called}");
        assert!(crate::one_by_one(&called), "{path} is {called}");
    }
}
