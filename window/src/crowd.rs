//! A day with a hundred projects, thirteen agents at once and three hundred sessions on three computers.
//! `NOVA_PICTURES=<folder>`, run with `--ignored`: it lives an hour in it and counts the presses.

use std::fmt::Write;
use std::path::PathBuf;
use std::time::Instant;

use nova_model::{Down, Host, HostId, Kind, Mark, Ms, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const NONE: Modifiers = Modifiers { primary: false, secondary: false, shift: false, alt: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };
const HOUR: Ms = 60 * 60 * 1000;

const PLACES: [&str; 10] =
    ["Harbour", "Orchard", "Bakery", "Lantern", "Quarry", "Meadow", "Ferry", "Copper", "Willow", "Granite"];
const THINGS: [&str; 10] =
    ["till", "website", "invoices", "stock", "bookings", "labels", "archive", "newsletter", "payroll", "maps"];
const DOES: [&str; 8] = ["Fix", "Rewrite", "Check", "Speed up", "Move", "Explain", "Test", "Clean up"];
const WHAT: [&str; 9] = [
    "the address on the last page",
    "the totals when a price changes",
    "how a late payment is written down",
    "the login",
    "the pictures that come too late",
    "what happens at midnight",
    "the export for the tax office",
    "the long list of customers who never answered the second letter",
    "the search",
];

/// The thirteen: their project, their name, and what each is told.
const AGENTS: [(&str, &str, &str); 13] = [
    (
        "Harbour office",
        "Fix the till that rounds down",
        "say I look at the till.\nran npm test => 3 failed\nedit till.ts export const cent = 1\nrun npm test -- till\nwait",
    ),
    ("Harbour offices", "Fix the till that rounds up", "say I look at the other till.\nrun npm run build\nwait"),
    ("Orchard maps", "Draw the new map of the orchard", "read a.txt, b.txt\nthink Where the paths cross\nwait"),
    ("請求書", "請求書の合計を直す", "say 見ています。\nrun make check\nwait"),
    (
        "Lantern website",
        "Rewrite the whole start page so that somebody who was never here finds the opening hours at once",
        "say I begin with the head.\nstream 600",
    ),
    ("Granite payroll", "Check the payroll of November", "run python3 check.py --month 11\nwait"),
    ("Ferry bookings", "Speed up the list of bookings", "plan Measure, Mend, Measure again\nrun npm run bench\nwait"),
    ("Bakery stock", "Count the flour", "choose Which flour counts? Only the open bags, All of it"),
    ("Copper labels", "Print the labels again", "ask rm -r old-labels"),
    (
        "Willow archive",
        "Sort the archive by year",
        "choose By which year? When it was written, When it came in, Neither",
    ),
    (
        "Meadow newsletter",
        "Send the newsletter as a draft",
        "ran npm run send => 401\nfail The key for the mail was refused",
    ),
    ("Quarry invoices", "Rebuild the invoices", "say I begin.\ndie"),
    ("Orchard invoices", "Total the invoices of the orchard", "say I begin.\nlimit 95"),
];

/// Rows of a computer that is not there: enough to stand in the list.
pub fn elsewhere(
    d: &mut nova_desk::Desk,
    link: &str,
    name: &str,
    laptop: bool,
    projects: std::ops::Range<usize>,
    sessions: usize,
    now: Ms,
) {
    let made = |n: usize| now - 90 * 24 * HOUR + n as Ms * HOUR;
    let spaces: Vec<_> = projects
        .map(|n| {
            let mut it = Workspace::new(
                WorkspaceId::new(),
                format!("{} {}", PLACES[n / 10], THINGS[n % 10]),
                Some(format!("/work/{n}")),
                made(n),
            );
            it.rev = 1;
            it
        })
        .collect();
    let mut rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).collect();
    for n in 0..sessions {
        // Most of them are old, a few of today.
        let ago = if n < 8 { n as Ms * HOUR / 2 } else { (n * n) as Ms * HOUR / 12 };
        let space = spaces[(n * 7) % spaces.len()].id;
        let mut it = Thing::new(
            ThingId::new(),
            space,
            Kind::Thread { pick: None },
            format!("{} {}", DOES[n % 8], WHAT[(n * 5 + n / 8) % 9]),
            now - ago,
        );
        it.rev = 1;
        it.line = format!("{} is done, and the tests pass", WHAT[n % 9]);
        it.mark = if n < 14 { Mark::Fresh } else { Mark::Seen };
        it.settled = n % 3 == 2 && n >= 14;
        rows.push(Row::Thing(it));
    }
    d.link(link);
    d.hear(
        link,
        Down::Welcome {
            protocol: PROTOCOL,
            host: Host {
                id: HostId::new(),
                name: name.into(),
                system: if laptop { "windows" } else { "macos" }.into(),
                laptop,
                made: None,
                version: "1".into(),
            },
            start: StartId::new(),
            nova: ThingId::new(),
        },
    );
    d.hear(link, Down::Rows { rev: 1, rows, anew: true });
}

