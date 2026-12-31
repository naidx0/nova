//! A service that asks for the person's Allow, in Nova's own browser. The service is a made-up one on this computer with the
//! real engine behind the window, and the pages are numbers: what a browser would do there is `allow` and `deny`.

use nova_desk::{Over, View};
use nova_model::servers::Login;
use nova_model::{PageAsk, PageWant, ServerId, ThingId};
use nova_pages::{Holder, News, PageId};
use stencil_ui::{Key, Modifiers};

use super::seen;
use crate::control::orchard::{Orchard, allow, deny};
use crate::tests::Screen;

const FIRST: PageId = PageId(101);
const CTRL: Modifiers = Modifiers { primary: true, secondary: false, alt: false, shift: false, alt_right: false };

/// Nova can show pages here.
fn shows(s: &mut Screen) {
    super::web(&mut s.window.nova).allows.pretends = Some(100);
}

fn front(s: &Screen) -> Option<ServerId> {
    super::allow::front(&s.window.nova)
}

fn says(s: &mut Screen, id: PageId, news: News) {
    super::hear(&mut s.window.nova, id, news);
    s.run(48.0);
}

/// One pastes its link in Connections, and is on its page.
fn connects(s: &mut Screen, site: &Orchard) -> (ServerId, String) {
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    shows(s);
    s.press("#settings");
    s.press("#connections");
    s.press("#connect");
    s.types(&site.link());
    s.key(Key::Enter, Modifiers::default());
    s.until("its page", |s| front(s).is_some());
    s.run(300.0);
    let id = front(s).unwrap();
    (id, visit(s, id))
}

fn visit(s: &Screen, id: ServerId) -> String {
    super::allow::visit_of(&s.window.nova, id)
}

/// `127.0.0.1` with its door, and nothing behind that.
fn whose(visit: &str) -> &str {
    visit.strip_prefix("http://").unwrap().split('/').next().unwrap()
}

fn row(id: ServerId) -> String {
    format!("#server-{id}")
}

fn login(s: &Screen, id: ServerId) -> Option<Login> {
    s.window.nova.desk.server(id).unwrap().login
}

fn waits(s: &mut Screen, id: ServerId) {
    s.until("it waits", |s| login(s, id) == Some(Login::Waiting) && !s.window.nova.desk.server(id).unwrap().loading);
}

#[test]
fn a_service_asks_for_my_allow_in_a_tab_of_nova_and_then_i_am_back_where_i_pressed() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    assert!(s.window.nova.went.is_empty(), "no other browser opens");
    assert_eq!(s.window.nova.desk.over(), Over::Nothing, "it is in front");
    assert_eq!(s.says("#allow-other"), "Use your other browser");
    for at in [".tab.on .mark svg", ".opened.on .mark svg"] {
        let sign = stencil_icons::IconHandle { root: s.one(at) };
        assert_eq!(sign.current(&s.window.ui), Some(crate::start::Icon::Globe.any()), "{at}");
    }
    assert_eq!(s.says(".allow-site b"), whose(&visit), "whose page it is, and no more of its address");
    waits(&mut s, id);
    allow(&visit);
    s.until("it is over", |s| front(s).is_none());
    assert!(!s.window.nova.desk.has_tab(View::Allow(id)));
    assert_eq!(seen(&s.window.nova).closed, [FIRST]);
    s.until("its tick", |s| s.says(&row(id)).contains("Connected"));
    s.opens(&row(id));
    assert!(s.told(&row(id)).contains("1 tool for every agent"), "{}", s.told(&row(id)));
}

/// While I look at something else it waits in its tab, and its end takes me nowhere.
#[test]
fn who_went_on_to_something_else_stays_there_when_the_sign_in_is_done() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    s.key(Key::Char('t'), CTRL);
    let there = s.window.nova.desk.front();
    waits(&mut s, id);
    allow(&visit);
    s.until("its tab goes", |s| !s.window.nova.desk.has_tab(View::Allow(id)));
    assert_eq!((s.window.nova.desk.front(), s.window.nova.desk.over()), (there, Over::Nothing));
}

