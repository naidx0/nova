//! #743, 80: what came with a letter stands under it and opens with a press. The mailbox is a pretend one behind the real
//! program and the real engine.

use super::*;
use nova_desk::{Need, through::At as Asked};
use nova_mcp::pretend_post::PostOffice;

use super::super::table::{self, Is};

const PLANS: &str = "From: Ada Byron <ada@example.com>\nTo: me@example.com\nSubject: Which of the two plans?\n\
Message-ID: <plans@example.com>\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"x\"\n\n--x\n\
Content-Type: text/plain\n\nHello, which of the two do you want? The first has more light, the second is there sooner. \
Both are with this letter.\n--x\nContent-Type: text/plain\nContent-Disposition: attachment; filename=\"What the printer wants to \
know about the paper before Thursday, with all its sizes and colors.txt\"\n\nTea 2\n--x\nContent-Type: text/html\n\
Content-Disposition: attachment; filename=\"offer.html\"\nContent-Transfer-Encoding: base64\n\nPGI+SGk8L2I+\n--x--\n";
const NEWS: &str = "From: The orchard <news@example.com>\nTo: me@example.com\nSubject: What is new in the orchard\n\
Message-ID: <news@example.com>\n\nPears, quinces and a new press.\n";

fn inbox() -> (Screen, PostOffice) {
    inbox_of(PLANS)
}

fn inbox_of(asks: &str) -> (Screen, PostOffice) {
    let post = PostOffice::open("abcdefghijklmnop", &[NEWS, asks]).unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    crate::control::links(&mut s.window.nova, |page, _| {
        page.connected.adds.pretend = Some((post.imap.clone(), post.smtp.clone()));
    });
    s.press("#control");
    s.until("what one can connect", |s| !s.all("#connect-mail").is_empty());
    s.press("#connect-mail");
    s.run(300.0);
    s.types("me@example.com");
    plain(&mut s, Key::Enter);
    s.run(64.0);
    s.types("abcdefghijklmnop");
    plain(&mut s, Key::Enter);
    s.until("the letters", |s| s.window.nova.desk.came_in().len() == 2);
    s.run(2_500.0);
    alt(&mut s, '6');
    s.until("both", |s| s.all(".mail-list .mail-one").len() == 2);
    (s, post)
}

/// With a question in it the letter is read as that.
fn reads(s: &mut Screen, title: &str) {
    let one = s.all(".mail-list .mail-one").into_iter().find(|it| s.window.ui.text_content(*it).contains(title));
    s.press_with(one.unwrap(), PointerButton::Primary);
    s.until("it is read", |s| s.says(".mail-open").contains(title));
}

#[test]
fn what_came_with_a_letter_stands_under_it_by_its_whole_name_and_nothing_of_it_is_started() {
    let (mut s, post) = inbox();
    reads(&mut s, "What is new");
    s.run(300.0);
    assert!(s.all(".came-file").is_empty());
    // What came is fetched for its files. The letter that one reads does not shut for it.
    s.until("its talk is here", |s| s.window.nova.desk.came().talks().count() == 2);
    s.run(300.0);
    assert!(s.says(".mail-open").contains("What is new"), "{}", s.text());
    reads(&mut s, "Which of the two");
    s.until("its files", |s| s.all(".came-file").len() == 2);
    assert!(s.each(".came-name")[0].ends_with("with all its sizes and colors.txt"), "{:?}", s.each(".came-name"));
    let letters = s.folder().join("attached");
    assert!(!letters.exists(), "nothing is brought before a press");
    // A page could do something, so it is laid into the downloads by its name, and opened by nobody.
    let downloads = s.folder().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("offer.html"), "mine").unwrap();
    for _ in 0..2 {
        let page = s.all(".came-file")[1];
        // What was told at the first press still stands at the second one.
        let told = s.window.nova.notes.len();
        s.press_with(page, PointerButton::Primary);
        s.until("it is told", |s| {
            s.window.nova.notes[told..].iter().any(|it| it.contains("offer (2).html is in downloads."))
        });
        s.run(300.0);
    }
    let read = |name: &str| std::fs::read_to_string(downloads.join(name)).unwrap();
    assert_eq!((&*read("offer.html"), &*read("offer (2).html")), ("mine", "<b>Hi</b>"));
    assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 2, "the same one is not laid there twice");
    assert_eq!(s.window.nova.desk.front(), View::Control);
    let words = s.all(".came-file")[0];
    s.press_with(words, PointerButton::Primary);
    s.until("it is open", |s| s.window.nova.desk.front().thing().is_some());
    s.until("its words", |s| s.text().contains("Tea 2"));
    assert!(s.window.nova.went.is_empty(), "{:?}", s.window.nova.went);
    assert!(post.changes().iter().all(|it| !it.contains("Deleted")) && post.sent().is_empty());
}

