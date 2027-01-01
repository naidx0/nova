//! The row of sites under the box of a new tab, as somebody sees and presses it.

use nova_desk::Strip;
use nova_pages::others::Page;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use super::{seen, web};
use crate::nova::now;
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const DAY: i64 = 24 * 3_600_000;

fn named(s: &Screen, it: NodeId, what: &str) -> String {
    s.window.ui.attr(it, what).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

fn row(s: &Screen) -> Vec<String> {
    s.all(".pane.on .site").into_iter().map(|it| named(s, it, "aria-label")).collect()
}

fn site(s: &Screen, name: &str) -> NodeId {
    let all = s.all(".pane.on .site").into_iter().find(|it| named(s, *it, "aria-label") == name);
    all.unwrap_or_else(|| panic!("no {name} in {:?}", row(s)))
}

fn picture(colour: [u8; 4], wide: u32) -> Vec<u8> {
    let file = tempfile::NamedTempFile::with_suffix(".png").unwrap();
    let dots = vec![stencil_ui::color::Rgba8(colour); (wide * wide) as usize];
    stencil_image::write_png(file.path(), wide, wide, &dots).unwrap();
    std::fs::read(file.path()).unwrap()
}

fn new_tab(s: &mut Screen, strip: Strip) {
    s.window.nova.act(|d| _ = d.new_tab(strip));
    s.window.nova.focus_box();
    s.run(300.0);
}

/// Two bookmarks, three sites where they were, the last one last, and a history out of another browser.
fn been() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let known = &mut web(&mut s.window.nova).known;
    let brought = |address: &str, title: &str, folder: Option<&str>| Page {
        address: address.into(),
        title: title.into(),
        times: 90,
        last: now(),
        folder: folder.map(str::to_owned),
    };
    _ = known.brought(
        vec![
            brought("https://raw.example/a?b=c", "Raw", None),
            brought("https://maps.example/", "Maps", None),
            brought("https://soup.example/", "Soup", Some("Recipes")),
        ],
        now(),
    );
    _ = known.marks("https://bread.example/", "Bread", true);
    for (n, address) in
        ["https://www.shop.example/", "https://maps.example/", "https://news.example/"].iter().enumerate()
    {
        _ = known.came(address, "A long title that nobody asked for", now() - DAY + n as i64 * 1_000);
    }
    _ = known.has_icon("https://news.example/", &picture([200, 60, 50, 255], 32));
    // Nothing can be made out on these.
    _ = known.has_icon("https://maps.example/", &picture([0, 0, 0, 0], 32));
    _ = known.has_icon("https://www.shop.example/", &picture([200, 60, 50, 255], 8));
    new_tab(&mut s, Strip::Agent);
    s
}

/// Soup came out of another browser and was never opened here, so it has the last place.
const ALL: [&str; 5] = ["Bread", "news.example", "maps.example", "shop.example", "Soup"];

/// Only pictures, from left to right, in the middle under the box.
#[test]
fn one_row_of_pictures_has_the_bookmarks_and_then_the_last_sites_and_nothing_imported() {
    let mut s = been();
    for strip in [Strip::Agent, Strip::Browser] {
        new_tab(&mut s, strip);
        assert_eq!(row(&s), ALL);
        assert!(s.all(".pane.on .closed").is_empty() && !s.says(".pane.on .fresh").contains("Recently closed"));
        assert!(!s.says(".pane.on .fresh").contains("example"), "no address: {}", s.says(".pane.on .fresh"));
        // One has a picture of its own. The others have their letter, and that in the same shape.
        assert_eq!(s.each(".pane.on .site-letter"), ["B", "M", "S", "S"]);
        assert_eq!(s.all(".pane.on .site .site-face").len(), 1);
        for wide in [480.0, 860.0, 1440.0, 3600.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(400.0);
            let all: Vec<_> = s.all(".pane.on .site").into_iter().map(|it| s.rect(it)).collect();
            let (kinds, dock) = (s.rect(s.one(".pane.on .kinds")), s.rect(s.one(".pane.on .fresh .box")));
            assert!(all.iter().all(|it| it[1..] == all[0][1..]), "one line, one shape at {wide}: {all:?}");
            assert!(all[0][1] >= kinds[1] + kinds[3], "under the kinds at {wide}");
            let middle = (all[0][0] + all.last().unwrap()[0] + all[0][2]) / 2.0;
            assert!((middle - (dock[0] + dock[2] / 2.0)).abs() < 1.0, "{middle} in the middle of {dock:?} at {wide}");
        }
    }
    // While one types it is gone, and what came over helps.
    s.types("raw");
    s.run(100.0);
    assert!(row(&s).is_empty());
    assert!(s.each(".ways .goes-first").iter().any(|it| it == "Raw"), "{:?}", s.each(".ways .goes-first"));
}

