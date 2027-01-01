//! The vault as a person sees it: a table of the sites, what is open beside it, and the ways that lead there.

use nova_desk::{SIGN_INS, Strip};
use nova_model::{Kind, ThingId};
use nova_pages::Secret;
use stencil_ui::{Key, Modifiers};

use super::tests::{PLAIN, came, forms_at_as, front, is_numbered};
use super::{did, signed, web};
use crate::tests::Screen;

const DAY: i64 = 24 * 3_600_000;

fn begins() -> Screen {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s
}

/// A door, who signs in there, and a password that nobody has.
fn keeps(s: &mut Screen, all: &[(&str, &str, &str)]) {
    let n = &mut s.window.nova;
    let keys = signed::logins(n);
    for (door, name, words) in all {
        keys.keep(door, name, Secret::new((*words).into())).unwrap();
    }
    signed::doors(n, &all.iter().map(|it| (it.0.to_owned(), it.1.to_owned())).collect::<Vec<_>>());
}

/// The person is signed in there, and was there so many days ago.
fn is_in(s: &mut Screen, site: &str, days: i64) {
    let (n, address) = (&mut s.window.nova, format!("https://{site}/home"));
    signed::came(n, &address, None, vec!["sid".into()]);
    web(n).known.came(&address, site, crate::nova::now() - days * DAY);
}

fn vault(s: &mut Screen) {
    s.press("#vault");
    s.run(400.0);
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".vault-row .vault-of")
}

/// All that stands in the window or is heard there.
fn all_words(s: &Screen) -> String {
    let doc = &s.window.ui;
    let said = ["title", "aria-label", "value", "placeholder"].map(|name| {
        let all = s.all(&format!("[{name}]"));
        all.iter().filter_map(|it| doc.attr(*it, name)?.text().map(String::from)).collect::<Vec<_>>().join("\n")
    });
    let typed: Vec<_> = s.all("input, textarea").iter().map(|it| doc.input_value(*it).to_owned()).collect();
    format!("{}\n{}\n{}", s.text(), said.join("\n"), typed.join("\n"))
}

#[test]
fn each_site_is_one_line_and_no_password_reaches_the_window() {
    let mut s = begins();
    keeps(
        &mut s,
        &[
            ("https://bread.example", "ada", "made-up-1"),
            ("https://www.bread.example", "bob", "made-up-2"),
            ("https://github.com", "ada@honey.example", "made-up-3"),
        ],
    );
    is_in(&mut s, "news.example", 1);
    is_in(&mut s, "bread.example", 0);
    vault(&mut s);
    // Where one was last stands first, and what was never used here at the end.
    assert_eq!(names(&s), ["bread.example", "news.example", "GitHub"]);
    let who = s.each(".vault-row .vault-who");
    assert_eq!(who, ["ada and 1 more", "", "ada@honey.example"], "one is signed in at the second without a password");
    assert_eq!(s.each(".vault-row .vault-last")[1..], ["Yesterday", ""]);
    // Only what is not "asks first" is said of agents.
    assert_eq!(s.each(".vault-row .vault-may"), ["", "", ""]);
    signed::let_agents(&mut s.window.nova, "bread.example", true);
    s.run(100.0);
    assert_eq!(s.each(".vault-row .vault-may"), ["Always", "", ""]);
    s.window.nova.act(|d| d.set(SIGN_INS, "never"));
    s.run(100.0);
    assert_eq!(s.each(".vault-row .vault-may"), ["Always", "Never", "Never"]);
    for row in ["bread.example", "github.com"] {
        s.press(&format!("[id='site-{row}'] .vault-opens"));
        s.run(400.0);
        let one = s.says(".vault-one");
        assert!(one.contains(row) && one.contains("ada"), "{one}");
        assert!(!all_words(&s).contains("made-up"), "a password is on the screen");
    }
    assert!(s.says(".vault-one").contains("github.com"), "its own address stands there, whatever it is called");
}