/// Says it in a new session of that project.
pub fn begin(s: &mut Screen, project: &str, name: Option<&str>, words: &str) -> ThingId {
    let folder = s.folder().join("work").join(project.replace(' ', "-"));
    std::fs::create_dir_all(&folder).unwrap();
    s.window.nova.act_then_type(|d| d.new_tab(nova_desk::Strip::Agent));
    let it = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        // The other computers have some of the same name, and no engine.
        let id = d
            .projects()
            .iter()
            .find(|it| it.folder.is_some_and(|it| folder.ends_with(it.trim_start_matches('/'))))
            .map(|it| it.id);
        let id = id.unwrap_or_else(|| d.make_project(0, project, Some(folder.to_string_lossy().into_owned())));
        d.choose_project(it, id);
        d.typed(it, words);
        d.send(it, None);
        if let Some(name) = name {
            d.rename(it, name);
        }
        let tab = d.tab().unwrap().id;
        d.close_tab(tab);
    });
    s.run(50.0);
    it
}

pub fn day() -> Screen {
    let mut s = Screen::new();
    s.asks_first();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    s.window.nova.act(|d| {
        elsewhere(d, "studio", "Studio", false, 0..60, 150, now);
        elsewhere(d, "laptop", "Travel laptop", true, 60..88, 113, now);
    });
    for n in 0..24 {
        begin(
            &mut s,
            ["Harbour office", "Bakery stock", "Orchard maps"][n % 3],
            Some(&format!("{} {}", DOES[(n + 3) % 8], WHAT[(n * 4) % 9])),
            "say It is done, and the tests pass.",
        );
    }
    s.until("they are done", |s| s.window.nova.desk.running().is_empty());
    for (project, name, words) in AGENTS {
        begin(&mut s, project, Some(name), words);
    }
    s.until("three ask", |s| s.window.nova.desk.needs().len() >= 3);
    s.live(1500.0, |_, _| ());
    s
}

/// Three that work, one with a name as long as the row.
fn some() -> Screen {
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    s.window.nova.act(|d| elsewhere(d, "studio", "Studio", false, 0..60, 40, now));
    for (project, name, words) in [AGENTS[0], AGENTS[4], AGENTS[5]] {
        begin(&mut s, project, Some(name), words);
    }
    s.until("they work", |s| s.window.nova.desk.all_at_work().len() == 3);
    s
}

/// The name gives way, and one does not hear of the computer one sits at.
#[test]
fn what_each_of_them_does_is_seen_beside_the_longest_name_and_without_my_own_computer() {
    let mut s = some();
    s.press("#control");
    s.sifts(&["In progress"]);
    // Between two steps it says "At work". So one waits for the last thing that each of them does, which goes on.
    let last = |it: &String| ["Running ", "Writing"].iter().any(|does| it.starts_with(does));
    s.until("what they do", |s| {
        let all = s.each(".right-now .entry-about");
        all.len() == 3 && all.iter().all(last)
    });
    s.run(300.0);
    for row in s.all(".right-now .entry-about") {
        let ([x, _, w, _], says) = (s.rect(row), s.window.ui.text_content(row));
        let end = s.all(".right-now .now-since").first().copied().map(|it| s.rect(it)[0]).unwrap();
        let whole = s.window.ui.scroll_size(row).w <= w + 0.5;
        assert!((w > 90.0 || whole) && x + 90.0 < end, "{says}: {w} wide");
        assert!(!says.contains(", on "), "{says}");
    }
}