#[test]
fn closing_its_tab_ends_the_sign_in_at_once_and_the_row_says_so() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, _) = connects(&mut s, &site);
    waits(&mut s, id);
    s.key(Key::Char('w'), CTRL);
    s.run(100.0);
    assert_eq!(seen(&s.window.nova).closed, [FIRST]);
    s.until("nobody waits", |s| login(s, id) == Some(Login::Needed));
    s.key(Key::Char('t'), Modifiers { shift: true, ..CTRL });
    s.run(100.0);
    assert!(!s.window.nova.desk.has_tab(View::Allow(id)), "it does not come back without its sign-in");
    s.press("#settings");
    s.press("#connections");
    s.run(300.0);
    assert!(s.says(&row(id)).contains("You closed its page"), "{}", s.says(&row(id)));
    let does = format!("{} [data-does=\"does\"]", row(id));
    assert_eq!(s.says(&does), "Sign in");
    s.press(&does);
    s.until("its page again", |s| front(s) == Some(id));
    let visit = visit(&s, id);
    waits(&mut s, id);
    deny(&visit);
    s.until("it is over", |s| front(s).is_none());
    s.until("why not", |s| s.says(&row(id)).contains("You did not allow Nova to connect."));
}

/// The Allow is given, and one closes the tab while it still says that it signs in.
#[test]
fn an_allow_that_was_given_counts_though_its_tab_is_closed() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    waits(&mut s, id);
    let back = visit.split(['?', '&']).find_map(|it| it.strip_prefix("redirect_uri=")).unwrap();
    says(&mut s, FIRST, News::Address(back.replace("%3A", ":").replace("%2F", "/") + "?code=pear"));
    s.key(Key::Char('w'), CTRL);
    s.run(100.0);
    assert!(!s.window.nova.desk.has_tab(View::Allow(id)));
    assert_eq!(login(&s, id), Some(Login::Waiting), "nobody took it back");
    allow(&visit);
    s.until("it is signed in", |s| login(s, id) == Some(Login::Saved));
}

/// Cancel in the row, from wherever, takes the page away as well.
#[test]
fn cancel_in_its_row_closes_its_page() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, _) = connects(&mut s, &site);
    waits(&mut s, id);
    s.press("#settings");
    s.press("#connections");
    s.until("what is next", |s| s.says(&row(id)).contains("Press Allow in its tab"));
    s.press(&format!("{} [data-does=\"does\"]", row(id)));
    s.until("its tab goes", |s| !s.window.nova.desk.has_tab(View::Allow(id)));
    s.run(100.0);
    assert!(s.says(&row(id)).contains("Not signed in"), "nobody closed a page: {}", s.says(&row(id)));
}

#[test]
fn the_same_sign_in_goes_on_in_my_other_browser() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    waits(&mut s, id);
    s.press("#allow-other");
    s.run(300.0);
    assert_eq!(s.window.nova.went, [visit.clone()], "the very same address");
    assert!(!s.window.nova.desk.has_tab(View::Allow(id)));
    assert_eq!(login(&s, id), Some(Login::Waiting), "it was not ended");
    assert!(s.says(&row(id)).contains("Press Allow in your browser"), "{}", s.says(&row(id)));
    allow(&visit);
    s.until("it is there", |s| s.says(&row(id)).contains("Connected"));
    s.opens(&row(id));
    assert!(s.told(&row(id)).contains("1 tool for every agent"), "{}", s.told(&row(id)));
    assert_eq!(s.window.nova.went.len(), 1);
}

/// Of Google and others: a window of theirs in which one chooses who one is.
#[test]
fn what_its_page_opens_stays_in_its_tab_and_goes_with_it() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    let tabs = s.window.nova.desk.tabs().len();
    let opened = |n: u32| News::Opened {
        page: PageId(n),
        address: "https://who.example/choose?state=apple".into(),
        behind: false,
    };
    says(&mut s, FIRST, opened(7));
    assert_eq!((s.says(".allow-site b"), s.window.nova.desk.tabs().len()), ("who.example".into(), tabs));
    // It opens one of its own, and that closes itself.
    says(&mut s, PageId(7), opened(8));
    says(&mut s, PageId(8), News::WantsClose);
    assert_eq!(seen(&s.window.nova).closed, [PageId(8)]);
    assert!(front(&s) == Some(id) && s.says(".allow-site b") == "who.example");
    s.press(".page-line-top [aria-label=\"Back\"]");
    assert_eq!(seen(&s.window.nova).closed, [PageId(8), PageId(7)]);
    assert_eq!(s.says(".allow-site b"), whose(&visit));
    says(&mut s, FIRST, opened(9));
    waits(&mut s, id);
    allow(&visit);
    s.until("all of it goes", |s| front(s).is_none());
    assert_eq!(seen(&s.window.nova).closed[2..], [FIRST, PageId(9)]);
}