#[test]
fn what_led_to_the_websites_leads_to_the_vault() {
    let mut s = begins();
    is_in(&mut s, "shop.example", 0);
    s.press("#connections");
    s.run(300.0);
    assert!(s.all("#websites").is_empty(), "they stand in one place");
    let there = |s: &Screen| s.all(".vault-row").len() == 1;
    for words in ["websites", "passwords", "sign in"] {
        s.press("#settings");
        s.run(300.0);
        s.press("#settings-find");
        s.instead(words);
        s.run(100.0);
        let way = s.all(".settings-goes-there").into_iter().find(|it| s.window.ui.text_content(*it) == "Vault");
        let at = s.middle(way.unwrap_or_else(|| panic!("no way for {words}")));
        s.press_at(at.0, at.1, stencil_ui::PointerButton::Primary);
        s.run(400.0);
        assert!(there(&s), "{words}");
        s.press("#connections");
        s.run(300.0);
    }
    let found = s.window.nova.desk.can_do("websites");
    assert_eq!(found.iter().map(|it| &*it.name).find(|it| ["Vault", "Connections"].contains(it)), Some("Vault"));
}

#[test]
fn a_name_or_a_site_is_found_and_what_is_typed_there_is_looked_for_nowhere_else() {
    let mut s = begins();
    keeps(&mut s, &[("https://bread.example", "ada", "made-up-1"), ("https://github.com", "bob", "made-up-2")]);
    vault(&mut s);
    let finds = |s: &mut Screen, words: &str| {
        s.press("#vault-find");
        s.instead(words);
        s.run(100.0);
        names(s)
    };
    assert_eq!(finds(&mut s, "BRE"), ["bread.example"]);
    assert_eq!(finds(&mut s, "bob"), ["GitHub"]);
    assert_eq!(finds(&mut s, "github.com"), ["GitHub"]);
    // Enter opens what was found.
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
    assert!(s.says(".vault-one").contains("github.com"));
    let tabs = s.window.nova.desk.tabs().len();
    for words in ["ada lovelace", "ada@honey.example"] {
        assert!(finds(&mut s, words).is_empty());
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
        assert_eq!(s.window.nova.desk.tabs().len(), tabs, "the name of an account goes to no search engine");
    }
}

/// "The UX isn't that easy for adding new websites and pasting something in simply." One field: paste or type, Enter, there.
#[test]
fn a_site_that_is_not_there_yet_is_opened_from_the_same_field() {
    let mut s = begins();
    is_in(&mut s, "shop.example", 0);
    let goes = |s: &mut Screen, words: &str| {
        vault(s);
        s.press("#vault-find");
        s.instead(words);
        s.run(100.0);
        let says = s.says("#vault-goes");
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
        let thing = front(s).expect("its page is in front");
        let Kind::Page { url, .. } = &s.window.nova.desk.thing(thing).unwrap().kind else { panic!("no page") };
        (says, url.clone())
    };
    let is = |says: &str, url: &str| (says.to_owned(), url.to_owned());
    let whole = "https://shop.example/orders?page=2";
    assert_eq!(goes(&mut s, &format!(" {whole} ")), is("Open shop.example", whole));
    assert_eq!(goes(&mut s, "tea.example.com"), is("Open tea.example.com", "https://tea.example.com"));
    assert_eq!(goes(&mut s, "YouTube"), is("Open YouTube", "https://youtube.com/"));
    assert_eq!(goes(&mut s, "hugging face"), is("Open Hugging Face", "https://huggingface.co/"));
    assert_eq!(goes(&mut s, "box"), is("Open Box", "https://box.com/"));
    vault(&mut s);
    assert_eq!(s.typed("#vault-find"), "", "ready for the next one");
}

#[test]
fn sign_in_stands_beside_as_whom_and_goes_in_as_that_one() {
    let mut s = begins();
    keeps(&mut s, &[("https://shop.example", "bob", "made-up-1"), ("https://shop.example", "ada", "made-up-2")]);
    vault(&mut s);
    s.press("[id='site-shop.example'] .vault-opens");
    s.run(400.0);
    assert_eq!(s.each(".vault-as"), ["adaSign in", "bobSign in"]);
    assert_eq!(s.all(".vault-one .act.main").len(), 1, "one of them is the white one");
    s.press(".vault-one [aria-label='Sign in to shop.example as bob']");
    s.run(300.0);
    let thing: ThingId = front(&s).expect("its page");
    is_numbered(&mut s, thing);
    came(&mut s, "Sign in");
    forms_at_as(&mut s, "https://shop.example", &["ada", "bob"]);
    assert_eq!(did(&s.window.nova).last().unwrap(), &(thing, "fill bob".to_owned()));
}

