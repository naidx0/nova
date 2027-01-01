//! A meeting that was written down, in the Inbox like a letter.

use super::*;
use std::fs;

/// 41 minutes, as the program that listens writes it.
const HARVEST: &str = "WEBVTT

00:00:00.000 --> 00:00:06.000
<v Ada Byron>Shall we begin with the plums? They are ripe on Thursday.</v>

00:12:10.000 --> 00:12:16.000
<v Bo Ek>The press is free all morning, and I have the key.</v>

00:30:40.000 --> 00:30:46.000
<v Cleo Marsh>Then I order forty boxes today, and we need two more hands.</v>

00:40:54.000 --> 00:41:00.000
<v Ada Byron>Good. We meet at the gate at eight.</v>
";

/// A program writes it into this folder, and the person has named that to Nova.
fn is_written(s: &mut Screen, name: &str, words: &str) {
    let folder = s.folder().join("notes");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), words).unwrap();
    s.window.nova.act(|d| d.do_feed("meetings", DoFeed::Meetings(folder.to_string_lossy().into())));
}

fn with_a_meeting(words: &str) -> (Screen, NodeId) {
    let mut s = beside_a_session();
    is_written(&mut s, "The_harvest.vtt", words);
    s.until("the meeting", |s| s.all(".mail-one").len() == 4);
    let row = row_of(&s, "The harvest");
    (s, row)
}

/// The words of its line: who, what and what of it.
fn line(s: &Screen, row: NodeId) -> [String; 3] {
    [".mail-who", ".mail-title", ".mail-about"].map(|it| s.window.ui.text_content(s.part(row, it)))
}

#[test]
fn a_meeting_stands_in_the_inbox_like_a_letter_until_one_clears_it() {
    let (mut s, row) = with_a_meeting(HARVEST);
    let new = s.all(".mail-one.unseen");
    assert!(new.contains(&row), "nobody opened it yet");
    let [who, title, about] = line(&s, row);
    assert_eq!((&*who, &*title), ("Ada Byron and 2 more", "The harvest"));
    assert!(about.starts_with("41 min. "), "{about}");

    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.all(".mail-open .mail-word").len() == 4);
    let says = s.says(".mail-met");
    assert!(says.starts_with("Ada Byron, Bo Ek and Cleo Marsh. 41 min, until "), "{says}");
    s.until("it was opened", |s| s.all(".mail-one.unseen").len() == new.len() - 1);
    plain(&mut s, Key::Char('e'));
    s.until("it is cleared", |s| s.all(".mail-one").len() == 3 && !s.says(".mail-list").contains("The harvest"));
    let it = nova_brain::Brain::open(&s.folder().join("brain.db")).unwrap();
    let look = Look { which: Which::Done, count: 9, ..Look::default() };
    let harvest =
        || it.stream(&look, crate::nova::now()).unwrap().talks.into_iter().find(|it| it.title == "The harvest");
    // Its line goes with the press, and its engine hears of it after that.
    s.until("it is among what is done", |_| harvest().is_some());
    let one = harvest().unwrap();
    assert_eq!((one.many, it.talk(one.id).unwrap().0.len()), (4, 4), "and nothing of it is deleted");
    assert!(s.folder().join("notes/The_harvest.vtt").exists());
}

#[test]
fn a_meeting_that_broke_off_says_so_in_its_line_and_when_it_is_open() {
    let (mut s, row) = with_a_meeting(&HARVEST[..HARVEST.find(" forty boxes").unwrap()]);
    let about = line(&s, row)[2].clone();
    assert!(about.starts_with("Broke off after 30 min. "), "{about}");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.all(".mail-open .mail-word").len() == 3);
    let says = s.says(".mail-met");
    assert!(says.starts_with("Ada Byron, Bo Ek and Cleo Marsh. Broke off after 30 min, "), "{says}");
}