#[test]
fn each_of_them_opens_here_and_behind_with_cmd_or_the_middle_button() {
    let at = ["bread.example", "news.example", "maps.example", "shop.example", "soup.example"];
    for (name, at) in ALL.into_iter().zip(at) {
        let mut s = been();
        let tabs = |s: &Screen| s.window.nova.desk.tabs().len();
        let had = tabs(&s);
        s.press_with(site(&s, name), PointerButton::Primary);
        s.until("the page", |s| s.says(".pane.on .page-address").contains(at));
        assert_eq!(tabs(&s), had, "{name} took the place of the new tab");
        for behind in
            [(PointerButton::Auxiliary, PLAIN), (PointerButton::Primary, Modifiers { primary: true, ..PLAIN })]
        {
            let mut s = been();
            let (had, new) = (tabs(&s), s.window.nova.here());
            s.press_modified(site(&s, name), behind.0, behind.1);
            s.run(200.0);
            assert_eq!(
                (tabs(&s), s.window.nova.here()),
                (had + 1, new),
                "{name}, {behind:?}: behind, and one stays here"
            );
        }
    }
}

#[test]
fn a_right_press_hides_one_and_undo_or_the_menu_has_it_back() {
    let mut s = been();
    for name in ["maps.example", "Soup"] {
        s.press_with(site(&s, name), PointerButton::Secondary);
        s.choose("Hide");
        s.run(300.0);
        assert!(!row(&s).contains(&name.to_owned()), "{:?}", row(&s));
        assert!(seen(&s.window.nova).known.is_marked("https://soup.example/"), "it stays a bookmark");
        s.press("#note-undo");
        s.run(300.0);
        assert_eq!(row(&s), ALL);
    }
    s.press_with(site(&s, "news.example"), PointerButton::Secondary);
    s.choose("Hide");
    let file = s.window.nova.data.join("window/new-tab");
    s.until("it is written down", |_| std::fs::read_to_string(&file).is_ok_and(|it| it.contains("news.example")));
    s.press(".pane.on .sites-more");
    s.choose("Show hidden sites");
    s.run(300.0);
    assert_eq!(row(&s), ALL);
}

#[test]
fn what_stands_there_is_chosen_at_the_end_of_the_row_and_stays_so() {
    let mut s = been();
    s.say("say The first one");
    s.until("an answer", |s| {
        s.says(".answer").contains("The first message was sent with the earlier text. This one wasn't.")
            && s.window.nova.desk.running().is_empty()
    });
    // What has a tab is not offered.
    let talk = s.window.nova.desk.tab().unwrap().id;
    new_tab(&mut s, Strip::Agent);
    s.window.nova.act(|d| d.close_tab(talk));
    s.run(300.0);
    assert_eq!(s.all(".pane.on .lasts").len(), 1);
    let seen_at_all = |s: &mut Screen| {
        let it = s.one(".pane.on .sites-more");
        s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
    };
    s.over_nothing();
    s.run(400.0);
    assert_eq!(seen_at_all(&mut s), 0.0);
    s.over(site(&s, "Bread"));
    s.run(400.0);
    assert_eq!(seen_at_all(&mut s), 1.0, "the pointer is near");
    let turns = |s: &mut Screen, what: &str| {
        s.press(".pane.on .sites-more");
        s.choose(what);
        s.run(300.0);
    };
    turns(&mut s, "Bookmarks");
    assert_eq!(row(&s), ["news.example", "maps.example", "shop.example"]);
    turns(&mut s, "Recent sites");
    assert!(row(&s).is_empty() && s.all(".pane.on .sites-more").len() == 1, "there is a way back");
    turns(&mut s, "Sessions");
    assert!(s.all(".pane.on .lasts").is_empty());
    let file = s.window.nova.data.join("window/new-tab");
    s.until("it is written down", |_| std::fs::read_to_string(&file).is_ok_and(|it| it.matches("true").count() == 3));
    let mut s = s.again();
    new_tab(&mut s, Strip::Agent);
    assert!(row(&s).is_empty() && s.all(".pane.on .lasts").is_empty());
    turns(&mut s, "Sessions");
    assert_eq!(s.all(".pane.on .lasts").len(), 1);
    s.key(Key::Escape, PLAIN);
}