/// Whoever types the name of a project finds what is in it, and can begin there.
#[test]
fn find_leads_into_a_project_that_nobody_opened_for_long() {
    let mut s = some();
    s.key(Key::Char('k'), CTRL);
    s.types("granite payroll");
    s.until("what is in it", |s| s.each(".hit .name").contains(&"Check the payroll of November".to_owned()));
    assert!(s.each(".hit .name").contains(&"New session in Granite payroll".to_owned()), "{:?}", s.each(".hit .name"));
    assert!(s.each(".hit .more").contains(&"Granite payroll".to_owned()), "{:?}", s.each(".hit .more"));
    // One without any session on a computer that is there.
    s.takes_all();
    s.types("lantern website");
    s.run(300.0);
    let begins = s
        .all(".hit")
        .into_iter()
        .find(|it| s.window.ui.text_content(*it).contains("New session in Lantern website"))
        .expect("it can begin");
    s.press_with(begins, stencil_ui::PointerButton::Primary);
    s.run(300.0);
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).project, Some("Lantern website"));
    assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Nothing);
}

/// Down and E, as in a mailbox. Those put away one after the other are one line, and Z has that line back.
#[test]
fn what_is_done_is_settled_with_one_key_each() {
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    for n in 0..4 {
        begin(&mut s, "Bakery stock", Some(&format!("Bread {n}")), "say Baked.");
    }
    s.until("they are done", |s| s.window.nova.desk.done_lately().len() == 4);
    s.key(Key::Char('0'), CTRL);
    s.run(300.0);
    s.sifts(&["Done"]);
    s.key(Key::Down, NONE);
    s.key(Key::Char('e'), NONE);
    s.key(Key::Char('e'), NONE);
    s.run(300.0);
    let settled = |s: &Screen| s.window.nova.desk.settled().len();
    assert_eq!(settled(&s), 2);
    s.key(Key::Char('z'), NONE);
    s.run(300.0);
    assert_eq!(settled(&s), 0);
}

/// What ended while nobody was there stands on top and apart from what one has seen.
#[test]
fn after_lunch_the_inbox_says_what_ended_meanwhile() {
    // It is noon here. In the last half hour of a day all of it would be of the day before.
    const HOUR: i64 = 3_600_000;
    crate::control::AHEAD.set(Some(12 * HOUR - crate::nova::now().rem_euclid(24 * HOUR)));
    let mut s = Screen::new();
    s.until("agents", |s| s.all(".agents-come").is_empty());
    begin(&mut s, "Bakery stock", Some("Before lunch"), "say Baked.");
    s.until("it is done", |s| s.window.nova.desk.done_lately().len() == 1);
    // Half an hour later one is back, and this one ended ten minutes ago.
    let ended = s.window.nova.desk.now() + 20 * 60_000;
    s.window.nova.act(|d| {
        d.focus(false);
        d.time(ended);
        elsewhere(d, "studio", "Studio", false, 0..60, 1, ended);
        d.time(ended + 10 * 60_000);
        d.focus(true);
    });
    s.press("#control");
    s.sifts(&["Done"]);
    s.run(300.0);
    let heads = s.each(".right-now .head, .right-now h3");
    assert_eq!(heads, ["While you were away", "Earlier today"], "{}", s.says(".centre"));
}

