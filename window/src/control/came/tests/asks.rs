//! A letter in which somebody asks something is one talk, like every other one: one row, one page, and the time at which it came.
use super::*;
use nova_mcp::pretend_post::PostOffice;
use nova_model::servers::Reach;

const PASSWORD: &str = "abcdefghijklmnop";
const LONG: &str = "Then all four are there. One thing is open: do we show prices on the first page, or only in the shop? \
                    I would show them.";

/// The n-th of its talk. It came so many hours ago.
fn letter(who: &str, title: &str, n: usize, hours: i64, text: &str) -> String {
    let at = chrono::Utc::now() - chrono::Duration::hours(hours);
    let (host, date) = (who.to_lowercase(), at.format("%a, %d %b %Y %H:%M:%S +0000"));
    let before: Vec<_> = (0..n).map(|it| format!("<{it}@{host}.example>")).collect();
    let before = if n > 0 { format!("References: {}\n", before.join(" ")) } else { String::new() };
    let title = if n > 0 { format!("Re: {title}") } else { title.into() };
    format!(
        "From: {who} <{host}@example.com>\nSubject: {title}\nDate: {date}\nMessage-ID: <{n}@{host}.example>\n{before}\n{text}\n"
    )
}

/// The person wrote to Mira and to Dan before. Both ask them something, and Bo only tells them something.
fn inbox() -> (Screen, PostOffice) {
    let whole =
        format!("{LONG}\n\n{}\n\nCan you say yes or no today?\n\nMira", "The printer waits for it too. ".repeat(40));
    let all = [
        letter("Mira", "Opening", 0, 72, "We would like to open the shop on 12 January."),
        letter("Mira", "Opening", 1, 48, "Four short ones, please."),
        letter("Bo", "The barn", 0, 6, "Here is the lease."),
        letter("Mira", "Opening", 2, 5, &whole),
        letter("Dan", "Lunch", 0, 2, "At noon by the river?"),
    ];
    let post = PostOffice::open(PASSWORD, &all.each_ref().map(|it| &**it)).unwrap();
    for who in ["mira", "dan"] {
        post.writes(&format!("From: me@example.com\nTo: {who}@example.com\nSubject: Before\n\nGladly.\n"));
    }
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else {
        panic!("a mailbox is a program")
    };
    let server = serde_json::json!({"command": command, "args": args, "env": {"PASSWORD": PASSWORD}}).to_string();
    s.window.nova.act(|d| d.add_server(&server, true));
    opens(&mut s);
    s.until("who asks, with their cards", |s| {
        let d = &s.window.nova.desk;
        d.waiting().filter(|it| it.card.is_some()).count() == 2 && d.came().many() == 3
    });
    s.run(300.0);
    (s, post)
}

fn rows(s: &Screen, who: &str) -> Vec<String> {
    s.each(".mail-one").into_iter().filter(|it| it.starts_with(who)).collect()
}

fn reads(s: &mut Screen, who: &str) {
    let row = s.all(".mail-one").into_iter().find(|it| s.window.ui.text_content(*it).starts_with(who)).unwrap();
    let title = s.part(row, ".mail-title");
    s.press_with(title, PointerButton::Primary);
    s.until("the letter", |s| s.says(".mail-open").contains(who));
    s.run(300.0);
}

#[test]
fn a_letter_that_asks_says_when_it_came_and_what_it_asks() {
    let (s, _post) = inbox();
    let [dan, mira] = ["Dan", "Mira"].map(|who| rows(&s, who));
    assert!(dan.len() == 1 && dan[0].contains("At noon by the river?") && dan[0].ends_with("2 h"), "{dan:?}");
    assert!(mira.len() == 1 && mira[0].ends_with("5 h"), "{mira:?}");
    let all = s.each(".mail-one");
    assert!(all[0].starts_with("Dan") && all[1].starts_with("Mira"), "the newest first: {all:?}");
    assert_eq!(s.window.nova.desk.needs_me(), 2);
}

#[test]
fn a_letter_that_asks_opens_whole_with_those_before_it() {
    let (mut s, _post) = inbox();
    reads(&mut s, "Mira");
    let says = s.says(".mail-open");
    assert!(says.contains("Can you say yes or no today?"), "nothing of it is cut: {says}");
    assert_eq!(s.all(".mail-open .mail-old").len(), 2, "those before it stand under it");
    s.still("asks-1-open");
    reads(&mut s, "Bo");
    let heads = |s: &Screen| s.all(".mail-open .mail-head").len();
    assert_eq!(heads(&s), 1, "the same page as that of a letter that asks nothing");
}

#[test]
fn a_letter_that_comes_to_the_one_that_is_open_stands_in_it() {
    for who in ["Dan", "Mira", "Bo"] {
        let (mut s, post) = inbox();
        reads(&mut s, who);
        // The number beside the head is another one after it, so its width is a hair more.
        let places =
            |s: &mut Screen| [".mail-list", ".mail-open .mail-head"].map(|it| s.rect(s.one(it)).map(f32::round));
        let before = places(&mut s);
        let (title, n) = [("Dan", ("Lunch", 1)), ("Mira", ("Opening", 3)), ("Bo", ("The barn", 1))]
            .iter()
            .find(|it| it.0 == who)
            .unwrap()
            .1;
        s.still(&format!("asks-2-{who}-before"));
        post.comes(&letter(who, title, n, 0, "Or tomorrow, if today is too early."));
        // The letter, and its own card a moment after it.
        let cards = |s: &Screen| s.window.nova.desk.came_in().iter().filter(|it| it.from.starts_with(who)).count();
        let most = std::cell::Cell::new(0);
        s.until("the new letter, in the one that is open, and its card", |s| {
            most.set(most.get().max(rows(s, who).len()));
            s.says(".mail-open").contains("Or tomorrow") && cards(s) >= 2
        });
        for _ in 0..20 {
            s.run(100.0);
            std::thread::sleep(std::time::Duration::from_millis(50));
            most.set(most.get().max(rows(&s, who).len()));
            assert!(s.says(".mail-open").contains("Or tomorrow"), "{who}: it stays open");
        }
        assert_eq!(most.get(), 1, "{who} never stands there twice, not even for a moment");
        s.still(&format!("asks-2-{who}-after"));
        assert_eq!(places(&mut s), before, "nothing jumps");
        let all = rows(&s, who);
        assert!(
            all.len() == 1 && all[0].contains("Or tomorrow"),
            "{who} stands there once, with the newest words: {all:?}"
        );
        assert_eq!(s.window.nova.desk.needs_me(), 2, "{who}: nobody answered them");
    }
}