/// What was brought over can go again, and comes back when that was a mistake.
#[test]
fn imported_history_goes_with_one_yes_and_what_i_did_here_stays() {
    let mut s = been();
    s.sheet("browser");
    s.run(300.0);
    let line = s.one("#forget-imported");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#forget-imported");
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Remove imported history?");
    // Soup is one as well: they were there 90 times.
    assert_eq!(s.says(".yes-line"), "Removes 3 pages. Bookmarks are kept.");
    assert!(!seen(&s.window.nova).known.like("raw", now(), 9).is_empty(), "nothing before I say so");
    s.press("#yes");
    s.until("the tick", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    assert!(s.all("#forget-imported").is_empty(), "nothing is left to remove");
    // Until Nova closes it can come back, with what I did since.
    s.press("#remember-imported");
    s.run(300.0);
    let known = &mut web(&mut s.window.nova).known;
    assert_eq!(
        (known.imported(), known.like("raw", now(), 9)[0].times, known.like("maps", now(), 9)[0].times),
        (3, 90, 91)
    );
    _ = known.forgets_imported();
    _ = known.came("https://raw.example/a?b=c", "Raw", now());
    _ = known.remembers();
    assert_eq!((known.like("raw", now(), 9)[0].times, known.recent().next().unwrap().site()), (91, "raw.example"));
    _ = known.forgets_imported();
    assert_eq!(known.like("raw", now(), 9)[0].times, 1, "the visit of mine stays");
    _ = known.remembers();
    _ = known.forgets_imported();
    let mut s = been();
    s.sheet("browser");
    s.run(300.0);
    let line = s.one("#forget-imported");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#forget-imported");
    s.run(300.0);
    s.press("#yes");
    s.run(2_500.0);
    let known = &seen(&s.window.nova).known;
    assert!(known.like("raw", now(), 9).is_empty());
    assert!(known.is_marked("https://soup.example/") && known.is_marked("https://bread.example/"));
    let maps = known.like("maps", now(), 9)[0];
    assert_eq!((maps.times, maps.last < now() - DAY / 2), (1, true), "as often as I was there in Nova");
    let files = s.window.nova.data.join("window/sites");
    s.until("it is off the disk", |_| std::fs::read_to_string(&files).is_ok_and(|it| !it.contains("raw.example")));
    new_tab(&mut s, Strip::Agent);
    s.key(Key::Escape, PLAIN);
    s.run(300.0);
    assert_eq!(row(&s), ALL);
}

/// Until now nothing said what came over: such a page has no hour of the day and no picture.
#[test]
fn what_came_over_before_it_was_marked_is_known_too() {
    let hour = r#""parts":[0,0,0,1,0,0,0,0]"#;
    let sites = format!(
        r#"[{{"address":"https://raw.example/","title":"Raw","times":50,"last":5}},
            {{"address":"https://mine.example/","title":"Mine","times":1,"last":4,{hour}}}]"#
    );
    let kept = |more: &[&str]| {
        let mut all = vec![("sites".to_owned(), sites.clone().into_bytes())];
        all.extend(more.iter().map(|it| ((*it).to_owned(), b"1".to_vec())));
        super::known::Known::read(&all)
    };
    let last =
        |known: &super::known::Known| known.sites(9, 9).into_iter().map(|it| it.site().to_owned()).collect::<Vec<_>>();
    assert_eq!(last(&kept(&["brought-over"])), ["mine.example"]);
    assert_eq!(last(&kept(&[])).len(), 2, "nothing was brought over");
}

#[test]
fn many_bookmarks_leave_room_for_the_last_sites() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    for n in 0..20 {
        _ = known.marks(&format!("https://mark{n:02}.example/"), &format!("Mark {n:02}"), true);
        _ = known.came(&format!("https://site{n:02}.example/"), "", now() - 100 + n);
    }
    s.run(100.0);
    let all = row(&s);
    assert_eq!((all.len(), all.iter().filter(|it| it.ends_with(".example")).count()), (10, 4), "{all:?}");
    assert_eq!(all[6], "site19.example", "the last one first");
}

/// One that came over and was opened here since is theirs, and each dot of a picture is one of the screen.
#[test]
fn a_bookmark_that_came_over_stands_with_mine_once_it_was_opened_here() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    _ = known.came("https://soup.example/", "Soup", now());
    _ = known.has_icon("https://soup.example/", &picture([60, 170, 90, 255], 32));
    s.run(100.0);
    assert_eq!(row(&s), ["Bread", "Soup", "news.example", "maps.example", "shop.example"]);
    let face = s.all(".pane.on .site .site-face")[0];
    assert_eq!(s.rect(face)[2..], [super::icon::SIDE, super::icon::SIDE]);
}