/// The limit of a plan is no error: grey, with the time when it goes on, and behind what works and what is done.
#[test]
fn who_stands_at_a_limit_says_when_it_goes_on_and_nothing_is_red() {
    let mut s = some();
    let id = begin(&mut s, AGENTS[12].0, Some(AGENTS[12].1), AGENTS[12].2);
    s.until("the limit", |s| s.window.nova.desk.goes_on_later(id).is_some());
    assert!(s.window.nova.desk.needs().is_empty(), "it goes on by itself");
    s.run(300.0);
    // Since 25 December what is done and unread comes to a place before it: that is the person's turn, and this is not. Here
    // those fill the list, so it is one press away.
    s.press("#more-default");
    s.run(300.0);
    let line = s.one(&format!("#side-{id}"));
    let end = s.window.ui.text_content(s.part(line, ".end"));
    assert!(
        end.strip_prefix("Until ")
            .and_then(|it| it.split_once(':'))
            .is_some_and(|(h, m)| h.parse::<u8>().is_ok() && m.len() == 2),
        "{end}"
    );
    assert_eq!(s.each(".list .wrong .name"), Vec::<String>::new());
    let names = s.each(".list .session .name");
    let states = s.each(".list .session .end");
    let holds = |it: &stencil_ui::NodeId| s.window.ui.has_class(*it, "holds");
    let holds: Vec<_> = s.all(".list .session").iter().map(holds).collect();
    let done: Vec<_> = s.all(".list .session").into_iter().map(|it| s.window.ui.has_class(it, "ready")).collect();
    assert_eq!((names.len(), states.len()), (done.len(), done.len()), "one of each for each row");
    let at = names.iter().position(|it| it == AGENTS[12].1);
    let at = at.unwrap_or_else(|| panic!("{} in {names:?} {states:?}", AGENTS[12].1));
    assert!(!done[at], "it is no result: {names:?} {done:?}");
    let others = |it: &usize| *it != at;
    assert!(
        (0..names.len()).filter(others).all(|it| !states[it].contains(':') && !holds[it]),
        "and of the others none says that: {states:?} {holds:?}"
    );
    // The new tab says the same, without the red sign, and so does Find.
    assert_eq!(s.all(".goes .cut").len(), 0, "{}", s.says(".goes"));
    assert!(s.each(".goes").iter().any(|it| it.contains(AGENTS[12].1) && it.contains(&end)), "{:?}", s.each(".goes"));
    s.key(Key::Char('k'), CTRL);
    s.types("total the invoices");
    assert!(s.each(".hit .end").contains(&end), "{:?}", s.each(".hit .end"));
}

/// Two that begin alike are told apart by their ends, and one that is like no other fades at its end as ever.
#[test]
fn two_names_that_differ_at_their_end_both_show_it() {
    let mut s = some();
    begin(&mut s, AGENTS[1].0, Some(AGENTS[1].1), AGENTS[1].2);
    s.until("both work", |s| s.window.nova.desk.all_at_work().len() == 4);
    s.run(300.0);
    let mut tails = s.each(".list .session .name-ends");
    tails.sort();
    assert_eq!(tails, [" rounds down", " rounds up"]);
    for tail in s.all(".list .session .name-ends") {
        let row = s.window.ui.closest(tail, ".first").unwrap();
        // What is left of the beginning is cut before it, and the space between them stays.
        let begins = s.part(row, ".name-begins");
        let [from, _, wide, _] = s.rect(begins);
        assert!(wide > 50.0 && from + wide <= s.rect(tail)[0] + 0.5, "{from} {wide}");
        let end = s.part(row, ".end");
        let ([x, _, w, _], [until, ..]) = (s.rect(tail), s.rect(end));
        assert!(w > 10.0 && x + w <= until, "{x} {w} {until}");
    }
    // In a narrower list only the beginning gives way.
    let wide =
        |s: &mut Screen| s.all(".list .session .name-ends").into_iter().map(|it| s.rect(it)[2]).collect::<Vec<_>>();
    let was = wide(&mut s);
    s.window.nova.act(|d| d.make_left(Some(240)));
    s.run(300.0);
    assert_eq!(wide(&mut s), was);
}

struct Hour {
    folder: PathBuf,
    wide: f32,
    log: String,
    n: usize,
    /// Presses and keys since the last question.
    did: usize,
    keys: usize,
}

impl Hour {
    fn asks(&mut self, what: &str) {
        writeln!(self.log, "\n?? {what}").unwrap();
        (self.did, self.keys) = (0, 0);
    }

    /// How many it took, and how long that takes a hand: 1.3 s to point and press, 0.2 s for a key, as the keystroke-level
    /// model has it. Reading is not in it.
    fn knows(&mut self, what: &str) {
        let hand = self.did as f64 * 1.3 + self.keys as f64 * 0.2;
        writeln!(self.log, "!! {} presses and {} keys, {hand:.1} s: {what}", self.did, self.keys).unwrap();
    }

    fn press(&mut self, s: &mut Screen, what: &str) {
        self.did += 1;
        s.press(what);
        s.run(250.0);
    }

    fn node(&mut self, s: &mut Screen, node: stencil_ui::NodeId, button: stencil_ui::PointerButton) {
        self.did += 1;
        s.press_with(node, button);
        s.run(250.0);
    }