/// Most letters have no file. Nothing stands between their words and the buttons then, also no room for one.
#[test]
fn a_question_without_a_file_has_no_room_for_one() {
    let (mut s, _post) = inbox_of(
        "From: Ada Byron <ada@example.com>\nTo: me@example.com\nSubject: Which of the two plans?\n\
         Message-ID: <plans@example.com>\n\nWhich of the two do you want?\n",
    );
    // In the list it is a letter as soon as all of the mailbox was read. Who comes by its card reads the question itself.
    // It waits for nobody by the rules of Nova, so the way by who waits would open the letter.
    let card = |s: &Screen| {
        let d = &s.window.nova.desk;
        d.came().talks().find(|it| it.title.contains("Which of the two"))?.card
    };
    s.until("its talk has its card", |s| card(s).is_some());
    let need = Need::Decision(card(&s).unwrap());
    table::shows_beside(&mut s.window.nova, Is::Asks(Asked::Need(need)));
    s.until("it is read as a question", |s| !s.all(".mail-open .need-more").is_empty());
    s.run(600.0);
    let more = s.all(".mail-open .need-more").pop().unwrap();
    for it in s.window.ui.children(more).to_vec() {
        assert!(s.rect(it)[3] > 0.0, "an empty box takes up a gap");
    }
}

/// `NOVA_PICTURES=<folder>`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_came_with_a_letter() {
    let (mut s, _post) = inbox();
    reads(&mut s, "Which of the two");
    s.until("its files", |s| s.all(".came-file").len() == 2);
    s.run(600.0);
    for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0)] {
        s.still_at(&format!("attached-{wide}"), wide, high);
    }
}

/// Where one writes the letter itself.
const WORDS: &str = "#letter-text";

/// Reads the question, and has scrolled or written there. Then somebody opens the letter on their phone.
fn is_read_elsewhere(writes: bool) -> Screen {
    let (mut s, post) = inbox();
    reads(&mut s, "Which of the two");
    s.until("its files", |s| s.all(".came-file").len() == 2);
    if writes {
        // Where its talk is here before one opens it, it is read as that, and the button has another name.
        let reply = |s: &Screen| {
            let all = s.all(".mail-open button").into_iter();
            let mut all = all.filter(|it| {
                let words = s.window.ui.text_content(*it);
                words.contains("Reply") || words.starts_with("Answer")
            });
            all.next()
        };
        s.until("it can be answered", |s| reply(s).is_some());
        let reply = reply(&s).unwrap();
        s.press_with(reply, PointerButton::Primary);
        s.until("the field", |s| !s.all(WORDS).is_empty());
        let words = s.all(WORDS)[0];
        s.press_with(words, PointerButton::Primary);
        s.types("The first, please");
    }
    let its = |s: &Screen| {
        s.window.nova.desk.came_in().iter().find(|it| it.title.contains("Which of the two")).map(|it| it.id)
    };
    let card = its(&s).unwrap();
    post.reads_one(2);
    s.until("Nova knows", |s| s.window.nova.desk.decision(card).is_none_or(|it| it.state != nova_model::Decided::Open));
    s.run(1_500.0);
    s
}

/// It came at the next round, up to two minutes later. Now it comes in the moment in which one reads.
#[test]
fn a_letter_that_one_reads_as_a_question_stays_when_it_is_read_on_the_phone() {
    let s = is_read_elsewhere(false);
    assert!(s.says(".mail-open").contains("Which of the two"), "it shut while one read it:\n{}", s.text());
}

#[test]
fn an_answer_that_one_writes_stays_when_the_letter_is_read_on_the_phone() {
    let s = is_read_elsewhere(true);
    let said = |it: &NodeId| s.window.ui.input_value(*it) == "The first, please";
    assert!(s.all(WORDS).iter().any(said), "the field went while one wrote:\n{}", s.text());
}