/// Every file below this folder that has these words in it.
fn holds(folder: &std::path::Path, words: &str) -> Vec<std::path::PathBuf> {
    let mut found = vec![];
    for it in std::fs::read_dir(folder).unwrap().flatten().map(|it| it.path()) {
        if it.is_dir() {
            found.extend(holds(&it, words));
        } else if std::fs::read(&it).is_ok_and(|all| all.windows(words.len()).any(|part| part == words.as_bytes())) {
            found.push(it);
        }
    }
    found
}

/// Its address lets whoever has it finish the sign-in. It stands in no file, no history, no list and no word of the window,
/// and after a restart there is no such tab.
#[test]
fn the_address_of_a_sign_in_is_written_down_nowhere() {
    let site = Orchard::open();
    let mut s = Screen::new();
    // The specimen: what looks for it finds it.
    std::fs::write(s.folder().join("planted"), "a pear&state=planted").unwrap();
    assert_eq!(holds(s.folder(), "state=planted").len(), 1);
    let (id, visit) = connects(&mut s, &site);
    let secret = |name: &str| {
        let its = visit.split(['?', '&']).find_map(|it| it.strip_prefix(&format!("{name}="))).unwrap();
        its.to_owned()
    };
    let all = [secret("state"), secret("code_challenge")];
    says(&mut s, FIRST, News::Address(visit.clone()));
    says(&mut s, FIRST, News::Title("Allow Nova".into()));
    says(&mut s, FIRST, News::Took(Box::new(super::took::tests::load(14_800, 900, 11_200, 0.2))));
    assert!(seen(&s.window.nova).loads.is_empty(), "nor how long it took");
    says(&mut s, FIRST, News::Loaded { ok: true });
    says(&mut s, FIRST, News::Signed { address: visit.clone(), door: None, marks: vec!["pear".into()] });
    s.run(3000.0);
    let nova = &s.window.nova;
    assert!(super::visited(nova, "127.0.0.1", 9).is_empty() && super::visited(nova, "allow", 9).is_empty());
    assert!(super::open(nova).is_empty() && seen(nova).open.is_empty(), "it is none of the open pages");
    assert!(seen(nova).signed.all.is_empty());
    s.key(Key::Char('k'), CTRL);
    s.types("allow");
    s.run(300.0);
    for word in &all {
        assert!(!s.text().contains(word));
        let titles = s.all("[title], [aria-label]").into_iter().flat_map(|it| {
            ["title", "aria-label"].map(|name| s.window.ui.attr(it, name).and_then(|it| Some(it.text()?.into_owned())))
        });
        assert!(titles.flatten().all(|it| !it.contains(word.as_str())));
    }
    s.key(Key::Escape, Modifiers::default());
    s.run(3000.0);
    let s = s.again();
    assert!(!s.window.nova.desk.has_tab(View::Allow(id)));
    for word in &all {
        assert_eq!(holds(s.folder(), word), Vec::<std::path::PathBuf>::new());
    }
}

/// No agent sees it, reads it, presses in it or gets it lent, whatever it asks for and whatever the page says of itself. Also
/// not where I let every agent use my sign-ins everywhere, and am signed in at that very service.
#[test]
fn no_agent_has_any_part_in_the_page_of_a_sign_in() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (id, visit) = connects(&mut s, &site);
    super::signed::came(&mut s.window.nova, &visit, None, vec!["pear".into()]);
    assert!(s.window.nova.act(|d| d.set(nova_desk::SIGN_INS, "everywhere")));
    s.run(100.0);
    assert!(super::signed::open_to(&s.window.nova).iter().all(|it| it.1 == nova_pages::Agents::May));
    let by = s.window.nova.desk.nova().unwrap();
    // It has only the id of the service, and that names no page.
    for want in [PageWant::Look, PageWant::Run { program: "press()".into(), folder: "/".into() }] {
        let ask = PageAsk {
            id: uuid::Uuid::from_u128(5),
            page: ThingId(id.0),
            by,
            limit: 100,
            want,
            given: vec!["127.0.0.1".into()],
            person: true,
        };
        super::asked(&mut s.window.nova, ask);
        assert!(seen(&s.window.nova).asked.is_empty());
    }
    says(&mut s, FIRST, News::Held(Holder::Agent(by.0)));
    says(&mut s, FIRST, News::Gives(nova_pages::Given::Page));
    says(&mut s, FIRST, News::Before { jpeg: String::new(), size: [1.0, 1.0] });
    let nova = &s.window.nova;
    assert!(super::page_of(nova, by).is_none() && seen(nova).alive.is_empty());
    assert!(nova.desk.paper(by).files.is_empty());
    assert_eq!(front(&s), Some(id), "a gift of it opens no talk");
    assert!(s.all(".page-hand, .page-agent, [aria-label=\"More\"]").is_empty(), "there is nothing to give it with");
}