/// The same way as a letter: before one lets go one reads what will happen, and nothing is sent.
#[test]
fn a_meeting_is_pulled_onto_a_session_and_begins_a_new_one() {
    let (mut s, row) = with_a_meeting(HARVEST);
    let line = s.one(".session .what");
    let (from, to) = (middle(&mut s, row), middle(&mut s, line));
    s.carries(from, to);
    assert!(s.says(".carried.gives").contains("The harvest"), "{}", s.says(".carried"));
    assert!(s.says(".gives-to").starts_with("Give to "), "{}", s.says(".gives-to"));
    lets_go(&mut s, to);
    s.press(".session .what");
    s.until("it lies in the box", |s| s.says(".chip-letter") == "The harvest");
    assert!(!s.log().contains(nova_model::FROM_INBOX), "nothing went");
    s.say("What do I have to do?");
    s.until("the agent has it", |s| s.log().contains(nova_model::FROM_INBOX));
    for words in ["ripe on Thursday", "forty boxes", "at the gate at eight", "41 min, until "] {
        assert!(s.log().contains(words), "{words}");
    }

    let (mut s, row) = with_a_meeting(HARVEST);
    let (from, to) = (middle(&mut s, row), put::empty_place(&mut s));
    s.carries(from, to);
    assert_eq!(s.says(".gives-to"), "New session with this meeting");
    lets_go(&mut s, to);
    s.until("it lies in a new box", |s| s.says(".pane.on .chip-letter") == "The harvest");
    assert!(!s.log().contains(nova_model::FROM_INBOX), "nothing went");
}

/// Wide and narrow, new, open and broken off, in all looks: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_meeting() {
    let (mut s, row) = with_a_meeting(HARVEST);
    let cut = &HARVEST[..HARVEST.find(" forty boxes").unwrap()];
    is_written(&mut s, "Prices of the winter with all who sell on the market.vtt", &cut.replace("plums", "prices"));
    s.until("both", |s| s.all(".mail-one").len() == 5);
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    both_looks(&mut s, "meeting-list", &sizes);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.all(".mail-open .mail-word").len() == 4);
    both_looks(&mut s, "meeting-open", &sizes);
    let mut s = with_a_meeting(cut).0;
    let row = row_of(&s, "The harvest");
    s.press_with(row, PointerButton::Primary);
    s.until("its words", |s| s.all(".mail-open .mail-word").len() == 3);
    both_looks(&mut s, "meeting-broke", &sizes[..1]);
}

/// A meeting ends while one reads the Inbox, and is pulled onto a session that knows then what it is about:
/// `NOVA_PICTURES=<folder>`, and `ffmpeg -framerate 60 -i meeting-film-%04d.png -pix_fmt yuv420p meeting-film.mp4`.
#[test]
#[ignore = "a film"]
fn film_of_a_meeting_that_ends() {
    let Some(mut film) = pulled::Film::new("meeting-film-", (1440.0, 900.0), 2) else { return };
    let mut s = beside_a_session();
    fs::create_dir_all(s.folder().join("notes")).unwrap();
    is_written(&mut s, "Too short.txt", "");
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.until("the place", |s| s.window.nova.desk.came().feed("meetings").is_some());
    film.begins(&mut s, "A meeting ends");
    film.runs(&mut s, 60);
    fs::write(s.folder().join("notes/The_harvest.vtt"), HARVEST).unwrap();
    for _ in 0..2_000 {
        film.runs(&mut s, 1);
        if s.all(".mail-one").len() == 4 {
            break;
        }
    }
    film.runs(&mut s, 120);
    let row = row_of(&s, "The harvest");
    film.takes(&mut s, row);
    let line = s.one(".session .what");
    let to = middle(&mut s, line);
    film.moves(&mut s, to, 70);
    film.runs(&mut s, 60);
    film.lets_go(&mut s, 80);
    s.press_with(line, PointerButton::Primary);
    film.runs(&mut s, 90);
    assert_eq!(s.says(".chip-letter"), "The harvest");
    for letter in "say We need forty boxes and two more hands.".chars() {
        s.types(&letter.to_string());
        film.runs(&mut s, 4);
    }
    film.runs(&mut s, 30);
    plain(&mut s, Key::Enter);
    film.runs(&mut s, 160);
    assert!(s.log().contains(nova_model::FROM_INBOX));
}