#[test]
fn a_thousand_sites_stand_there_at_once() {
    let mut s = begins();
    let all: Vec<_> = (0..1000).map(|n| (format!("https://site{n}.example"), format!("me{n}"))).collect();
    let all: Vec<_> = all.iter().map(|(door, name)| (&**door, &**name, "made-up")).collect();
    keeps(&mut s, &all);
    vault(&mut s);
    assert!((8..80).contains(&names(&s).len()), "{}", names(&s).len());
    // Their names come from the key store bit by bit, and none of them is left out.
    s.press("#vault-find");
    s.types("me777");
    s.until("all names", |s| names(s) == ["site777.example"]);
    assert_eq!(s.each(".vault-row .vault-who"), ["me777"]);
}

/// In a narrow pane what is open takes the place of the table, and one comes back to it.
#[test]
fn in_a_narrow_pane_one_that_is_open_takes_the_place_of_the_table() {
    let mut s = begins();
    is_in(&mut s, "shop.example", 0);
    vault(&mut s);
    for (wide, both) in [(1440.0, true), (860.0, false)] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        s.press("[id='site-shop.example'] .vault-opens");
        s.run(400.0);
        let table = s.one(".vault-table");
        assert_eq!(s.rect(table)[2] > 0.0, both, "at {wide}");
        s.press(if both { ".vault-one .vault-closes" } else { ".vault-one .vault-back" });
        s.run(400.0);
        assert!(s.all(".vault-one").is_empty() && s.rect(table)[2] > 0.0);
    }
}

#[test]
fn the_vault_is_gone_through_by_key() {
    let mut s = begins();
    for (n, site) in ["bank.example", "mail.example", "news.example"].into_iter().enumerate() {
        is_in(&mut s, site, n as i64);
    }
    vault(&mut s);
    s.press("#vault-find");
    let on = |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it)).unwrap_or_default();
    s.key(Key::Down, PLAIN);
    s.run(50.0);
    assert!(on(&s).starts_with("bank.example"), "{}", on(&s));
    s.key(Key::Down, PLAIN);
    s.run(50.0);
    assert!(on(&s).starts_with("mail.example"), "{}", on(&s));
    s.key(Key::Enter, PLAIN);
    s.run(400.0);
    assert!(s.says(".vault-one").contains("mail.example"));
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(s.all(".vault-one").is_empty() && on(&s).starts_with("mail.example"));
}

/// Where nothing is filled in is set here, and no longer between the sites.
#[test]
fn where_nothing_is_filled_in_is_behind_the_three_dots() {
    let mut s = begins();
    is_in(&mut s, "shop.example", 0);
    vault(&mut s);
    assert!(s.all("#fills-on").is_empty());
    s.press("#vault-all");
    s.choose("Where to fill in");
    s.run(400.0);
    assert_eq!(s.all(".vault-one #fills-on").len(), 1);
    // What is open of a site takes its place, and the other way round.
    s.press("[id='site-shop.example'] .vault-opens");
    s.run(400.0);
    assert!(s.all("#fills-on").is_empty() && s.all(".vault-one").len() == 1);
}

/// Nothing is there yet: one sentence, and the press that brings something in.
#[test]
fn an_empty_vault_says_how_something_comes_in() {
    let mut s = begins();
    vault(&mut s);
    assert!(s.all(".vault-row").is_empty() && s.says(".vault").contains("Nothing is in here yet"));
    s.press("#bring-over");
    s.run(400.0);
    assert!(!s.all("#set-file").is_empty());
}

/// It is a page as Usage is: looked at from an empty tab, which is there again when it is closed, and there once.
#[test]
fn the_vault_is_a_page_of_its_own() {
    let mut s = begins();
    s.window.nova.act(|d| _ = d.new_tab(Strip::Agent));
    s.run(100.0);
    let before = s.window.nova.desk.tabs().len();
    vault(&mut s);
    vault(&mut s);
    assert_eq!(s.window.nova.desk.tabs().len(), before + 1);
    assert_eq!(s.says(".tab.on"), "Vault");
    s.key(Key::Char('w'), Modifiers { primary: true, ..PLAIN });
    s.run(300.0);
    assert_eq!(s.window.nova.desk.tabs().len(), before);
}