    /// The sign of the filters, and a line of its menu.
    fn sifts(&mut self, s: &mut Screen, says: &str) {
        self.did += 2;
        s.sifts(&[says]);
    }

    fn key(&mut self, s: &mut Screen, key: Key, mods: Modifiers) {
        self.keys += 1;
        s.key(key, mods);
        s.run(100.0);
    }

    fn types(&mut self, s: &mut Screen, words: &str) {
        self.keys += words.chars().count();
        s.types(words);
        s.run(300.0);
    }

    fn shot(&mut self, s: &mut Screen, name: &str) {
        s.run(500.0);
        self.n += 1;
        s.picture(&self.folder.join(format!("day-{:02}-{name}-{}.png", self.n, self.wide)));
        let list = s.each(".list .session .name, .list .head").join(" | ");
        writeln!(self.log, "== {:02} {name}\n   list: {list}", self.n).unwrap();
    }
}

fn hour(wide: f32, high: f32) {
    let began = Instant::now();
    let mut s = day();
    let s = &mut s;
    let mut h = Hour {
        folder: PathBuf::from(std::env::var("NOVA_PICTURES").unwrap()),
        wide,
        log: format!("made in {:?}\n", began.elapsed()),
        n: 0,
        did: 0,
        keys: 0,
    };
    s.window.ui.set_viewport(wide, high, 2.0);
    writeln!(
        h.log,
        "{} projects, {} sessions, {} work, {} need",
        s.window.nova.desk.projects().len(),
        s.window.nova.desk.threads().len(),
        s.window.nova.desk.all_at_work().len(),
        s.window.nova.desk.needs().len()
    )
    .unwrap();
    use stencil_ui::PointerButton::{Primary, Secondary};
    let named = |s: &Screen, what: &str, name: &str| {
        s.all(what).into_iter().find(|it| s.window.ui.text_content(*it).contains(name))
    };
    let (needs, works) = (s.window.nova.desk.needs().len(), s.window.nova.desk.all_at_work().len());

    h.asks("Who needs me?");
    h.shot(s, "open");
    let seen = s
        .sees(".list .session .end")
        .iter()
        .filter(|it| ["Needs you", "Failed", "Stopped", "limit"].iter().any(|word| it.contains(word)))
        .count();
    h.knows(&format!("the list shows {seen} of {needs}"));
    h.press(s, "#control");
    h.shot(s, "inbox");
    h.knows("the Inbox has all of them");

    h.asks("What is each of them doing right now?");
    let names: Vec<_> =
        AGENTS[..7].iter().filter(|it| s.each(".list .session .name").contains(&it.1.to_owned())).collect();
    h.knows(&format!("the list has {} of {works} that work", names.len()));
    h.sifts(s, "In progress");
    h.shot(s, "progress");
    let does = s.sees(".right-now .entry-about");
    h.knows(&format!("{does:#?}"));
    h.press(s, ".sift");

    h.asks("Which one failed, and why?");
    let row = named(s, ".centre .row-of, .centre .need-row, .centre button", "Send the newsletter")
        .or_else(|| named(s, ".centre button", "Say I look"));
    writeln!(h.log, "{}", s.says(".centre").split("Right now").next().unwrap_or_default()).unwrap();
    if let Some(row) = row {
        h.node(s, row, Primary);
    }
    h.shot(s, "failed");
    h.knows("");

    h.asks("Answer three questions in a row");
    h.press(s, "#new-tab");
    h.press(s, "#control");
    for n in 0..3 {
        // Nobody answers what came a blink ago, and the desk goes by the clock at the wall.
        s.live(700.0, |_, _| ());
        h.key(s, Key::Char('1'), NONE);
        s.live(900.0, |_, _| ());
        h.shot(s, &format!("answered-{n}"));
    }
    let left = s.window.nova.desk.needs().iter().filter(|it| matches!(it, nova_desk::Need::Asks(_))).count();
    h.knows(&format!("{left} questions are left"));

    h.asks("Settle ten that are done");
    h.sifts(s, "Done");
    h.shot(s, "done");
    let before = s.window.nova.desk.settled().len();
    h.key(s, Key::Down, NONE);
    h.shot(s, "done-at-one");
    for _ in 0..10 {
        h.key(s, Key::Char('e'), NONE);
    }
    s.live(500.0, |_, _| ());
    h.shot(s, "ten-settled");
    h.knows(&format!("{} are settled", s.window.nova.desk.settled().len() - before));

    h.asks("A project I did not open for a week");
    h.key(s, Key::Char('k'), CTRL);
    h.types(s, "copper bookings");
    h.shot(s, "find");
    h.knows(&s.says(".find"));
    s.key(Key::Escape, NONE);
    s.run(200.0);
    let more = s
        .all(".list button")
        .into_iter()
        .rfind(|it| s.window.ui.text_content(*it).contains(" more"))
        .expect("the other folders");
    s.wheel(".list", 100_000.0);
    s.run(300.0);
    h.node(s, more, Primary);
    h.shot(s, "all-folders");
    s.wheel(".list", 100_000.0);
    h.shot(s, "folders-end");

    h.asks("Two agents side by side");
    s.wheel(".list", -100_000.0);
    s.run(200.0);
    if let Some(one) = named(s, ".list .what", "Speed up the list") {
        h.node(s, one, Primary);
        if let Some(two) = named(s, ".list .what", "Check the payroll") {
            h.node(s, two, Secondary);
            h.did += 1;
            s.choose("Open beside");
        }
    }
    h.shot(s, "beside");
    h.knows(&format!("{} panes", s.all(".pane").len()));

    h.asks("Back after lunch: what changed?");
    // Five end on one more computer in the hour one is away.
    s.window.nova.act(|d| {
        let back = d.now() + HOUR;
        d.focus(false);
        d.time(back);
        elsewhere(d, "shop", "Shop", false, 88..95, 2, back - HOUR / 4);
        d.focus(true);
    });
    h.press(s, "#control");
    h.sifts(s, "Done");
    h.shot(s, "after-lunch");
    h.knows("what ended meanwhile stands under its own head");
    writeln!(h.log, "{}", s.says(".centre").chars().take(900).collect::<String>()).unwrap();
    std::fs::write(h.folder.join(format!("day-{wide}.txt")), &h.log).unwrap();
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_of_a_crowded_day_wide() {
    hour(1440.0, 900.0);
}

#[test]
#[ignore = "pictures to look at"]
fn an_hour_of_a_crowded_day_narrow() {
    hour(900.0, 700.0);
}

/// What a picture of that day costs without the graphics card's own part, and what a letter in Find does:
/// `cargo test -- --ignored --exact --nocapture crowd::what_a_crowded_day_costs`
#[test]
#[ignore = "a measurement"]
fn what_a_crowded_day_costs() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = day();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(500.0);
    let mut costs = |s: &mut Screen, name: &str, each: &mut dyn FnMut(&mut Screen, usize)| {
        for _ in 0..3 {
            let mut took: Vec<f64> = (0..300)
                .map(|n| {
                    let from = Instant::now();
                    each(s, n);
                    s.frame();
                    s.window.ui.scene(&gpu, &mut renderer);
                    from.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            took.sort_by(f64::total_cmp);
            println!(
                "{name}: middle {:.2} ms, one in twenty {:.2} ms, worst {:.2} ms",
                took[150], took[285], took[299]
            );
        }
    };
    let scrolls = |s: &mut Screen, n: usize| s.wheel(".list", if n % 100 < 50 { 40.0 } else { -40.0 });
    costs(&mut s, "all work", &mut |_, _| ());
    costs(&mut s, "scroll", &mut { scrolls });
    let more = s.all(".list button").into_iter().rfind(|it| s.window.ui.text_content(*it).contains(" more")).unwrap();
    s.wheel(".list", 100_000.0);
    s.run(300.0);
    s.press_with(more, stencil_ui::PointerButton::Primary);
    s.run(300.0);
    costs(&mut s, "scroll, all folders", &mut { scrolls });
    s.key(Key::Char('k'), CTRL);
    s.run(500.0);
    let words = "the long list of customers";
    costs(&mut s, "a letter in Find", &mut |s, n| {
        if n % words.len() == 0 {
            s.takes_all();
        }
        s.does(stencil_ui::InputEvent::Text(words[n % words.len()..][..1].into()));
    });
}