fn over(address: &str, folder: Option<&str>) -> Page {
    Page { address: address.into(), title: "Over".into(), times: 0, last: 0, folder: folder.map(str::to_owned) }
}

#[test]
fn a_site_where_i_was_does_not_stand_there_again_for_a_bookmark_that_came_over() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    let all = ["https://news.example/today", "https://twice.example/a", "https://twice.example/b"];
    _ = known.brought(all.iter().map(|it| over(it, Some("Old"))).collect(), now());
    s.run(100.0);
    assert_eq!(row(&s), ["Bread", "news.example", "maps.example", "shop.example", "Over", "Soup"]);
}

/// The site was hidden, and not only one page of it.
#[test]
fn a_hidden_site_does_not_come_back_by_a_bookmark_that_came_over() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    _ = known.brought(vec![over("https://news.example/today", Some("Old"))], now());
    s.run(100.0);
    s.press_with(site(&s, "news.example"), PointerButton::Secondary);
    s.choose("Hide");
    s.run(300.0);
    assert_eq!(row(&s), ["Bread", "maps.example", "shop.example", "Soup"]);
}

#[test]
fn a_site_whose_bookmark_has_no_room_stands_there_as_where_i_was_last() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    for n in 0..14 {
        let address = format!("https://mark{n:02}.example/");
        _ = known.marks(&address, &format!("Mark {n:02}"), true);
        (n..12).for_each(|_| _ = known.came(&address, "", now() - 9 * DAY));
    }
    for n in 10..14 {
        _ = known.came(&format!("https://mark{n}.example/other"), "", now());
    }
    s.run(100.0);
    let all = row(&s);
    assert_eq!((all.len(), all.iter().filter(|it| it.ends_with(".example")).count()), (10, 4), "{all:?}");
}

/// A site put it into its address, and the version before wrote that down.
#[test]
fn a_start_takes_an_old_password_out_of_the_history_on_the_disk() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("window/sites");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let old = br#"[{"address":"https://old.example/in?password=tiger","title":"Old","times":3,"last":4}]"#;
    std::fs::write(&file, old).unwrap();
    let _nova = crate::nova::Nova::alone(data.path().into(), false).unwrap();
    let kept = || std::fs::read_to_string(&file).unwrap_or_default();
    let began = std::time::Instant::now();
    while kept().contains("tiger") && began.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(kept().contains("https://old.example/in\"") && !kept().contains("tiger"), "{}", kept());
}

/// So the version before wrote a bookmark whose history was removed.
#[test]
fn an_old_bookmark_that_came_over_and_was_never_opened_is_not_mine() {
    let sites = br#"[{"address":"https://old.example/","title":"Old","times":0,"last":0,"mark":"Recipes"},
        {"address":"https://mine.example/","title":"Mine","times":3,"last":4,"mark":"","parts":[0,0,0,3,0,0,0,0]}]"#;
    let kept = [("sites".to_owned(), sites.to_vec()), ("brought-over".to_owned(), b"1".to_vec())];
    let known = super::known::Known::read(&kept);
    let mut mine: Vec<_> = known.marked_like("", 9, 9).into_iter().map(|it| (it.site(), known.is_theirs(it))).collect();
    mine.sort_unstable();
    assert_eq!(mine, [("mine.example", true), ("old.example", false)]);
}

/// Whichever came first, the star or the other browser.
#[test]
fn a_bookmark_of_mine_stands_first_whatever_another_browser_knew_of_it() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    _ = known.brought(vec![over("https://bread.example/", None), over("https://mail.example/#inbox", None)], now());
    _ = known.came("https://mail.example/#inbox", "", now() - 2 * DAY);
    _ = known.marks("https://mail.example/#inbox", "Mail", true);
    _ = known.brought(vec![over("https://bread.example/", Some("Old"))], now());
    s.run(100.0);
    assert_eq!(row(&s), ["Bread", "Over", "news.example", "maps.example", "shop.example", "Soup"]);
}

#[test]
fn a_bookmark_that_came_over_is_mine_also_when_its_page_is_kept_under_another_address() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    let long = format!("https://long.example/a?{}", "b=c&".repeat(80));
    let all = ["https://part.example/#inbox", "http://safe.example/", &long];
    _ = known.brought(all.iter().map(|it| over(it, Some("Old"))).collect(), now());
    for address in ["https://part.example/#inbox", "https://safe.example/", &long] {
        _ = known.came(address, "", now() - 2 * DAY);
    }
    s.run(100.0);
    assert_eq!(row(&s)[..4], ["Bread", "Over", "Over", "Over"], "{:?}", row(&s));
}