/// A made-up sign, as a site has one: one of four plain shapes in its colour.
fn sign(at: usize) -> Vec<u8> {
    const INKS: [[u8; 3]; 5] = [[64, 196, 190], [240, 150, 70], [90, 170, 110], [230, 90, 80], [130, 140, 240]];
    let [r, g, b] = INKS[at % INKS.len()];
    let dots: Vec<_> = (0..64 * 64_i32)
        .map(|n| {
            let (x, y) = (n % 64 - 32, n / 64 - 32);
            let far = x * x + y * y;
            let inside = match at % 4 {
                0 => far < 900 && (y - x / 3).abs() > 4,
                1 => x.abs() < 28 && y.abs() < 28 && (x + y).abs() > 6,
                2 => (170..900).contains(&far),
                _ => x.abs() + y.abs() < 30,
            };
            stencil_ui::color::Rgba8([r, g, b, if inside { 255 } else { 0 }])
        })
        .collect();
    let mut png = vec![];
    stencil_image::encode_png(64, 64, &dots, &mut png).unwrap();
    png
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: the table, one that is open, and beside a session, wide and narrow.
#[test]
#[ignore = "it makes pictures"]
fn pictures_of_the_vault() {
    let mut s = begins();
    vault(&mut s);
    s.over_nothing();
    s.shots("vault-empty", &[(1440.0, 900.0), (860.0, 900.0)], 600.0);
    let (orders, mina) = ("orders@honeyjar.example", "mina@honeyjar.example");
    keeps(
        &mut s,
        &[
            ("https://github.com", mina, "made-up"),
            ("https://github.com", orders, "made-up"),
            ("https://tidepool.example", orders, "made-up"),
            ("https://login.cedarbank.example", "honeyjar-shop", "made-up"),
            ("https://fernmail.example", mina, "made-up"),
            ("https://maplepost.example", orders, "made-up"),
            ("https://notion.so", mina, "made-up"),
            (
                "https://a-very-long-name-of-a-site-about-boats.example",
                "a-very-long-name-of-somebody@honeyjar.example",
                "made-up",
            ),
            ("https://kestrel.example", mina, "made-up"),
            ("https://birch.example", mina, "made-up"),
        ],
    );
    let used = [
        ("github.com", 0),
        ("tidepool.example", 0),
        ("cedarbank.example", 1),
        ("fernmail.example", 1),
        ("saffron.example", 3),
        ("maplepost.example", 4),
        ("notion.so", 9),
        ("a-very-long-name-of-a-site-about-boats.example", 20),
    ];
    used.into_iter().for_each(|(site, days)| is_in(&mut s, site, days));
    let n = &mut s.window.nova;
    for (at, (site, _)) in used.into_iter().enumerate() {
        web(n).known.has_icon(&format!("https://{site}/home"), &sign(at));
    }
    for (site, may) in [("tidepool.example", true), ("cedarbank.example", false), ("maplepost.example", true)] {
        signed::let_agents(n, site, may);
    }
    web(n).signed.all.iter_mut().filter(|it| it.site == "fernmail.example").for_each(|it| it.signed = false);
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    for look in ["ultra", "night", "dusk", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        vault(&mut s);
        s.over_nothing();
        s.shots(&format!("vault-{look}"), &sizes, 600.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        for (site, name) in [("github.com", "open"), ("fernmail.example", "open-out")] {
            s.press(&format!("[id='site-{site}'] .vault-opens"));
            s.over_nothing();
            s.shots(&format!("vault-{name}-{look}"), &sizes, 600.0);
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.run(300.0);
        }
        s.press(".vault-closes");
        s.press("#vault-find");
        s.instead("youtube");
        s.shots(&format!("vault-goes-{look}"), &[(1440.0, 900.0), (480.0, 900.0)], 600.0);
        s.key(Key::Escape, PLAIN);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
    }
}