/// The keyboard is the page's while it is in front, and what waits for a yes of a site gets none.
#[test]
fn one_types_in_its_page_and_it_asks_in_its_own_place() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let (_, visit) = connects(&mut s, &site);
    s.run(100.0);
    assert_eq!(seen(&s.window.nova).allows.keyboard, Some(FIRST));
    says(&mut s, FIRST, News::Failed("The page could not be loaded: there is no network.".into()));
    s.run(100.0);
    assert_eq!(seen(&s.window.nova).allows.keyboard, None);
    assert_eq!(s.says(".page-trouble p"), "The page could not be loaded: there is no network.");
    assert_eq!(s.all("#allow-other").len(), 1);
    s.press("#allow-again");
    s.run(100.0);
    assert!(s.all(".page-trouble").is_empty() && seen(&s.window.nova).allows.keyboard == Some(FIRST));
    s.key(Key::Char('t'), CTRL);
    s.run(100.0);
    assert_eq!(seen(&s.window.nova).allows.keyboard, None);
    s.key(Key::Char('w'), CTRL);
    s.run(100.0);
    // The service sends one back, and Nova does the rest.
    let back = visit.split(['?', '&']).find_map(|it| it.strip_prefix("redirect_uri=")).unwrap();
    says(&mut s, FIRST, News::Address(back.replace("%3A", ":").replace("%2F", "/") + "?code=pear"));
    assert_eq!(s.says(".page-trouble"), "Signing you in");
    assert!(s.all("#allow-other").is_empty() && s.says(".allow-site b") == whose(&visit));
}

/// The Allow page with its way out, the row while it waits, and after closing: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_sign_in() {
    const WIDE: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (480.0, 900.0)];
    for look in ["night", "ultra"] {
        let site = Orchard::open();
        let mut s = Screen::new();
        s.window.nova.act(|d| _ = d.set("frame", look));
        let (id, visit) = connects(&mut s, &site);
        waits(&mut s, id);
        s.shots(&format!("allow-loads-{look}"), &WIDE, 400.0);
        let back = visit.split(['?', '&']).find_map(|it| it.strip_prefix("redirect_uri=")).unwrap();
        let back = back.replace("%3A", ":").replace("%2F", "/");
        says(&mut s, FIRST, News::Address("https://linear.app/oauth/authorize?state=1".into()));
        says(&mut s, FIRST, News::Loaded { ok: true });
        // The page itself is drawn by the system: a plain sheet stands for it.
        let place = s.one(".page-lies");
        s.window.ui.set_style(place, "background: #f4f4f5");
        s.shots(&format!("allow-page-{look}"), &WIDE, 400.0);
        says(&mut s, FIRST, News::Failed("The page could not be loaded: there is no network.".into()));
        s.shots(&format!("allow-trouble-{look}"), &WIDE, 400.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.press("#allow-again");
        says(&mut s, FIRST, News::Address(format!("{back}?code=1")));
        s.shots(&format!("allow-done-{look}"), &WIDE, 400.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        s.press("#settings");
        s.press("#connections");
        s.shots(&format!("row-waits-{look}"), &WIDE, 400.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        s.window.nova.act(|d| d.opens_allow(id));
        s.key(Key::Char('w'), CTRL);
        s.until("nobody waits", |s| login(s, id) == Some(Login::Needed));
        s.press("#settings");
        s.press("#connections");
        s.shots(&format!("row-closed-{look}"), &WIDE, 400.0);
    }
}

/// Slack takes the name of this computer and not its number.
#[test]
fn the_way_back_may_have_the_name_of_this_computer() {
    for back in ["http%3A%2F%2Flocalhost%3A47823%2F", "http%3A%2F%2F127.0.0.1%3A47823%2F"] {
        let way = super::allow::way_back(&format!("https://slack.com/oauth/v2/authorize?redirect_uri={back}&state=1"));
        assert!(way.is_some_and(|it| it.ends_with(":47823/")), "{back}");
    }
    let far = "https://slack.com/oauth/v2/authorize?redirect_uri=http%3A%2F%2Flocalhost.example%3A47823%2F";
    assert_eq!(super::allow::way_back(far), None);
}