#[test]
fn sites_that_have_a_bookmark_of_mine_keep_no_place_free() {
    let mut s = been();
    let known = &mut web(&mut s.window.nova).known;
    for name in ["news", "maps", "www.shop", "d", "e", "f"] {
        let address = format!("https://{name}.example/");
        _ = known.came(&address, &format!("Mark {name}"), now());
        _ = known.marks(&address, name, true);
    }
    s.run(100.0);
    let all = row(&s);
    assert_eq!((all.len(), all.last().unwrap().as_str()), (8, "Soup"), "{all:?}");
    assert!(!all.iter().any(|it| it.ends_with(".example")), "each by the name of its bookmark: {all:?}");
}

/// `NOVA_PICTURES=<folder>`: the page in both looks and at every width, at rest and with the pointer on the row.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_row_of_sites() {
    let mut s = lively();
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (wide, high, part) in
            [(480.0, 800.0, 2.0), (860.0, 800.0, 2.0), (1440.0, 900.0, 2.0), (3600.0, 2182.0, 1.0)]
        {
            s.window.ui.set_viewport(wide, high, part);
            s.over_nothing();
            s.run(500.0);
            s.shot(&format!("sites-{ground}-{wide}"));
            s.over(site(&s, "Bread"));
            s.run(900.0);
            s.shot(&format!("sites-{ground}-{wide}-over"));
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press(".pane.on .sites-more");
    s.run(400.0);
    s.shot("sites-menu");
    s.key(Key::Escape, PLAIN);
    s.sheet("browser");
    s.run(400.0);
    let line = s.one("#forget-imported");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(400.0);
    s.shot("sites-settings");
}

fn lively() -> Screen {
    let mut s = been();
    for (n, (name, colour)) in [
        ("letters.example", [90, 140, 230, 255]),
        ("green.example", [60, 170, 90, 255]),
        ("dark.example", [24, 24, 28, 255]),
    ]
    .into_iter()
    .enumerate()
    {
        let address = format!("https://{name}/");
        let known = &mut web(&mut s.window.nova).known;
        _ = known.came(&address, "", now() + n as i64);
        _ = known.has_icon(&address, &picture(colour, 32));
    }
    // Whoever takes the pictures can lay real ones beside them, each by the name of its site.
    let real = std::env::var_os("NOVA_PICTURES").map(|it| std::path::Path::new(&it).join("icons"));
    let real = real.and_then(|it| std::fs::read_dir(it).ok()).into_iter().flatten().flatten();
    for (n, file) in real.enumerate() {
        let address = format!("https://{}/", file.path().file_stem().unwrap().to_string_lossy());
        let known = &mut web(&mut s.window.nova).known;
        _ = known.came(&address, "", now() + 10 + n as i64);
        _ = known.has_icon(&address, &std::fs::read(file.path()).unwrap());
    }
    s.say("called The till rounds twice\nsay It is mended");
    s.until("an answer", |s| s.says(".answer").contains("mended"));
    new_tab(&mut s, Strip::Agent);
    s
}

/// `NOVA_PICTURES=<folder>`: the pointer comes to the row and goes along it, one is hidden, comes back, and one opens. 120
/// pictures for each second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_row_of_sites() {
    let mut s = lively();
    s.window.ui.set_viewport(860.0, 640.0, 2.0);
    s.over_nothing();
    s.run(500.0);
    let mut n = 0;
    let mut takes = |s: &mut Screen, pictures: usize| {
        for _ in 0..pictures {
            s.pictures.invalidate();
            s.frame_at(s.now + 1_000.0 / 120.0);
            s.shot(&format!("row-{n:04}"));
            n += 1;
        }
    };
    takes(&mut s, 24);
    let (from, to) = (site(&s, "Bread"), site(&s, "shop.example"));
    let ((x0, y), (x1, _)) = (s.middle(from), s.middle(to));
    for step in 0..=60 {
        let x = x0 + (x1 - x0) * step as f32 / 60.0;
        s.does(InputEvent::PointerMove { x, y, pointer: Pointer::default(), mods: PLAIN });
        takes(&mut s, 1);
    }
    takes(&mut s, 110);
    s.press_with(site(&s, "maps.example"), PointerButton::Secondary);
    takes(&mut s, 40);
    s.choose("Hide");
    takes(&mut s, 60);
    s.press("#note-undo");
    takes(&mut s, 60);
    s.press_with(site(&s, "news.example"), PointerButton::Primary);
    takes(&mut s, 60);
}
